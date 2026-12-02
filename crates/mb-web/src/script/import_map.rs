//! Importmaps und das Auflösen von Modulbezeichnern (HTML, Abschnitt 8.1.5:
//! *resolve a module specifier*, *parse an import map string*, *merge
//! existing and new import maps*).
//!
//! Die Karten sind Listen, absteigend nach Codeeinheiten sortiert, damit
//! längere Präfixe vor kürzeren kommen. Warnungen für die Konsole, die der
//! Standard erlaubt, gibt es noch nicht; der Eintrag fällt dann still weg.
//!
//! Lesart beim Zusammenführen: Der Standard setzt neue Schlüssel in die
//! bestehenden Karten, sagt aber nicht, dass sie danach sortiert sind. Die
//! Suche verlässt sich auf die Ordnung, und die WPT
//! (`import-maps/multiple-import-maps/scope-ordering-reverse.html`)
//! erwarten den genaueren Bereich zuerst, also wird nach dem Zusammenführen
//! wieder sortiert. Eine neue Regel unter `imports` fällt weg, wenn sie
//! einen schon aufgelösten Bezeichner träfe, genau wie unter `scopes`
//! (`already-resolved-dropped.html`).

#![forbid(unsafe_code)]

use std::cmp::Ordering;
use std::collections::{BTreeMap, BTreeSet};

use mb_url::Url;

use super::json::{self, Json};

/// Eine *module specifier map*: Schlüssel und Ziel, `None` für einen
/// Eintrag, der das Auflösen sperrt.
pub(crate) type SpecifierMap = Vec<(String, Option<Url>)>;

/// Eine Importmap.
#[derive(Clone, Debug, Default)]
pub(crate) struct ImportMap {
    pub(crate) imports: SpecifierMap,
    pub(crate) scopes: Vec<(String, SpecifierMap)>,
    /// URL und Integritätsangabe; geprüft wird sie erst mit Fetch über das
    /// Netz.
    pub(crate) integrity: Vec<(String, String)>,
}

/// Warum eine Importmap nicht gilt: die Art des Fehlers wie in JavaScript
/// und eine Meldung.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum ImportMapError {
    Syntax(String),
    Type(String),
}

impl std::fmt::Display for ImportMapError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ImportMapError::Syntax(message) => write!(formatter, "SyntaxError: {message}"),
            ImportMapError::Type(message) => write!(formatter, "TypeError: {message}"),
        }
    }
}

/// Ein *specifier resolution record* aus dem *resolved module set*: welche
/// Bezeichner ein Modul schon aufgelöst hat, damit eine spätere Importmap
/// sie nicht umlenkt.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct ResolvedModule {
    /// Die serialisierte Basis-URL.
    pub(crate) base: String,
    /// Der Bezeichner, als URL serialisiert, wenn er wie eine URL aussieht.
    pub(crate) specifier: String,
    /// Ob er keine URL ist oder eine mit besonderem Schema; nur dann
    /// gelten Präfixregeln für ihn.
    pub(crate) prefixable: bool,
}

/// Vergleicht nach Codeeinheiten (Infra, *code unit less than*).
fn by_code_units(a: &str, b: &str) -> Ordering {
    a.encode_utf16().cmp(b.encode_utf16())
}

/// Sortiert absteigend nach Codeeinheiten.
fn sort_descending<T>(map: &mut [(String, T)]) {
    map.sort_by(|(a, _), (b, _)| by_code_units(b, a));
}

/// Die Einträge, absteigend nach Codeeinheiten sortiert. Infra *set*
/// behält die Stelle eines Schlüssels, aber sortiert wird danach ohnehin.
fn sorted<T>(map: BTreeMap<String, T>) -> Vec<(String, T)> {
    let mut map: Vec<(String, T)> = map.into_iter().collect();
    sort_descending(&mut map);
    map
}

/// *resolve a URL-like module specifier*
pub(crate) fn resolve_url_like(specifier: &str, base: &Url) -> Option<Url> {
    if specifier.starts_with('/') || specifier.starts_with("./") || specifier.starts_with("../") {
        return Url::parse(specifier, Some(base)).ok();
    }
    Url::parse(specifier, None).ok()
}

