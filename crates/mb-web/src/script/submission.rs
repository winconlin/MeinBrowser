//! Das Absenden eines Formulars (HTML, Abschnitt 4.10.21.3, *form
//! submission algorithm*, ab der Eintragsliste) und die Kodierungen der
//! Einträge (Abschnitte 4.10.21.7 bis 4.10.21.9).
//!
//! Das Formular wählt eine Kodierung (`accept-charset`, sonst die des
//! Dokuments), baut seine Eintragsliste (mb-dom, *constructing the entry
//! list*), feuert damit `formdata` und bestimmt Methode, Ziel-URL,
//! Kodierung des Körpers und das Fenster aus `formmethod`, `formaction`,
//! `formenctype` und `formtarget` der Schaltfläche oder den Attributen des
//! Formulars. Die Einträge liest es danach aus dem `FormData` des
//! Ereignisses zurück (`bindings/form_data.rs`), die Bytes der Dateien nur
//! für `multipart/form-data`. Je nach Schema und Methode wird daraus eine
//! URL mit Anfrage (GET), ein Körper (POST) oder, bei `mailto:`, eine URL
//! mit Kopfzeilen oder Körper. Die Navigation
//! selbst plant eine Task (*plan to navigate*); eine neuere Absendung
//! desselben Formulars verdrängt sie, solange sie wartet, ebenso jede andere
//! Navigation, die ihr Fenster vorher beginnt. Das Letzte steht nicht in
//! der Spezifikation, aber so halten es die Browser (WPT
//! `form-submit-iframe-then-location-navigate.html`, `006.html`).
//!
//! Abweichungen: Einen Körper mit POST bekommt der Lader der Seite noch
//! nicht, denn Netz gibt es erst mit M3; er liefert die Datei der URL wie
//! ein Server für statische Dateien. Das oberste Fenster meldet URL und
//! Körper dem Einbetter ([`crate::Page::requested_navigation`],
//! [`crate::Page::requested_body`]). Ein Formular mit `method=dialog`
//! schließt seinen Dialog noch nicht; der Bericht sagt es. Die Grenze
//! eines `multipart/form-data` heißt immer `----MeinBrowserFormBoundary`
//! und eine Nummer, die in keinem Teil vorkommt, statt zufällig zu sein.
//!
//! Grenzen: Eine Eintragsliste darf höchstens [`MAX_ENTRY_UNITS`]
//! Code-Einheiten haben, die Anfragen aller geplanten Absendungen zusammen
//! höchstens [`MAX_PLANNED_BYTES`]; sonst ist der Speicher der Seite
//! erschöpft wie bei vollem Heap. Ohne die erste Grenze ergäben die Kopien
//! eines langen Namens für viele gewählte Optionen eines `select` aus einem
//! kleinen Dokument eine beliebig große Liste. Dieselben Grenzen gelten für
//! die Einträge, die ein Listener von `formdata` anfügt, und die Bytes
//! aller Dateien darin zusammen; sonst ergäbe eine große Datei, oft
//! angefügt, beliebig viele Kopien.

#![forbid(unsafe_code)]

use std::rc::Rc;

use mb_dom::entry_list::{Entry, EntryValue};
use mb_dom::{Document, NodeId};
use mb_encoding::Encoding;
use mb_js::agent::{Agent, Completion};
use mb_js::heap::Scope;
use mb_url::Url;
use mb_url::{form_urlencoded, percent};

use super::ReportKind;
use super::frames::NavigationTarget;
use super::host::{PlannedNavigation, Task, WindowHost};
use super::navigate::{self, Chosen, HistoryHandling};
use crate::bindings::{form_data, forms, measure};

/// Der Körper einer Anfrage mit POST: der Typ für `Content-Type` und die
/// Bytes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RequestBody {
    pub content_type: String,
    pub bytes: Vec<u8>,
}

/// Wie viele Code-Einheiten Namen und Werte einer Eintragsliste mit
/// [`mb_dom::entry_list::ENTRY_UNITS`] je Eintrag zusammen haben dürfen:
/// 4 Mi, also 8 MiB Text. Eine Code-Einheit wird in einer Anfrage zu
/// höchstens 14 Bytes (`%26%2365535%3B` für ein Zeichen, das die Kodierung
/// nicht hat), die Zeilen um einen Eintrag zu weniger als 14 × `ENTRY_UNITS`;
/// so passt die Anfrage jeder erlaubten Liste mit einer URL aus `action`
/// unter 8 MiB in [`MAX_PLANNED_BYTES`].
pub(crate) const MAX_ENTRY_UNITS: usize = 4 << 20;

