//! Spiegelnde Attribute (HTML, Abschnitt 2.6.1, *Reflecting content
//! attributes in IDL attributes*): Ein IDL-Attribut wie `title` oder
//! `href` liest und schreibt ein Inhaltsattribut ohne Namensraum.
//!
//! Jede Schnittstelle hat dafür eine Tabelle aus IDL-Name, Inhaltsattribut
//! und Art ([`Kind`]); das Makro [`reflect!`] macht daraus Getter, Setter
//! und die Attribute für `mixin_attributes`. Getter und Setter prüfen die
//! Marke ihrer Schnittstelle und rufen dann [`get`] und [`set`].
//!
//! Die Arten folgen den Typen der IDL-Attribute:
//!
//! - `DOMString`: der Wert oder die leere Zeichenkette; mit
//!   [LegacyNullToEmptyString] schreibt *null* die leere.
//! - `USVString`, der eine URL spiegelt: gegen die Basis des Dokuments
//!   aufgelöst; lässt sich der Wert nicht lesen, er selbst.
//! - `boolean`: ob es das Attribut gibt.
//! - `long` und `unsigned long`, auch *limited to only non-negative
//!   numbers*, *only positive numbers*, *with fallback* und *clamped to the
//!   range*, nach den Regeln zum Lesen ganzer Zahlen (Abschnitt 2.3.4.1).
//! - aufgezählte Attribute (Abschnitt 2.3.3) mit Schlüsselwörtern und
//!   Vorgaben für ein fehlendes, ungültiges und leeres Attribut, auch als
//!   `DOMString?`.
//!
//! Eine Zeichenkette in einen Zustand aufzulösen kostet wie ein Durchlauf
//! über die Attribute des Elements; Schreiben bezahlt sich wie
//! `setAttribute`.

#![forbid(unsafe_code)]

use mb_base::DomString;
use mb_dom::{DomError, NodeId};
use mb_js::agent::{Agent, Completion};
use mb_js::builtin::BuiltinCall;
use mb_js::heap::{Local, Scope};
use mb_js::platform::Interface;
use mb_js::platform::idl::{self, Integer};
use mb_url::Url;

use super::attributes::{attribute_value, remove_attribute_value, set_attribute_value};
use super::node::this_node;
use super::{
    boolean, dom_string_value, null, number, require_arguments, str_value, throw_dom_error,
    to_dom_string, to_dom_string_null_empty,
};
use crate::script::host::WindowHost;

/// Die Schlüsselwörter eines aufgezählten Attributs.
pub(crate) struct Keywords {
    /// Jedes Schlüsselwort mit dem kanonischen Schlüsselwort seines
    /// Zustands; verglichen wird ohne Unterschied der ASCII-Groß- und
    /// Kleinschreibung.
    pub(crate) keywords: &'static [(&'static str, &'static str)],
    /// *missing value default*
    pub(crate) missing: Option<&'static str>,
    /// *invalid value default*
    pub(crate) invalid: Option<&'static str>,
    /// *empty value default*
    pub(crate) empty: Option<&'static str>,
    /// Ob das IDL-Attribut `DOMString?` ist: Ohne Zustand gibt es *null*,
    /// und *null* entfernt das Attribut.
    pub(crate) nullable: bool,
}

impl Keywords {
    /// Schlüsselwörter, die selbst kanonisch sind, ohne Vorgaben.
    pub(crate) const fn plain(keywords: &'static [(&'static str, &'static str)]) -> Keywords {
        Keywords {
            keywords,
            missing: None,
            invalid: None,
            empty: None,
            nullable: false,
        }
    }

    /// Das kanonische Schlüsselwort für den Wert `value` des Attributs
    /// (`None`, wenn es fehlt), `None` ohne Zustand.
    pub(crate) fn state(&self, value: Option<&DomString>) -> Option<&'static str> {
        let Some(value) = value else {
            return self.missing;
        };
        let text = value.to_string_lossy();
        if let Some(&(_, canonical)) = self
            .keywords
            .iter()
            .find(|(keyword, _)| text.eq_ignore_ascii_case(keyword))
        {
            return Some(canonical);
        }
        if text.is_empty() && self.empty.is_some() {
            return self.empty;
        }
        self.invalid
    }
}