/// Ob die Präfixregel `key` für `specifier` gilt: `key` endet mit `/`, ist
/// ein Präfix, und `specifier` ist keine URL oder eine mit besonderem
/// Schema.
fn prefix_applies(key: &str, specifier: &str, prefixable: bool) -> bool {
    key.ends_with('/') && specifier.starts_with(key) && prefixable
}

/// *resolve an imports match*: `Ok(None)`, wenn kein Eintrag passt.
fn resolve_imports_match(
    specifier: &str,
    as_url: Option<&Url>,
    map: &SpecifierMap,
) -> Result<Option<Url>, String> {
    let prefixable = as_url.is_none_or(Url::is_special);
    for (key, result) in map {
        if key == specifier {
            return match result {
                Some(url) => Ok(Some(url.clone())),
                None => Err(format!("{specifier} ist in der Importmap gesperrt")),
            };
        }
        if prefix_applies(key, specifier, prefixable) {
            let Some(result) = result else {
                return Err(format!("{specifier} ist in der Importmap gesperrt"));
            };
            let after_prefix = specifier.get(key.len()..).unwrap_or_default();
            let Ok(url) = Url::parse(after_prefix, Some(result)) else {
                return Err(format!("{specifier} ergibt mit der Importmap keine URL"));
            };
            // Nicht mit `../` aus dem Ziel des Präfixes hinaus.
            if !url.serialize(false).starts_with(&result.serialize(false)) {
                return Err(format!("{specifier} führt aus {key} hinaus"));
            }
            return Ok(Some(url));
        }
    }
    Ok(None)
}

impl ImportMap {
    /// *resolve a module specifier* mit `base` als Basis-URL des Skripts
    /// oder Dokuments, das importiert. Gibt auch den Eintrag für das
    /// *resolved module set* zurück; der Fehler ist ein TypeError.
    pub(crate) fn resolve(
        &self,
        base: &Url,
        specifier: &str,
    ) -> Result<(Url, ResolvedModule), String> {
        let serialized_base = base.serialize(false);
        let as_url = resolve_url_like(specifier, base);
        let normalized = as_url
            .as_ref()
            .map_or_else(|| specifier.to_owned(), |url| url.serialize(false));
        let mut result = None;
        for (prefix, imports) in &self.scopes {
            let applies = *prefix == serialized_base
                || (prefix.ends_with('/') && serialized_base.starts_with(prefix.as_str()));
            if applies
                && let Some(url) = resolve_imports_match(&normalized, as_url.as_ref(), imports)?
            {
                result = Some(url);
                break;
            }
        }
        if result.is_none() {
            result = resolve_imports_match(&normalized, as_url.as_ref(), &self.imports)?;
        }
        let prefixable = as_url.as_ref().is_none_or(Url::is_special);
        let Some(url) = result.or(as_url) else {
            return Err(format!("{specifier} ist kein gültiger Modulbezeichner"));
        };
        let record = ResolvedModule {
            base: serialized_base,
            specifier: normalized,
            prefixable,
        };
        Ok((url, record))
    }

    /// *merge existing and new import maps*: `new` kommt zu dieser Karte,
    /// ohne zu ändern, wie die Bezeichner in `resolved` aufgelöst werden,
    /// und ohne bestehende Einträge zu überschreiben.
    pub(crate) fn merge(&mut self, new: ImportMap, resolved: &BTreeSet<ResolvedModule>) {
        for (prefix, mut imports) in new.scopes {
            for record in resolved {
                if prefix == record.base
                    || (prefix.ends_with('/') && record.base.starts_with(prefix.as_str()))
                {
                    imports.retain(|(key, _)| {
                        *key != record.specifier
                            && !prefix_applies(key, &record.specifier, record.prefixable)
                    });
                }
            }
            match self
                .scopes
                .iter_mut()
                .find(|(existing, _)| *existing == prefix)
            {
                Some((_, old)) => merge_specifier_maps(old, imports),
                None => self.scopes.push((prefix, imports)),
            }
        }
        sort_descending(&mut self.scopes);
        let known: BTreeSet<String> = self.integrity.iter().map(|(url, _)| url.clone()).collect();
        self.integrity.extend(
            new.integrity
                .into_iter()
                .filter(|(url, _)| !known.contains(url)),
        );
        let mut imports = new.imports;
        for record in resolved {
            imports.retain(|(key, _)| {
                *key != record.specifier
                    && !prefix_applies(key, &record.specifier, record.prefixable)
            });
        }
        merge_specifier_maps(&mut self.imports, imports);
    }
}