/// Wie viele Bytes URLs und Körper aller geplanten Absendungen zusammen
/// außerhalb des Heaps belegen dürfen, wie [`super::MAX_MESSAGE_BYTES`]
/// für Nachrichten.
pub(crate) const MAX_PLANNED_BYTES: usize = 64 << 20;

/// Die Methode einer Absendung (`method`, `formmethod`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Method {
    Get,
    Post,
    Dialog,
}

/// Die Kodierung des Körpers (`enctype`, `formenctype`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Enctype {
    UrlEncoded,
    Multipart,
    TextPlain,
}

/// Die Schritte der Absendung ab *picking an encoding for the form*:
/// `form` sendet ab, `submitter` ist die Schaltfläche oder das Formular
/// selbst. Am Ende steht eine geplante Navigation, eine Meldung oder
/// nichts.
pub(crate) fn submit_entries(
    agent: &mut Agent,
    scope: &Scope,
    host: &Rc<WindowHost>,
    form: NodeId,
    submitter: NodeId,
) -> Completion<()> {
    let Some(form_document) = host.document.borrow().node_document(form) else {
        return Ok(());
    };
    let Some(window) = host.window_of_document(form_document) else {
        return Ok(());
    };
    let encoding = pick_encoding(&host.document.borrow(), form, window.encoding());
    // Die Eintragsliste mit dem Ereignis `formdata`; danach kann das
    // Formular nicht mehr navigieren, etwa weil ein Listener es entfernt
    // hat.
    let Some(form_data) =
        form_data::construct_entry_list(agent, scope, host, form, submitter, encoding.name())?
    else {
        return Ok(());
    };
    if forms::cannot_navigate(host, form) {
        return Ok(());
    }
    let (method, action, enctype, form_target) = {
        let document = host.document.borrow();
        let method = submitter_method(&document, form, submitter);
        if method == Method::Dialog {
            if has_dialog_ancestor(agent, &document, form)? {
                host.report(
                    ReportKind::Unsupported,
                    "Absenden mit method=dialog (schließt noch keinen Dialog)".to_owned(),
                );
            }
            return Ok(());
        }
        let submit_button = forms::is_submit_button(&document, submitter);
        let attribute = |element: NodeId, name: &str| {
            document
                .element(element)
                .and_then(|data| data.attribute(name))
                .map(|value| value.to_string_lossy())
        };
        let action = submit_button
            .then(|| attribute(submitter, "formaction"))
            .flatten()
            .or_else(|| attribute(form, "action"))
            .unwrap_or_default();
        let enctype = submitter_enctype(&document, form, submitter);
        let form_target = submit_button
            .then(|| attribute(submitter, "formtarget"))
            .flatten();
        (method, action, enctype, form_target)
    };
    // Ohne `action` geht es an die URL des Dokuments des Formulars.
    let parsed = if action.is_empty() {
        Some(window.url())
    } else {
        Url::parse_with_encoding(
            &action,
            Some(&host.base_of(submitter)),
            host.encoding_of(submitter),
        )
        .ok()
    };
    let Some(mut parsed) = parsed else {
        return Ok(());
    };
    // Die Bytes der Dateien braucht nur ein Körper mit
    // `multipart/form-data`; zwischen dem Ereignis und hier lief kein
    // Skript.
    let with_bytes = method == Method::Post
        && enctype == Enctype::Multipart
        && !matches!(parsed.scheme(), "javascript" | "ftp" | "data" | "mailto");
    let entries = form_data::form_data_entries(agent, scope, form_data, with_bytes)?;
    let target = navigate::element_target_with(agent, host, form, form_target)?;
    let target_window = match navigate::choose_navigable(host, &window, &target) {
        Chosen::Existing(target_window) => target_window,
        Chosen::New => {
            navigate::report_new_window(host, &parsed);
            return Ok(());
        }
    };
    let history =
        if target_window.document() == form_document && !target_window.completely_loaded.get() {
            HistoryHandling::Replace
        } else {
            HistoryHandling::Auto
        };
    let request = match (parsed.scheme(), method) {
        // *Get action URL*
        ("javascript" | "ftp", _) | ("data", Method::Post) => NavigationTarget::Url(parsed),
        // *Mail with headers*
        ("mailto", Method::Get) => {
            let headers = form_urlencoded::serialize(pairs(&entries).iter().map(as_strs), encoding)
                .replace('+', "%20");
            parsed.set_query(headers);
            NavigationTarget::Url(parsed)
        }
        // *Mail as body*
        ("mailto", _) => {
            let pairs = pairs(&entries);
            let body = if enctype == Enctype::TextPlain {
                percent::utf8_percent_encode(&text_plain(&pairs), percent::PATH)
            } else {
                form_urlencoded::serialize(pairs.iter().map(as_strs), encoding)
            };
            let mut query = parsed
                .query()
                .map_or_else(String::new, |query| format!("{query}&"));
            query.push_str("body=");
            query.push_str(&body);
            parsed.set_query(query);
            NavigationTarget::Url(parsed)
        }
        // *Mutate action URL*; andere Schemata wie HTTP.
        (_, Method::Get) => {
            let query = form_urlencoded::serialize(pairs(&entries).iter().map(as_strs), encoding);
            parsed.set_query(query);
            NavigationTarget::Url(parsed)
        }
        // *Submit as entity body*
        _ => NavigationTarget::Post(parsed, entity_body(&entries, enctype, encoding)),
    };
    // *plan to navigate*: Eine wartende Absendung desselben Formulars
    // fällt weg.
    let bytes = request_bytes(&request);
    let id = host.next_navigation();
    host.plan_navigation(
        form,
        PlannedNavigation {
            id,
            window: window.id,
            document: form_document,
            target: target_window.id,
            request,
            history,
            bytes,
        },
    )?;
    host.state
        .borrow_mut()
        .queue(Task::PlannedNavigation { form, id });
    Ok(())
}

