//! Die Zeichen des Eingabestroms (HTML Standard, „The input stream“), in
//! die Skripte mit `document.write()` an der Einfügestelle schreiben.

use mb_base::CodePoint;

/// Die Zeichen des Eingabestroms als Lückenpuffer: vor der Lücke in ihrer
/// Reihenfolge, dahinter umgekehrt. Geschrieben wird immer an der
/// Einfügestelle, und die liegt dort, wo zuletzt geschrieben wurde, oder
/// dahinter, wo der Tokenizer gerade steht. So verschiebt nicht jedes
/// `document.write()` den ganzen Rest des Dokuments, nur die Zeichen
/// zwischen der alten und der neuen Stelle.
#[derive(Debug, Default)]
pub(super) struct Input {
    front: Vec<CodePoint>,
    /// Die Zeichen hinter der Lücke, das letzte des Stroms zuerst.
    back: Vec<CodePoint>,
}

impl Input {
    pub(super) fn new(code_points: Vec<CodePoint>) -> Input {
        Input {
            front: code_points,
            back: Vec::new(),
        }
    }

    pub(super) fn len(&self) -> usize {
        self.front.len().saturating_add(self.back.len())
    }

    /// Das Zeichen an `index`, `None` hinter dem letzten.
    pub(super) fn get(&self, index: usize) -> Option<CodePoint> {
        match index.checked_sub(self.front.len()) {
            None => self.front.get(index).copied(),
            Some(behind) => {
                let from_end = self.back.len().checked_sub(behind)?.checked_sub(1)?;
                self.back.get(from_end).copied()
            }
        }
    }

    /// Bis zu `count` Zeichen ab `from`.
    pub(super) fn window(&self, from: usize, count: usize) -> Vec<CodePoint> {
        (from..)
            .take(count)
            .map_while(|index| self.get(index))
            .collect()
    }

    /// Fügt `text` vor dem Zeichen an `at` ein, hinter dem letzten, wenn
    /// `at` dort oder dahinter liegt.
    pub(super) fn insert(&mut self, at: usize, text: &[CodePoint]) {
        self.move_gap(at);
        self.front.extend_from_slice(text);
    }

    /// Legt die Lücke vor das Zeichen an `at`.
    fn move_gap(&mut self, at: usize) {
        let at = at.min(self.len());
        match self.front.len().checked_sub(at) {
            Some(0) => {}
            Some(_) => self.back.extend(self.front.drain(at..).rev()),
            None => {
                let count = at.saturating_sub(self.front.len());
                let start = self.back.len().saturating_sub(count);
                self.front.extend(self.back.drain(start..).rev());
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(input: &Input) -> String {
        (0..input.len())
            .filter_map(|index| input.get(index).and_then(|cp| cp.to_char()))
            .collect()
    }

    fn code_points(text: &str) -> Vec<CodePoint> {
        text.chars().map(CodePoint::from).collect()
    }

    #[test]
    fn writing_anywhere_keeps_the_order() {
        let mut input = Input::new(code_points("abcdef"));
        input.insert(2, &code_points("12"));
        assert_eq!(text(&input), "ab12cdef");
        // Weiter vorn, dann hinter der Lücke, dann am Ende und am Anfang.
        input.insert(1, &code_points("x"));
        assert_eq!(text(&input), "axb12cdef");
        input.insert(7, &code_points("y"));
        assert_eq!(text(&input), "axb12cdyef");
        input.insert(99, &code_points("z"));
        assert_eq!(text(&input), "axb12cdyefz");
        input.insert(0, &code_points("<"));
        assert_eq!(text(&input), "<axb12cdyefz");
        assert_eq!(input.len(), 12);
        assert_eq!(input.get(12), None);
        assert_eq!(
            input.window(9, 5),
            code_points("efz"),
            "das Fenster endet am Ende"
        );
    }
}