/// *merge module specifier maps*: Schlüssel, die es schon gibt, bleiben,
/// wie sie sind; danach ist die Karte wieder sortiert.
fn merge_specifier_maps(old: &mut SpecifierMap, new: SpecifierMap) {
    let known: BTreeSet<String> = old.iter().map(|(key, _)| key.clone()).collect();
    old.extend(new.into_iter().filter(|(key, _)| !known.contains(key)));
    sort_descending(old);
}

/// *parse an import map string* mit `base` als Basis-URL der Importmap.
pub(crate) fn parse_import_map_string(
    input: &str,
    base: &Url,
) -> Result<ImportMap, ImportMapError> {
    let parsed = json::parse(input).map_err(ImportMapError::Syntax)?;
    import_map_from_json(&parsed, base)
}

/// Der Rest von *parse an import map string*, nach dem Lesen des JSON.
fn import_map_from_json(parsed: &Json, base: &Url) -> Result<ImportMap, ImportMapError> {
    let Some(top_level) = parsed.as_object() else {
        return Err(ImportMapError::Type(
            "eine Importmap muss ein JSON-Objekt sein".to_owned(),
        ));
    };
    let mut map = ImportMap::default();
    if let Some(imports) = parsed.get("imports") {
        let Some(imports) = imports.as_object() else {
            return Err(ImportMapError::Type(
                "imports muss ein Objekt sein".to_owned(),
            ));
        };
        map.imports = sort_and_normalize_specifier_map(imports, base);
    }
    if let Some(scopes) = parsed.get("scopes") {
        let Some(scopes) = scopes.as_object() else {
            return Err(ImportMapError::Type(
                "scopes muss ein Objekt sein".to_owned(),
            ));
        };
        map.scopes = sort_and_normalize_scopes(scopes, base)?;
    }
    if let Some(integrity) = parsed.get("integrity") {
        let Some(integrity) = integrity.as_object() else {
            return Err(ImportMapError::Type(
                "integrity muss ein Objekt sein".to_owned(),
            ));
        };
        map.integrity = normalize_integrity(integrity, base);
    }
    // Andere Schlüssel auf oberster Ebene wären eine Warnung.
    let _ = top_level;
    Ok(map)
}

/// *normalize a specifier key*
fn normalize_specifier_key(key: &str, base: &Url) -> Option<String> {
    if key.is_empty() {
        return None;
    }
    Some(resolve_url_like(key, base).map_or_else(|| key.to_owned(), |url| url.serialize(false)))
}

/// *sort and normalize a specifier map*
fn sort_and_normalize_specifier_map(original: &[(String, Json)], base: &Url) -> SpecifierMap {
    let mut normalized = BTreeMap::new();
    for (key, value) in original {
        let Some(normalized_key) = normalize_specifier_key(key, base) else {
            continue;
        };
        let address = value
            .as_str()
            .and_then(|value| resolve_url_like(value, base))
            .filter(|address| !key.ends_with('/') || address.serialize(false).ends_with('/'));
        normalized.insert(normalized_key, address);
    }
    sorted(normalized)
}

/// *sort and normalize scopes*
fn sort_and_normalize_scopes(
    original: &[(String, Json)],
    base: &Url,
) -> Result<Vec<(String, SpecifierMap)>, ImportMapError> {
    let mut normalized = BTreeMap::new();
    for (prefix, map) in original {
        let Some(map) = map.as_object() else {
            return Err(ImportMapError::Type(format!(
                "der Bereich {prefix} muss ein Objekt sein"
            )));
        };
        let Ok(prefix_url) = Url::parse(prefix, Some(base)) else {
            continue;
        };
        normalized.insert(
            prefix_url.serialize(false),
            sort_and_normalize_specifier_map(map, base),
        );
    }
    Ok(sorted(normalized))
}

/// *normalize a module integrity map*
fn normalize_integrity(original: &[(String, Json)], base: &Url) -> Vec<(String, String)> {
    let mut normalized = BTreeMap::new();
    for (key, value) in original {
        let (Some(url), Some(value)) = (resolve_url_like(key, base), value.as_str()) else {
            continue;
        };
        normalized.insert(url.serialize(false), value.to_owned());
    }
    normalized.into_iter().collect()
}

