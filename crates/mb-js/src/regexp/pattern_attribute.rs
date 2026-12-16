//! Das Muster aus dem Attribut `pattern` eines `input` (HTML, Abschnitt
//! 4.10.5.3.6): die *compiled pattern regular expression* und der Abgleich
//! eines Werts mit ihr, ohne Agent und ohne Heap.
//!
//! Wer abgleicht, gibt Platz und Arbeit selbst vor: `bytes` begrenzt das
//! Programm und den Stapel der Rückverfolgung, `spend` nimmt die Arbeit
//! entgegen wie [`super::program::Budget::spend`]. So kann ein Browser einen
//! Abgleich, der zu lange zurückverfolgt, abbrechen und als „passt nicht“
//! werten, wie es die Browser tun.

#![forbid(unsafe_code)]

use super::compile::{CompileError, compile};
use super::matcher::{Stop, execute};
use super::program::{Budget, Program};
use super::{Flags, parse};

/// Ein übersetztes Muster `^(?:…)$` mit dem Flag `v`.
pub struct PatternAttribute {
    program: Program,
}

/// Warum ein Übersetzen oder Abgleich vor seinem Ende aufhörte.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Interrupted {
    /// `spend` hat abgebrochen.
    Stopped,
    /// Der Stapel der Rückverfolgung bräuchte mehr als `bytes`, oder die
    /// Eingabe ist zu lang für Stellen in 32 Bit.
    Memory,
}

impl PatternAttribute {
    /// Die *compiled pattern regular expression* zu `source`: `Ok(None)`,
    /// wenn `source` mit dem Flag `v` kein gültiges Muster ist; dann gilt
    /// keine Einschränkung. Sonst das Muster `^(?:source)$`, ebenfalls mit
    /// `v`. Wäre das Programm größer als `bytes`, gilt das wie ein Fehler
    /// von RegExpCreate: kein Muster.
    pub fn compile(
        source: &[u16],
        bytes: usize,
        spend: &mut dyn FnMut(u64) -> bool,
    ) -> Result<Option<PatternAttribute>, Interrupted> {
        let flags = Flags {
            unicode_sets: true,
            ..Flags::default()
        };
        if parse(source, flags).is_err() {
            return Ok(None);
        }
        let mut anchored: Vec<u16> = "^(?:".encode_utf16().collect();
        anchored.extend_from_slice(source);
        anchored.extend(")$".encode_utf16());
        let Ok(pattern) = parse(&anchored, flags) else {
            return Ok(None);
        };
        match compile(&pattern, flags, Budget { bytes, spend }) {
            Ok(program) => Ok(Some(PatternAttribute { program })),
            Err(CompileError::Unsupported | CompileError::TooLarge) => Ok(None),
            Err(CompileError::Stopped) => Err(Interrupted::Stopped),
        }
    }

    /// Ob `value` ganz auf das Muster passt (RegExpBuiltinExec ab Stelle 0
    /// liefert einen Treffer). Das Muster ist verankert, darum genügt ein
    /// Versuch am Anfang.
    pub fn matches(
        &self,
        value: &[u16],
        bytes: usize,
        spend: &mut dyn FnMut(u64) -> bool,
    ) -> Result<bool, Interrupted> {
        match execute(&self.program, value, 0, true, Budget { bytes, spend }) {
            Ok(found) => Ok(found.is_some()),
            Err(Stop::Memory) => Err(Interrupted::Memory),
            Err(Stop::Stopped) => Err(Interrupted::Stopped),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const BYTES: usize = 1 << 20;

    fn units(text: &str) -> Vec<u16> {
        text.encode_utf16().collect()
    }

    fn matches(pattern: &str, value: &str) -> Option<bool> {
        let mut spend = |_| true;
        let compiled = PatternAttribute::compile(&units(pattern), BYTES, &mut spend)
            .expect("nicht abgebrochen")?;
        Some(
            compiled
                .matches(&units(value), BYTES, &mut spend)
                .expect("nicht abgebrochen"),
        )
    }

    #[test]
    fn the_whole_value_must_match() {
        assert_eq!(matches("[A-Z]+", "ABC"), Some(true));
        assert_eq!(matches("[A-Z]+", "ABC123"), Some(false));
        assert_eq!(matches("a|b", "ab"), Some(false));
        assert_eq!(matches("a|b", "b"), Some(true));
        assert_eq!(matches("", ""), Some(true));
    }

    #[test]
    fn patterns_use_the_v_flag() {
        assert_eq!(matches("a\\u{10FFFF}", "a\u{10FFFF}"), Some(true));
        assert_eq!(matches("[\\p{L}--[a-z]]", "A"), Some(true));
        assert_eq!(matches("[\\p{L}--[a-z]]", "a"), Some(false));
        assert_eq!(
            matches("\\u1234\\cx[5-\\[]{2}", "\u{1234}\u{18}[6"),
            Some(true)
        );
    }

    #[test]
    fn invalid_patterns_mean_no_constraint() {
        assert_eq!(matches("(abc", "de"), None);
        assert_eq!(matches("[(]", "x"), None);
        // Das Muster darf nicht aus seiner Gruppe ausbrechen.
        assert_eq!(matches("a)(b", "de"), None);
    }

    #[test]
    fn spending_can_stop_a_match() {
        let mut generous = |_| true;
        let compiled = PatternAttribute::compile(&units("(\\d+)*$"), BYTES, &mut generous)
            .expect("nicht abgebrochen")
            .expect("ein Muster");
        let mut left = 100_000u64;
        let mut spend = |work: u64| {
            left = left.saturating_sub(work);
            left > 0
        };
        let value = units("12345678901234567890123456789123456789z");
        assert_eq!(
            compiled.matches(&value, BYTES, &mut spend),
            Err(Interrupted::Stopped)
        );
        let mut never = |_| false;
        assert_eq!(
            PatternAttribute::compile(&units("a{1000}"), BYTES, &mut never).err(),
            Some(Interrupted::Stopped)
        );
    }
}