/// Wie ein IDL-Attribut sein Inhaltsattribut spiegelt.
#[derive(Clone, Copy)]
pub(crate) enum Kind {
    /// `DOMString`
    Str,
    /// `[LegacyNullToEmptyString] DOMString`
    NullToEmpty,
    /// `USVString`, der eine URL spiegelt.
    Url,
    /// Wie [`Kind::Url`], aber ohne Attribut oder mit leerem Attribut die
    /// URL des Dokuments (`action`, `formAction`).
    FormAction,
    /// `boolean`
    Boolean,
    /// `long` mit Vorgabewert.
    Long(i32),
    /// `long`, *limited to only non-negative numbers*.
    NonNegative(i32),
    /// `unsigned long` mit Vorgabewert.
    Unsigned(u32),
    /// `unsigned long`, *limited to only positive numbers*.
    Positive(u32),
    /// `unsigned long`, *limited to only positive numbers with fallback*.
    PositiveWithFallback(u32),
    /// `unsigned long`, *clamped to the range* [`min`, `max`].
    Clamped { min: u32, max: u32, default: u32 },
    /// Ein aufgezähltes Attribut.
    Enumerated(&'static Keywords),
}

/// Ein spiegelndes IDL-Attribut: sein Inhaltsattribut und seine Art.
pub(crate) struct Reflected {
    pub(crate) attribute: &'static str,
    pub(crate) kind: Kind,
}

/// Die größte Zahl, die ein `long` oder `unsigned long` aus einem
/// Inhaltsattribut sein darf, 2^31 − 1.
const MAX: i64 = 2_147_483_647;

/// Macht aus einer Tabelle spiegelnder Attribute das Modul `$module` mit
/// Gettern, Settern und `ATTRIBUTES`, `MIXINS` für eine Schnittstelle
/// `$interface` im umgebenden Modul.
macro_rules! reflect {
    ($module:ident for $interface:ident { $($idl:literal = $attribute:literal : $kind:expr),+ $(,)? }) => {
        mod $module {
            #[allow(unused_imports)]
            use super::*;
            use mb_js::agent::{Agent, Completion};
            use mb_js::builtin::{Builtin, BuiltinCall};
            use mb_js::heap::{Local, Scope};
            use mb_js::platform::Attribute;
            use $crate::bindings::entry;
            use $crate::bindings::reflect::{self, Reflected};

            const NAMES: [&str; [$($idl),+].len()] = [$($idl),+];

            static ENTRIES: [Reflected; NAMES.len()] =
                [$(Reflected { attribute: $attribute, kind: $kind }),+];

            fn get<'s, const INDEX: usize>(
                agent: &mut Agent,
                scope: &'s Scope,
                call: &BuiltinCall<'_, '_>,
            ) -> Completion<Local<'s>> {
                reflect::get(agent, scope, call, &super::$interface, &ENTRIES[INDEX])
            }

            fn set<'s, const INDEX: usize>(
                agent: &mut Agent,
                scope: &'s Scope,
                call: &BuiltinCall<'_, '_>,
            ) -> Completion<Local<'s>> {
                reflect::set(agent, scope, call, &super::$interface, &ENTRIES[INDEX])
            }

            static GETTERS: [Builtin; NAMES.len()] = [$(entry(
                concat!("get ", $idl),
                0,
                get::<{ reflect::position(&NAMES, $idl) }>,
            )),+];

            // Jedes spiegelnde Attribut hat [CEReactions].
            static SETTERS: [Builtin; NAMES.len()] = [$(entry(
                concat!("set ", $idl),
                1,
                ce_reactions!(set::<{ reflect::position(&NAMES, $idl) }>),
            )),+];

            pub(crate) static ATTRIBUTES: [Attribute; NAMES.len()] = [$(Attribute::writable(
                $idl,
                &GETTERS[reflect::position(&NAMES, $idl)],
                &SETTERS[reflect::position(&NAMES, $idl)],
            )),+];
        }
    };
}