/// *picking an encoding for the form*: die erste bekannte Kodierung aus
/// `accept-charset`, UTF-8, wenn keine bekannt ist, ohne das Attribut die
/// des Dokuments; davon die Ausgabekodierung.
fn pick_encoding(document: &Document, form: NodeId, document_encoding: Encoding) -> Encoding {
    let encoding = match document
        .element(form)
        .and_then(|data| data.attribute("accept-charset"))
    {
        Some(labels) => labels
            .to_string_lossy()
            .split(|c: char| c.is_ascii_whitespace())
            .filter(|label| !label.is_empty())
            .find_map(|label| Encoding::for_label(label.as_bytes()))
            .unwrap_or(Encoding::Utf8),
        None => document_encoding,
    };
    encoding.output_encoding()
}

/// Ob `submitter` eine Schaltfläche zum Absenden mit dem Attribut `name`
/// ist; nur dann gilt ihr `formmethod`, `formenctype` und so weiter.
fn submitter_attribute(document: &Document, submitter: NodeId, name: &str) -> Option<String> {
    if !forms::is_submit_button(document, submitter) {
        return None;
    }
    document
        .element(submitter)
        .and_then(|data| data.attribute(name))
        .map(|value| value.to_string_lossy())
}

/// *the element's method*: `formmethod` der Schaltfläche, sonst `method`
/// des Formulars; fehlt beides oder ist ungültig, GET.
fn submitter_method(document: &Document, form: NodeId, submitter: NodeId) -> Method {
    let value = submitter_attribute(document, submitter, "formmethod").or_else(|| {
        document
            .element(form)
            .and_then(|data| data.attribute("method"))
            .map(|value| value.to_string_lossy())
    });
    match value.map(|value| value.to_ascii_lowercase()).as_deref() {
        Some("post") => Method::Post,
        Some("dialog") => Method::Dialog,
        _ => Method::Get,
    }
}

/// *the element's enctype*: `formenctype` der Schaltfläche, sonst `enctype`
/// des Formulars; fehlt beides oder ist ungültig,
/// `application/x-www-form-urlencoded`.
fn submitter_enctype(document: &Document, form: NodeId, submitter: NodeId) -> Enctype {
    let value = submitter_attribute(document, submitter, "formenctype").or_else(|| {
        document
            .element(form)
            .and_then(|data| data.attribute("enctype"))
            .map(|value| value.to_string_lossy())
    });
    match value.map(|value| value.to_ascii_lowercase()).as_deref() {
        Some("multipart/form-data") => Enctype::Multipart,
        Some("text/plain") => Enctype::TextPlain,
        _ => Enctype::UrlEncoded,
    }
}