#[cfg(test)]
mod tests {
    use std::collections::{BTreeMap, BTreeSet};

    use mb_url::Url;

    use super::{ImportMap, import_map_from_json, parse_import_map_string};
    use crate::script::json::{self, Json};

    /// Ein Testobjekt aus `import-maps/data-driven/resources/` mit den
    /// geerbten Feldern seiner Eltern.
    #[derive(Clone, Default)]
    struct Inherited {
        name: String,
        import_map: Option<Json>,
        import_map_base: Option<String>,
        base: Option<String>,
    }

    /// Die Karte als JSON-Werte ohne Reihenfolge, wie sie die Tests
    /// erwarten.
    fn shape(map: &ImportMap) -> BTreeMap<String, Json> {
        let specifiers = |map: &super::SpecifierMap| {
            Json::Object(
                map.iter()
                    .map(|(key, url)| {
                        let url = url
                            .as_ref()
                            .map_or(Json::Null, |url| Json::String(url.serialize(false)));
                        (key.clone(), url)
                    })
                    .collect(),
            )
        };
        let mut shape = BTreeMap::new();
        shape.insert("imports".to_owned(), specifiers(&map.imports));
        shape.insert(
            "scopes".to_owned(),
            Json::Object(
                map.scopes
                    .iter()
                    .map(|(prefix, map)| (prefix.clone(), specifiers(map)))
                    .collect(),
            ),
        );
        if !map.integrity.is_empty() {
            shape.insert(
                "integrity".to_owned(),
                Json::Object(
                    map.integrity
                        .iter()
                        .map(|(url, value)| (url.clone(), Json::String(value.clone())))
                        .collect(),
                ),
            );
        }
        shape
    }

    /// Objekte ohne Rücksicht auf die Reihenfolge der Schlüssel.
    fn unordered(value: &Json) -> String {
        match value {
            Json::Object(entries) => {
                let sorted: BTreeMap<&String, String> = entries
                    .iter()
                    .map(|(key, value)| (key, unordered(value)))
                    .collect();
                format!("{sorted:?}")
            }
            other => format!("{other:?}"),
        }
    }

    fn run(value: &Json, inherited: &Inherited, checked: &mut usize) {
        let mut own = inherited.clone();
        if let Some(name) = value.get("name").and_then(Json::as_str) {
            own.name = name.to_owned();
        }
        if let Some(map) = value.get("importMap") {
            own.import_map = Some(map.clone());
        }
        if let Some(base) = value.get("importMapBaseURL").and_then(Json::as_str) {
            own.import_map_base = Some(base.to_owned());
        }
        if let Some(base) = value.get("baseURL").and_then(Json::as_str) {
            own.base = Some(base.to_owned());
        }
        if let Some(tests) = value.get("tests").and_then(Json::as_object) {
            for (name, test) in tests {
                let mut child = own.clone();
                child.name = format!("{}: {name}", own.name);
                run(test, &child, checked);
            }
            return;
        }
        let map_base = own.import_map_base.as_deref().expect("importMapBaseURL");
        let map_base = Url::parse(map_base, None).expect("Basis der Importmap");
        let parsed = match own.import_map.as_ref().expect("importMap") {
            Json::String(text) => parse_import_map_string(text, &map_base),
            map => import_map_from_json(map, &map_base),
        };
        if let Some(expected) = value.get("expectedParsedImportMap") {
            match (expected, &parsed) {
                (Json::Null, parsed) => assert!(parsed.is_err(), "{}", own.name),
                (expected, Ok(map)) => {
                    let mut expected_shape: BTreeMap<String, Json> = expected
                        .as_object()
                        .expect("Objekt")
                        .iter()
                        .cloned()
                        .collect();
                    expected_shape
                        .entry("imports".to_owned())
                        .or_insert(Json::Object(Vec::new()));
                    expected_shape
                        .entry("scopes".to_owned())
                        .or_insert(Json::Object(Vec::new()));
                    let ours: BTreeMap<String, String> = shape(map)
                        .iter()
                        .map(|(key, value)| (key.clone(), unordered(value)))
                        .collect();
                    let theirs: BTreeMap<String, String> = expected_shape
                        .iter()
                        .map(|(key, value)| (key.clone(), unordered(value)))
                        .collect();
                    assert_eq!(ours, theirs, "{}", own.name);
                }
                (_, Err(error)) => panic!("{}: {error}", own.name),
            }
            *checked += 1;
        }
        let Some(results) = value.get("expectedResults").and_then(Json::as_object) else {
            return;
        };
        let map = parsed.unwrap_or_else(|error| panic!("{}: {error}", own.name));
        let base = Url::parse(own.base.as_deref().expect("baseURL"), None).expect("Basis-URL");
        for (specifier, expected) in results {
            let resolved = map
                .resolve(&base, specifier)
                .ok()
                .map(|(url, _)| url.serialize(false));
            assert_eq!(
                resolved.as_deref(),
                expected.as_str(),
                "{}: {specifier}",
                own.name
            );
            *checked += 1;
        }
    }