pub(crate) use reflect;

/// Die Stelle von `name` in `names`; ein Name, den es nicht gibt, hält
/// schon das Übersetzen an.
pub(crate) const fn position(names: &[&str], name: &str) -> usize {
    let mut index = 0;
    while index < names.len() {
        if same(names[index], name) {
            return index;
        }
        index += 1;
    }
    panic!("unbekanntes Attribut");
}

const fn same(first: &str, second: &str) -> bool {
    let (first, second) = (first.as_bytes(), second.as_bytes());
    if first.len() != second.len() {
        return false;
    }
    let mut index = 0;
    while index < first.len() {
        if first[index] != second[index] {
            return false;
        }
        index += 1;
    }
    true
}

/// Der Getter eines spiegelnden Attributs von `interface`.
pub(crate) fn get<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
    interface: &'static Interface,
    entry: &Reflected,
) -> Completion<Local<'s>> {
    let (host, node) = this_node(agent, scope, call, interface)?;
    let value = attribute_value(agent, &host, node, entry.attribute)?;
    // Nur die Arten mit Zahlen lesen den Wert als Zahl.
    let integer = || value.as_ref().and_then(parse_integer);
    let non_negative = || integer().filter(|&value| value >= 0);
    Ok(match entry.kind {
        Kind::Str | Kind::NullToEmpty => {
            return dom_string_value(agent, scope, &value.unwrap_or_default());
        }
        Kind::Url => match value {
            Some(value) => return url_value(agent, scope, &host, node, &value),
            None => str_value(agent, scope, "")?,
        },
        Kind::FormAction => match value {
            Some(value) if !value.is_empty() => {
                return url_value(agent, scope, &host, node, &value);
            }
            _ => {
                let document = host.document.borrow().document_of(node);
                str_value(agent, scope, &host.document_url(document).serialize(false))?
            }
        },
        Kind::Boolean => boolean(agent, scope, value.is_some()),
        Kind::Long(default) => {
            let value = integer()
                .and_then(|value| i32::try_from(value).ok())
                .unwrap_or(default);
            number(agent, scope, f64::from(value))
        }
        Kind::NonNegative(default) => {
            let value = non_negative()
                .and_then(|value| i32::try_from(value).ok())
                .unwrap_or(default);
            number(agent, scope, f64::from(value))
        }
        Kind::Unsigned(default) => {
            let value = non_negative()
                .filter(|&value| value <= MAX)
                .and_then(|value| u32::try_from(value).ok())
                .unwrap_or(default);
            number(agent, scope, f64::from(value))
        }
        Kind::Positive(default) | Kind::PositiveWithFallback(default) => {
            let value = non_negative()
                .filter(|&value| value > 0 && value <= MAX)
                .and_then(|value| u32::try_from(value).ok())
                .unwrap_or(default);
            number(agent, scope, f64::from(value))
        }
        Kind::Clamped { min, max, default } => {
            let value = non_negative().map_or(default, |value| {
                let clamped = value.clamp(i64::from(min), i64::from(max));
                u32::try_from(clamped).unwrap_or(default)
            });
            number(agent, scope, f64::from(value))
        }
        Kind::Enumerated(keywords) => match keywords.state(value.as_ref()) {
            Some(keyword) => str_value(agent, scope, keyword)?,
            None if keywords.nullable => null(agent, scope),
            None => str_value(agent, scope, "")?,
        },
    })
}