/// Ob `form` in einem `dialog` steckt; bezahlt die Vorfahren.
fn has_dialog_ancestor(agent: &Agent, document: &Document, form: NodeId) -> Completion<bool> {
    measure(agent, |work| document.measure_ancestors(form, work))?;
    let mut ancestor = document.parent(form);
    while let Some(node) = ancestor {
        if document
            .element(node)
            .is_some_and(|data| data.is_html("dialog"))
        {
            return Ok(true);
        }
        ancestor = document.parent(node);
    }
    Ok(false)
}

/// Wie viele Bytes URL und Körper einer Anfrage belegen.
fn request_bytes(request: &NavigationTarget) -> usize {
    match request {
        NavigationTarget::Url(url) => url.href().len(),
        NavigationTarget::Post(url, body) => url
            .href()
            .len()
            .saturating_add(body.content_type.len())
            .saturating_add(body.bytes.len()),
        _ => 0,
    }
}

fn as_strs(pair: &(String, String)) -> (&str, &str) {
    (&pair.0, &pair.1)
}

/// *convert to a list of name-value pairs*: Zeilenenden in Namen und Werten
/// werden CR LF, eine Datei gibt ihren Namen.
fn pairs(entries: &[Entry]) -> Vec<(String, String)> {
    entries
        .iter()
        .map(|entry| {
            let value = match &entry.value {
                EntryValue::Text(text) => crlf(text),
                EntryValue::File(file) => crlf(&file.name),
            };
            (crlf(&entry.name), value)
        })
        .collect()
}

/// Ersetzt jedes CR ohne folgendes LF und jedes LF ohne CR davor durch CR
/// LF.
fn crlf(text: &str) -> String {
    let mut output = String::with_capacity(text.len());
    let mut previous_cr = false;
    for c in text.chars() {
        match c {
            '\r' => {
                output.push_str("\r\n");
                previous_cr = true;
                continue;
            }
            '\n' if previous_cr => {}
            '\n' => output.push_str("\r\n"),
            _ => output.push(c),
        }
        previous_cr = false;
    }
    output
}

/// *text/plain encoding algorithm*: je Paar `name=value` und CR LF.
fn text_plain(pairs: &[(String, String)]) -> String {
    let mut output = String::new();
    for (name, value) in pairs {
        output.push_str(name);
        output.push('=');
        output.push_str(value);
        output.push_str("\r\n");
    }
    output
}

/// *Submit as entity body*: der Körper in der Kodierung `enctype`.
fn entity_body(entries: &[Entry], enctype: Enctype, encoding: Encoding) -> RequestBody {
    match enctype {
        Enctype::UrlEncoded => RequestBody {
            content_type: "application/x-www-form-urlencoded".to_owned(),
            bytes: form_urlencoded::serialize(pairs(entries).iter().map(as_strs), encoding)
                .into_bytes(),
        },
        Enctype::Multipart => {
            let (boundary, bytes) = multipart(entries, encoding);
            RequestBody {
                content_type: format!("multipart/form-data; boundary={boundary}"),
                bytes,
            }
        }
        Enctype::TextPlain => RequestBody {
            content_type: "text/plain".to_owned(),
            bytes: mb_encoding::encode(&text_plain(&pairs(entries)), encoding),
        },
    }
}