    #[test]
    fn wpt_data_driven_import_maps() {
        let directory = "import-maps/data-driven/resources";
        let mut checked = 0;
        for file in testdata::files("wpt", directory, "json") {
            let text = testdata::read("wpt", &format!("{directory}/{file}"));
            let value = json::parse(&text).unwrap_or_else(|error| panic!("{file}: {error}"));
            let inherited = Inherited {
                name: file.clone(),
                ..Inherited::default()
            };
            run(&value, &inherited, &mut checked);
        }
        // Alle Erwartungen der Dateien beim festen Commit der WPT.
        assert_eq!(checked, 264);
    }

    fn url(text: &str) -> Url {
        Url::parse(text, None).expect("URL")
    }

    fn map(text: &str) -> ImportMap {
        parse_import_map_string(text, &url("https://example.com/app/")).expect("Importmap")
    }

    fn resolve(map: &ImportMap, base: &str, specifier: &str) -> Option<String> {
        map.resolve(&url(base), specifier)
            .ok()
            .map(|(url, _)| url.serialize(false))
    }

    #[test]
    fn merging_keeps_old_rules_and_resolved_specifiers() {
        let base = "https://example.com/app/main.js";
        let mut first = map(r#"{"imports": {"a": "/a1.js", "lib/": "/lib1/"}}"#);
        let mut resolved = BTreeSet::new();
        // `b` lässt sich noch nicht auflösen; das zählt nicht als aufgelöst.
        assert!(first.resolve(&url(base), "b").is_err());
        let (_, record) = first.resolve(&url(base), "./c.js").expect("URL");
        resolved.insert(record);
        first.merge(
            map(
                r#"{"imports": {"a": "/a2.js", "b": "/b.js", "lib/x/": "/x/", "./c.js": "/c2.js",
                    "https:/": "/alles.js"},
                    "scopes": {"/app/": {"./c.js": "/c3.js", "d": "/d.js"}}}"#,
            ),
            &resolved,
        );
        // Alte Regeln bleiben, neue kommen dazu und sind nach Länge geordnet.
        assert_eq!(
            resolve(&first, base, "a").as_deref(),
            Some("https://example.com/a1.js")
        );
        assert_eq!(
            resolve(&first, base, "b").as_deref(),
            Some("https://example.com/b.js")
        );
        assert_eq!(
            resolve(&first, base, "lib/y.js").as_deref(),
            Some("https://example.com/lib1/y.js")
        );
        assert_eq!(
            resolve(&first, base, "lib/x/z.js").as_deref(),
            Some("https://example.com/x/z.js")
        );
        assert_eq!(
            resolve(&first, base, "d").as_deref(),
            Some("https://example.com/d.js")
        );
        // Was schon aufgelöst war, bleibt so, auch über eine Präfixregel.
        assert_eq!(
            resolve(&first, base, "./c.js").as_deref(),
            Some("https://example.com/app/c.js")
        );
    }

    #[test]
    fn errors_are_syntax_or_type_errors() {
        let base = url("https://example.com/");
        assert!(matches!(
            parse_import_map_string("{", &base),
            Err(super::ImportMapError::Syntax(_))
        ));
        for text in [
            "[]",
            r#"{"imports": []}"#,
            r#"{"scopes": {"/a/": 1}}"#,
            r#"{"integrity": 1}"#,
        ] {
            assert!(
                matches!(
                    parse_import_map_string(text, &base),
                    Err(super::ImportMapError::Type(_))
                ),
                "{text}"
            );
        }
    }
}
