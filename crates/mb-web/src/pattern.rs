//! Der Abgleich mit dem Attribut `pattern` für mb-dom
//! ([`mb_dom::validity::PatternMatcher`]) über die regulären Ausdrücke von
//! mb-js ([`PatternAttribute`]). Jede Seite setzt ihn in ihr Dokument
//! ([`install`]); mb-style und die Bindings fragen dann dasselbe.
//!
//! Ein Abgleich, der zu lange zurückverfolgt, endet nach [`MATCH_WORK`],
//! und der Wert gilt als unpassend, so wie die Browser eine Rückverfolgung
//! ohne Ende abbrechen (WPT `infinite_backtracking.tentative.html`). Sagt
//! das Budget des Aufrufers nein, gibt es kein Ergebnis.

#![forbid(unsafe_code)]

use mb_base::DomString;
use mb_dom::Document;
use mb_dom::validity::PatternMatch;
use mb_js::regexp::{Interrupted, PatternAttribute};

/// So viele Bytes dürfen ein übersetztes Muster und der Stapel eines
/// Abgleichs belegen. Festgelegt von diesem Browser.
const BYTES: usize = 4 << 20;

/// So viel Arbeit (Befehle der Maschine) darf ein Abgleich eines Werts
/// tun. Festgelegt von diesem Browser: einige Millisekunden.
const MATCH_WORK: u64 = 1 << 20;

/// So viele Codeeinheiten des Musters zählen wie ein Knoten.
const UNITS_PER_NODE: usize = 16;

/// Setzt den Abgleich in `document`.
pub(crate) fn install(document: &mut Document) {
    document.set_pattern_matcher(match_pattern);
}

/// Die Arbeit der Maschine in Knoten: Ein Schritt eines Skripts sind acht
/// Befehle, ein Schritt des Hosts sechzehn Knoten.
fn nodes(work: u64) -> usize {
    usize::try_from(work.saturating_mul(2)).unwrap_or(usize::MAX)
}

/// Ob jeder Wert aus `values` ganz auf `pattern` passt.
fn match_pattern(
    pattern: &DomString,
    values: &[DomString],
    work: &mut dyn FnMut(usize) -> bool,
) -> Option<PatternMatch> {
    let source: Vec<u16> = pattern.code_units().collect();
    if !work(source.len().div_ceil(UNITS_PER_NODE)) {
        return None;
    }
    let compiled = {
        let mut spend = |units: u64| work(nodes(units));
        match PatternAttribute::compile(&source, BYTES, &mut spend) {
            Ok(Some(compiled)) => compiled,
            Ok(None) => return Some(PatternMatch::NoPattern),
            Err(_) => return None,
        }
    };
    for value in values {
        let input: Vec<u16> = value.code_units().collect();
        let mut used = 0u64;
        let mut refused = false;
        let mut spend = |units: u64| {
            if !work(nodes(units)) {
                refused = true;
                return false;
            }
            used = used.saturating_add(units);
            used <= MATCH_WORK
        };
        match compiled.matches(&input, BYTES, &mut spend) {
            Ok(true) => {}
            Ok(false) => return Some(PatternMatch::Mismatch),
            Err(Interrupted::Stopped) if refused => return None,
            // Zu lange oder zu tief zurückverfolgt: unpassend.
            Err(Interrupted::Stopped | Interrupted::Memory) => return Some(PatternMatch::Mismatch),
        }
    }
    Some(PatternMatch::Matches)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(pattern: &str, values: &[&str]) -> Option<PatternMatch> {
        let values: Vec<DomString> = values.iter().map(|value| DomString::from(*value)).collect();
        match_pattern(&DomString::from(pattern), &values, &mut |_| true)
    }

    #[test]
    fn every_value_must_match() {
        assert_eq!(run("[a-z]+", &["abc", "de"]), Some(PatternMatch::Matches));
        assert_eq!(run("[a-z]+", &["abc", "DE"]), Some(PatternMatch::Mismatch));
        assert_eq!(run("(", &["x"]), Some(PatternMatch::NoPattern));
    }

    #[test]
    fn endless_backtracking_counts_as_a_mismatch() {
        assert_eq!(
            run("(\\d+)*$", &["12345678901234567890123456789123456789z"]),
            Some(PatternMatch::Mismatch)
        );
    }

    #[test]
    fn a_refusing_budget_gives_no_result() {
        let values = [DomString::from("aaaa")];
        let mut calls = 0;
        let mut work = |_| {
            calls += 1;
            calls < 2
        };
        assert_eq!(
            match_pattern(&DomString::from("a{1000}"), &values, &mut work),
            None
        );
    }
}