/// *multipart/form-data encoding algorithm* (RFC 7578): je Eintrag ein Teil
/// mit `Content-Disposition`, Dateien mit Dateinamen und `Content-Type`.
/// Namen und Dateinamen kommen in der Kodierung des Formulars, LF, CR und
/// `"` darin als `%0A`, `%0D` und `%22`. Gibt die Grenze und die Bytes.
fn multipart(entries: &[Entry], encoding: Encoding) -> (String, Vec<u8>) {
    let quoted = |text: &str| {
        let mut output = Vec::new();
        for byte in mb_encoding::encode(text, encoding) {
            match byte {
                b'\n' => output.extend_from_slice(b"%0A"),
                b'\r' => output.extend_from_slice(b"%0D"),
                b'"' => output.extend_from_slice(b"%22"),
                _ => output.push(byte),
            }
        }
        output
    };
    let parts: Vec<Vec<u8>> = entries
        .iter()
        .map(|entry| {
            let mut part = b"Content-Disposition: form-data; name=\"".to_vec();
            part.extend(quoted(&crlf(&entry.name)));
            part.push(b'"');
            match &entry.value {
                EntryValue::Text(text) => {
                    part.extend_from_slice(b"\r\n\r\n");
                    part.extend(mb_encoding::encode(&crlf(text), encoding));
                }
                EntryValue::File(file) => {
                    part.extend_from_slice(b"; filename=\"");
                    part.extend(quoted(&file.name));
                    part.extend_from_slice(b"\"\r\nContent-Type: ");
                    let content_type = if file.content_type.is_empty() {
                        "application/octet-stream"
                    } else {
                        &file.content_type
                    };
                    part.extend_from_slice(content_type.as_bytes());
                    part.extend_from_slice(b"\r\n\r\n");
                    part.extend_from_slice(&file.bytes);
                }
            }
            part
        })
        .collect();
    let mut number = 0u64;
    let boundary = loop {
        let boundary = format!("----MeinBrowserFormBoundary{number:016X}");
        let needle = boundary.as_bytes();
        if !parts
            .iter()
            .any(|part| part.windows(needle.len()).any(|window| window == needle))
        {
            break boundary;
        }
        number = number.saturating_add(1);
    };
    let mut body = Vec::new();
    for part in &parts {
        body.extend_from_slice(b"--");
        body.extend_from_slice(boundary.as_bytes());
        body.extend_from_slice(b"\r\n");
        body.extend_from_slice(part);
        body.extend_from_slice(b"\r\n");
    }
    body.extend_from_slice(b"--");
    body.extend_from_slice(boundary.as_bytes());
    body.extend_from_slice(b"--\r\n");
    (boundary, body)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(name: &str, value: &str) -> Entry {
        Entry {
            name: name.to_owned(),
            value: EntryValue::Text(value.to_owned()),
        }
    }

    #[test]
    fn pairs_normalize_newlines() {
        let entries = [text("a\rb", "c\nd\r\ne"), text("x", "\n\r")];
        assert_eq!(
            pairs(&entries),
            [
                ("a\r\nb".to_owned(), "c\r\nd\r\ne".to_owned()),
                ("x".to_owned(), "\r\n\r\n".to_owned())
            ]
        );
        assert_eq!(
            text_plain(&pairs(&entries)),
            "a\r\nb=c\r\nd\r\ne\r\nx=\r\n\r\n\r\n"
        );
    }

    #[test]
    fn multipart_escapes_names_and_avoids_the_boundary() {
        let entries = [
            text("n\"a\nme", "v\nw"),
            Entry {
                name: "f".to_owned(),
                value: EntryValue::File(mb_dom::entry_list::FileEntry {
                    name: "a\"b".to_owned(),
                    content_type: String::new(),
                    bytes: b"x".to_vec(),
                    last_modified: None,
                }),
            },
            text("b", "----MeinBrowserFormBoundary0000000000000000"),
        ];
        let (boundary, body) = multipart(&entries, Encoding::Utf8);
        assert_eq!(boundary, "----MeinBrowserFormBoundary0000000000000001");
        let expected = format!(
            "--{boundary}\r\nContent-Disposition: form-data; name=\"n%22a%0D%0Ame\"\r\n\r\nv\r\nw\r\n\
             --{boundary}\r\nContent-Disposition: form-data; name=\"f\"; filename=\"a%22b\"\r\n\
             Content-Type: application/octet-stream\r\n\r\nx\r\n\
             --{boundary}\r\nContent-Disposition: form-data; name=\"b\"\r\n\r\n\
             ----MeinBrowserFormBoundary0000000000000000\r\n--{boundary}--\r\n"
        );
        assert_eq!(String::from_utf8(body).expect("UTF-8"), expected);
        assert_eq!(
            multipart(&[], Encoding::Utf8).1,
            b"------MeinBrowserFormBoundary0000000000000000--\r\n"
        );
    }

    #[test]
    fn bodies_use_the_encoding_of_the_form() {
        let entries = [text("ä", "€ ☃")];
        let body = entity_body(&entries, Enctype::UrlEncoded, Encoding::Windows1252);
        assert_eq!(body.bytes, b"%E4=%80+%26%239731%3B");
        let body = entity_body(&entries, Enctype::TextPlain, Encoding::Windows1252);
        assert_eq!(body.content_type, "text/plain");
        assert_eq!(body.bytes, b"\xE4=\x80 &#9731;\r\n");
    }
}