/// Der Setter eines spiegelnden Attributs von `interface`.
pub(crate) fn set<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    call: &BuiltinCall<'_, '_>,
    interface: &'static Interface,
    entry: &Reflected,
) -> Completion<Local<'s>> {
    let (host, node) = this_node(agent, scope, call, interface)?;
    require_arguments(agent, call, 1)?;
    let value = call.argument(agent, scope, 0);
    let text = match entry.kind {
        Kind::Str => Some(to_dom_string(agent, scope, value)?),
        Kind::Enumerated(keywords) => {
            if keywords.nullable && idl::is_nullish(agent, value) {
                None
            } else {
                Some(to_dom_string(agent, scope, value)?)
            }
        }
        Kind::NullToEmpty => Some(to_dom_string_null_empty(agent, scope, value)?),
        Kind::Url | Kind::FormAction => {
            let string = idl::to_usv_string(agent, scope, value)?;
            let units = idl::string_units_charged(agent, string)?;
            Some(DomString::from_code_units(&units))
        }
        Kind::Boolean => idl::to_boolean(agent, value).then(DomString::default),
        Kind::Long(_) => {
            let value = idl::to_long(agent, scope, value, Integer::Wrap)?;
            Some(DomString::from(value.to_string().as_str()))
        }
        Kind::NonNegative(_) => {
            let value = idl::to_long(agent, scope, value, Integer::Wrap)?;
            if value < 0 {
                return Err(throw_dom_error(
                    agent,
                    scope,
                    call.realm,
                    DomError::IndexSize,
                ));
            }
            Some(DomString::from(value.to_string().as_str()))
        }
        Kind::Unsigned(default)
        | Kind::Positive(default)
        | Kind::PositiveWithFallback(default)
        | Kind::Clamped { default, .. } => {
            let value = idl::to_unsigned_long(agent, scope, value, Integer::Wrap)?;
            let positive = matches!(entry.kind, Kind::Positive(_));
            if positive && value == 0 {
                return Err(throw_dom_error(
                    agent,
                    scope,
                    call.realm,
                    DomError::IndexSize,
                ));
            }
            let minimum =
                u32::from(positive || matches!(entry.kind, Kind::PositiveWithFallback(_)));
            let value = if value >= minimum && i64::from(value) <= MAX {
                value
            } else {
                default
            };
            Some(DomString::from(value.to_string().as_str()))
        }
    };
    match text {
        Some(text) => set_attribute_value(agent, scope, &host, node, entry.attribute, text)?,
        None => remove_attribute_value(agent, scope, &host, node, entry.attribute)?,
    }
    Ok(idl::undefined(agent, scope))
}

/// Der Wert eines Attributs, das eine URL spiegelt: gegen die Basis des
/// Dokuments von `node` aufgelöst und serialisiert, sonst der Wert selbst.
pub(crate) fn url_value<'s>(
    agent: &mut Agent,
    scope: &'s Scope,
    host: &WindowHost,
    node: NodeId,
    value: &DomString,
) -> Completion<Local<'s>> {
    match resolve(host, node, value) {
        Some(url) => str_value(agent, scope, &url.serialize(false)),
        None => dom_string_value(agent, scope, value),
    }
}

/// *encoding-parse a URL* gegen die Basis des Dokuments von `node`, mit
/// dessen Kodierung.
pub(crate) fn resolve(host: &WindowHost, node: NodeId, value: &DomString) -> Option<Url> {
    let base = host.base_of(node);
    Url::parse_with_encoding(
        &value.to_string_lossy(),
        Some(&base),
        host.encoding_of(node),
    )
    .ok()
}

/// *rules for parsing integers* (HTML, Abschnitt 2.3.4.1): ASCII-Leerraum,
/// ein Vorzeichen und mindestens eine Ziffer; was danach kommt, zählt
/// nicht. Sehr große Zahlen bleiben bei der größten von `i64` stehen.
pub(crate) fn parse_integer(value: &DomString) -> Option<i64> {
    let mut units = value.code_units().peekable();
    while units
        .peek()
        .is_some_and(|unit| matches!(unit, 0x09 | 0x0A | 0x0C | 0x0D | 0x20))
    {
        units.next();
    }
    let negative = match units.peek() {
        Some(0x2D) => {
            units.next();
            true
        }
        Some(0x2B) => {
            units.next();
            false
        }
        _ => false,
    };
    let mut result: i64 = 0;
    let mut digits = false;
    while let Some(unit) = units.peek().copied() {
        if !(0x30..=0x39).contains(&unit) {
            break;
        }
        digits = true;
        result = result
            .saturating_mul(10)
            .saturating_add(i64::from(unit.saturating_sub(0x30)));
        units.next();
    }
    digits.then(|| {
        if negative {
            result.saturating_neg()
        } else {
            result
        }
    })
}
