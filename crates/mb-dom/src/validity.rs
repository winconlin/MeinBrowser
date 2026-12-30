//! Die Gültigkeit von Formularsteuerelementen (HTML, Abschnitt 4.10.20
//! „Constraints“): ob ein Element geprüft wird (*candidate for constraint
//! validation*), woran es leidet (die Zustände von `ValidityState`), die
//! eigene Meldung aus `setCustomValidity()`, die Elemente, an denen die
//! Prüfung eines Formulars scheitert (*statically validate the
//! constraints*), und was die Pseudoklassen `:valid`, `:invalid`,
//! `:in-range`, `:out-of-range`, `:required` und `:optional` dazu wissen
//! müssen.
//!
//! - Nutzereingaben gibt es noch nicht. Darum leidet kein Element an *too
//!   long*, *too short* oder *bad input*: Die ersten beiden verlangen eine
//!   Änderung durch den Nutzer, das letzte eine Eingabe, die sich nicht in
//!   einen Wert umwandeln lässt. Eine Liste gewählter Dateien gibt es auch
//!   nicht; ein `input type=file` mit `required` fehlt also immer.
//! - Reguläre Ausdrücke kennt mb-dom nicht. Den Abgleich mit `pattern`
//!   übernimmt der Host ([`Document::set_pattern_matcher`]); ohne ihn gilt
//!   kein Muster.
//! - Ein Radio ohne Namen fehlt nie, so wie in den WPT-Tests und den
//!   Browsern; nach dem Wortlaut wäre es allein in seiner Gruppe.
//! - Bei *Date*, *Month* und *Week* rundet `step` auf ganze Tage, Monate
//!   und Wochen, mindestens 1, wie in Chrome und Firefox.
//! - Die *placeholder label option* darf wie im anpassbaren `select` in
//!   einem anderen Element als dem `select` stehen, nur nicht in einem
//!   `optgroup` (whatwg/html#12892, WPT `placeholder-label-option-wrapper`).
//! - Ob ein Wert ein ganzes Vielfaches des Schritts ist, rechnet mb-dom in
//!   `f64` mit einem genauen Rest (`mul_add`) und, wo nicht alles ganz ist,
//!   einer Toleranz von einem 2²⁴-tel des Schritts, wie Chrome. Über
//!   2⁵³ Schritte hinaus gibt es keine Abweichung mehr.
//!
//! - `stepUp()` und `stepDown()` ([`Document::step_value`]) folgen den
//!   Schritten aus HTML mit zwei Abweichungen: War der Wert leer, gilt die
//!   letzte Prüfung gegen den alten Wert nicht, so dass `stepDown()` ein
//!   leeres Feld auf das Minimum setzt (WPT `input-stepdown-02`, Chrome).
//!   Und das Ergebnis rundet auf so viele Nachkommastellen, wie Wert,
//!   Schritt und Basis zusammen haben, so wie die Browser dezimal rechnen
//!   (aus `1.2` minus `0.3` wird `0.9`, nicht `0.8999999999999999`).
//!
//! Die Arbeit zählt wie die anderen Wege durch den Baum in Knoten über
//! `work`; sagt es nein, gibt es kein Ergebnis.

#![forbid(unsafe_code)]

use mb_base::DomString;

use crate::input::{InputKind, float_to_string, number_to_string, parse_float, string_to_number};
use crate::node_api::{Tally, UNITS_PER_NODE};
use crate::{Document, NodeId};

/// Die Zustände eines Elements aus `ValidityState` (*validity states*),
/// als Bits.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Validity(u16);

impl Validity {
    /// *suffering from being missing* (`valueMissing`)
    pub const VALUE_MISSING: Validity = Validity(1);
    /// *suffering from a type mismatch* (`typeMismatch`)
    pub const TYPE_MISMATCH: Validity = Validity(1 << 1);
    /// *suffering from a pattern mismatch* (`patternMismatch`)
    pub const PATTERN_MISMATCH: Validity = Validity(1 << 2);
    /// *suffering from being too long* (`tooLong`)
    pub const TOO_LONG: Validity = Validity(1 << 3);
    /// *suffering from being too short* (`tooShort`)
    pub const TOO_SHORT: Validity = Validity(1 << 4);
    /// *suffering from an underflow* (`rangeUnderflow`)
    pub const RANGE_UNDERFLOW: Validity = Validity(1 << 5);
    /// *suffering from an overflow* (`rangeOverflow`)
    pub const RANGE_OVERFLOW: Validity = Validity(1 << 6);
    /// *suffering from a step mismatch* (`stepMismatch`)
    pub const STEP_MISMATCH: Validity = Validity(1 << 7);
    /// *suffering from bad input* (`badInput`)
    pub const BAD_INPUT: Validity = Validity(1 << 8);
    /// *suffering from a custom error* (`customError`)
    pub const CUSTOM_ERROR: Validity = Validity(1 << 9);

    /// Ob der Zustand `flag` zutrifft.
    pub fn contains(self, flag: Validity) -> bool {
        flag.0 != 0 && self.0 & flag.0 == flag.0
    }

    /// Ob keiner der Zustände zutrifft (`valid`): Das Element erfüllt
    /// seine Einschränkungen (*satisfies its constraints*).
    pub fn is_valid(self) -> bool {
        self.0 == 0
    }

    /// Die Zustände aus beiden.
    #[must_use]
    pub const fn union(self, other: Validity) -> Validity {
        Validity(self.0 | other.0)
    }

    fn insert(&mut self, flag: Validity) {
        self.0 |= flag.0;
    }
}

/// Was der Abgleich mit `pattern` ergab.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PatternMatch {
    /// Das Attribut ergibt kein Muster (die *compiled pattern regular
    /// expression* ist nichts); es gilt keine Einschränkung.
    NoPattern,
    /// Jeder Wert passt ganz.
    Matches,
    /// Mindestens ein Wert passt nicht, oder sein Abgleich brauchte zu
    /// lange.
    Mismatch,
}

/// Gleicht Werte mit dem Attribut `pattern` ab: ob jeder Wert aus
/// `values` ganz auf das Muster passt. Die Arbeit bezahlt er über `work`
/// in Knoten; sagt es nein, gibt er `None`.
pub type PatternMatcher = fn(
    pattern: &DomString,
    values: &[DomString],
    work: &mut dyn FnMut(usize) -> bool,
) -> Option<PatternMatch>;

/// Was `stepUp()` oder `stepDown()` mit einem `input` tun.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Step {
    /// Die Methoden gelten nicht, oder es gibt keinen erlaubten Schritt
    /// (`step="any"`): ein `InvalidStateError`.
    Invalid,
    /// Der Wert bleibt, wie er ist.
    Unchanged,
    /// Der neue Wert als Text; er geht wie über den Setter von `value`.
    Value(DomString),
}

/// Wie viele Nachkommastellen `number` in kürzester Schreibweise hat.
fn float_decimals(number: f64) -> usize {
    let text = float_to_string(number);
    let (mantissa, exponent) = match text.split_once('e') {
        Some((mantissa, exponent)) => (
            mantissa,
            exponent.trim_start_matches('+').parse::<i64>().unwrap_or(0),
        ),
        None => (text.as_str(), 0),
    };
    let fraction = mantissa
        .split_once('.')
        .map_or(0, |(_, fraction)| fraction.len());
    let fraction = i64::try_from(fraction).unwrap_or(i64::MAX);
    usize::try_from(fraction.saturating_sub(exponent).max(0)).unwrap_or(usize::MAX)
}

/// Wie oft `step` ab der Basis in `distance` steckt: genau, wenn es ein
/// ganzes Vielfaches ist, sonst auf- oder abgerundet.
fn step_count(distance: f64, step: f64, up: bool) -> f64 {
    let steps = distance / step;
    if !has_step_mismatch(distance, step) {
        steps.round()
    } else if up {
        steps.ceil()
    } else {
        steps.floor()
    }
}

/// Die Zustände von `input`, für die `required` gilt.
fn applies_required(kind: InputKind) -> bool {
    !matches!(
        kind,
        InputKind::Hidden
            | InputKind::Range
            | InputKind::Color
            | InputKind::Submit
            | InputKind::Image
            | InputKind::Reset
            | InputKind::Button
    )
}

/// Die Zustände, deren Wert leer sein kann und dann fehlt (der Wertmodus
/// *value* und `required` gelten).
fn has_text_value(kind: InputKind) -> bool {
    matches!(
        kind,
        InputKind::Text
            | InputKind::Search
            | InputKind::Tel
            | InputKind::Url
            | InputKind::Email
            | InputKind::Password
            | InputKind::Date
            | InputKind::Month
            | InputKind::Week
            | InputKind::Time
            | InputKind::DateTimeLocal
            | InputKind::Number
    )
}

/// Die Zustände, für die `pattern` gilt.
fn applies_pattern(kind: InputKind) -> bool {
    matches!(
        kind,
        InputKind::Text
            | InputKind::Search
            | InputKind::Tel
            | InputKind::Url
            | InputKind::Email
            | InputKind::Password
    )
}

/// *default step*, *step scale factor* und *default step base* der
/// Zustände, für die `min`, `max` und `step` gelten, und ob `step` auf
/// ganze Einheiten rundet.
fn step_parameters(kind: InputKind) -> Option<(f64, f64, f64, bool)> {
    Some(match kind {
        InputKind::Date => (1.0, 86_400_000.0, 0.0, true),
        InputKind::Month => (1.0, 1.0, 0.0, true),
        InputKind::Week => (1.0, 604_800_000.0, -259_200_000.0, true),
        InputKind::Time | InputKind::DateTimeLocal => (60.0, 1000.0, 0.0, false),
        InputKind::Number | InputKind::Range => (1.0, 1.0, 0.0, false),
        _ => return None,
    })
}

/// Ob `distance` (Wert minus Schrittbasis) kein ganzes Vielfaches von
/// `step` ist (*suffering from a step mismatch*).
fn has_step_mismatch(distance: f64, step: f64) -> bool {
    if !distance.is_finite() || !step.is_finite() || step <= 0.0 {
        return false;
    }
    // Ab step · 2⁵³ ist jede Zahl in `f64` ein Vielfaches.
    if distance.abs() / 9_007_199_254_740_992.0 > step {
        return false;
    }
    let quotient = (distance / step).round();
    let remainder = (-step).mul_add(quotient, distance).abs();
    let tolerance = if step.fract() == 0.0 && distance.fract() == 0.0 {
        0.0
    } else {
        step / 16_777_216.0
    };
    remainder > tolerance
}

/// Ob `unit` im lokalen Teil einer *valid email address* stehen darf.
fn is_local_unit(unit: u16) -> bool {
    u8::try_from(unit)
        .is_ok_and(|byte| byte.is_ascii_alphanumeric() || b".!#$%&'*+/=?^_`{|}~-".contains(&byte))
}

/// Ob `label` ein Teil des Domainnamens einer *valid email address* ist:
/// 1 bis 63 Buchstaben, Ziffern und Bindestriche, nicht am Rand.
fn is_domain_label(label: &[u16]) -> bool {
    let alphanumeric =
        |unit: &u16| u8::try_from(*unit).is_ok_and(|byte| byte.is_ascii_alphanumeric());
    (1..=63).contains(&label.len())
        && label.iter().all(|unit| alphanumeric(unit) || *unit == 0x2D)
        && label.first().is_some_and(alphanumeric)
        && label.last().is_some_and(alphanumeric)
}

/// *valid email address*: der reguläre Ausdruck aus HTML, Abschnitt
/// 4.10.5.1.5, von Hand.
fn is_valid_email(value: &[u16]) -> bool {
    let Some(at) = value.iter().position(|&unit| unit == 0x40) else {
        return false;
    };
    let local = value.get(..at).unwrap_or(&[]);
    let domain = value.get(at.saturating_add(1)..).unwrap_or(&[]);
    !local.is_empty()
        && local.iter().all(|&unit| is_local_unit(unit))
        && domain.split(|&unit| unit == 0x2E).all(is_domain_label)
}

/// Die Werte eines `input type=email multiple`: der Wert an Kommas
/// geteilt. Der bereinigte Wert hat um die Teile keinen Leerraum mehr.
fn email_values(value: &DomString) -> Vec<DomString> {
    let units: Vec<u16> = value.code_units().collect();
    units
        .split(|&unit| unit == 0x2C)
        .map(DomString::from_code_units)
        .collect()
}

impl Document {
    /// Setzt den Abgleich mit `pattern`; ohne ihn gilt kein Muster.
    pub fn set_pattern_matcher(&mut self, matcher: PatternMatcher) {
        self.pattern_matcher = Some(matcher);
    }

    /// Die eigene Meldung aus `setCustomValidity()` (*custom validity
    /// error message*); `None`, solange sie leer ist.
    pub fn custom_validity(&self, element: NodeId) -> Option<&DomString> {
        self.custom_validity.get(&element)
    }

    /// Setzt die eigene Meldung; eine leere löscht sie.
    pub fn set_custom_validity(&mut self, element: NodeId, message: DomString) {
        if message.is_empty() {
            self.custom_validity.remove(&element);
        } else {
            self.custom_validity.insert(element, message);
        }
    }

    /// Ob `element` geprüft wird (*candidate for constraint validation*,
    /// `willValidate`): ein *submittable* Element, das nichts von der
    /// Prüfung ausschließt.
    pub fn will_validate(
        &self,
        element: NodeId,
        work: &mut dyn FnMut(usize) -> bool,
    ) -> Option<bool> {
        let mut tally = Tally::new(work);
        let candidate = self.is_candidate(element, &mut tally)?;
        tally.flush()?;
        Some(candidate)
    }

    /// Die Zustände von `element` (`validity`), auch wenn es nicht geprüft
    /// wird.
    pub fn validity(
        &self,
        element: NodeId,
        work: &mut dyn FnMut(usize) -> bool,
    ) -> Option<Validity> {
        let mut tally = Tally::new(work);
        let validity = self.validity_counted(element, &mut tally)?;
        tally.flush()?;
        Some(validity)
    }

    /// Ob `element` geprüft wird und seine Einschränkungen nicht erfüllt;
    /// dann schlagen `checkValidity()` und `reportValidity()` fehl.
    pub fn is_invalid(&self, element: NodeId, work: &mut dyn FnMut(usize) -> bool) -> Option<bool> {
        let mut tally = Tally::new(work);
        let invalid = self.is_invalid_counted(element, &mut tally)?;
        tally.flush()?;
        Some(invalid)
    }

    /// *statically validate the constraints* eines `form` bis vor den
    /// Ereignissen: die *submittable* Elemente, die es besitzt, die geprüft
    /// werden und ihre Einschränkungen nicht erfüllen, in Baumreihenfolge.
    pub fn invalid_controls(
        &self,
        form: NodeId,
        work: &mut dyn FnMut(usize) -> bool,
    ) -> Option<Vec<NodeId>> {
        let mut tally = Tally::new(work);
        let mut invalid = Vec::new();
        for (element, owner) in self.owners_in_tree(form, &mut tally)? {
            if owner == Some(form)
                && self.is_submittable(element)
                && self.is_invalid_counted(element, &mut tally)?
            {
                invalid.push(element);
            }
        }
        tally.flush()?;
        Some(invalid)
    }

    /// Für `:valid` und `:invalid`: `Some(true)` für ein gültiges Element,
    /// `Some(false)` für ein ungültiges, `None`, wenn keine der beiden
    /// zutrifft. Ein `form` ist ungültig, wenn eines seiner Elemente es
    /// ist, ein `fieldset`, wenn einer seiner Nachkommen es ist; `button`,
    /// `input`, `select`, `textarea` und die formularzugeordneten Custom
    /// Elements nur, wenn sie geprüft werden.
    pub fn validity_match(
        &self,
        element: NodeId,
        work: &mut dyn FnMut(usize) -> bool,
    ) -> Option<Option<bool>> {
        let mut tally = Tally::new(work);
        let result = match self.html_name(element) {
            Some("form") => {
                let mut valid = true;
                for (control, owner) in self.owners_in_tree(element, &mut tally)? {
                    if owner == Some(element)
                        && self.is_submittable(control)
                        && self.is_invalid_counted(control, &mut tally)?
                    {
                        valid = false;
                        break;
                    }
                }
                Some(valid)
            }
            Some("fieldset") => {
                let mut valid = true;
                let mut current = self.first_child(element);
                while let Some(node) = current {
                    tally.visit()?;
                    if self.is_submittable(node) && self.is_invalid_counted(node, &mut tally)? {
                        valid = false;
                        break;
                    }
                    current = self.following(node, element);
                }
                Some(valid)
            }
            _ if matches!(
                self.html_name(element),
                Some("button" | "input" | "select" | "textarea")
            ) || self.is_form_associated_custom_element(element) =>
            {
                if self.is_candidate(element, &mut tally)? {
                    Some(self.validity_counted(element, &mut tally)?.is_valid())
                } else {
                    None
                }
            }
            _ => None,
        };
        tally.flush()?;
        Some(result)
    }

    /// Für `:in-range` und `:out-of-range`: `Some(true)`, wenn ein geprüftes
    /// Element mit Grenzen (*range limitations*) weder unter- noch
    /// überläuft, `Some(false)`, wenn es das tut, sonst `None`.
    pub fn range_match(
        &self,
        element: NodeId,
        work: &mut dyn FnMut(usize) -> bool,
    ) -> Option<Option<bool>> {
        let Some(kind) = self.input_kind(element) else {
            return Some(None);
        };
        if step_parameters(kind).is_none() {
            return Some(None);
        }
        let (minimum, maximum) = self.range_limits(element, kind);
        if minimum.is_none() && maximum.is_none() {
            return Some(None);
        }
        let mut tally = Tally::new(work);
        let result = if self.is_candidate(element, &mut tally)? {
            let validity = self.validity_counted(element, &mut tally)?;
            Some(
                !validity.contains(Validity::RANGE_UNDERFLOW)
                    && !validity.contains(Validity::RANGE_OVERFLOW),
            )
        } else {
            None
        };
        tally.flush()?;
        Some(result)
    }

    /// Für `:required` und `:optional`: `Some(true)` für ein `input`, für
    /// das `required` gilt und gesetzt ist, und für `select` und
    /// `textarea` mit `required`; `Some(false)` für die übrigen `input`,
    /// `select` und `textarea`; sonst `None`.
    pub fn required_match(&self, element: NodeId) -> Option<bool> {
        let required = self.has_attribute(element, "required");
        match self.html_name(element)? {
            "input" => Some(required && self.input_kind(element).is_some_and(applies_required)),
            "select" | "textarea" => Some(required),
            _ => None,
        }
    }

    // Die Schritte

    fn is_invalid_counted(&self, element: NodeId, tally: &mut Tally<'_>) -> Option<bool> {
        Some(
            self.is_candidate(element, tally)?
                && !self.validity_counted(element, tally)?.is_valid(),
        )
    }

    /// Ob `element` geprüft wird. Ausgeschlossen (*barred from constraint
    /// validation*) sind die `input` in den Zuständen *Hidden*, *Reset
    /// Button* und *Button* und alle mit `readonly`, die `button`, die
    /// nicht absenden, `textarea` und formularzugeordnete Custom Elements
    /// mit `readonly`, abgeschaltete Elemente und Elemente in einer
    /// `datalist`.
    fn is_candidate(&self, element: NodeId, tally: &mut Tally<'_>) -> Option<bool> {
        let barred = match self.html_name(element) {
            Some("input") => {
                matches!(
                    self.input_kind(element),
                    Some(InputKind::Hidden | InputKind::Reset | InputKind::Button)
                ) || self.has_attribute(element, "readonly")
            }
            Some("button") => !self.is_submit_button(element),
            Some("select") => false,
            Some("textarea") => self.has_attribute(element, "readonly"),
            _ if self.is_form_associated_custom_element(element) => {
                self.has_attribute(element, "readonly")
            }
            _ => return Some(false),
        };
        if barred {
            return Some(false);
        }
        // Die Vorfahren: hier für `datalist`, in `is_actually_disabled` für
        // ein abgeschaltetes `fieldset`.
        let mut ancestor = self.parent(element);
        while let Some(node) = ancestor {
            tally.add(2)?;
            if self.html_name(node) == Some("datalist") {
                return Some(false);
            }
            ancestor = self.parent(node);
        }
        Some(!self.is_actually_disabled(element))
    }

    fn validity_counted(&self, element: NodeId, tally: &mut Tally<'_>) -> Option<Validity> {
        let mut validity = Validity::default();
        match self.html_name(element) {
            Some("input") => self.input_validity(element, &mut validity, tally)?,
            Some("select") => {
                if self.select_value_missing(element, tally)? {
                    validity.insert(Validity::VALUE_MISSING);
                }
            }
            Some("textarea") => {
                let mutable =
                    !self.is_actually_disabled(element) && !self.has_attribute(element, "readonly");
                if self.has_attribute(element, "required") && mutable {
                    let before = self.visits();
                    let empty = self
                        .textarea_raw_value(element)
                        .is_none_or(|value| value.is_empty());
                    let walked = self.visits().saturating_sub(before);
                    tally.add(usize::try_from(walked).unwrap_or(usize::MAX))?;
                    if empty {
                        validity.insert(Validity::VALUE_MISSING);
                    }
                }
            }
            // Ein formularzugeordnetes Custom Element hat die Flaggen aus
            // `setValidity()`, auch schon im Konstruktor eines Upgrades.
            _ => {
                if let Some(flags) = self.form_validity_flags(element) {
                    validity = flags;
                }
            }
        }
        if self.custom_validity.contains_key(&element) {
            validity.insert(Validity::CUSTOM_ERROR);
        }
        Some(validity)
    }

    fn input_validity(
        &self,
        input: NodeId,
        validity: &mut Validity,
        tally: &mut Tally<'_>,
    ) -> Option<()> {
        let Some(kind) = self.input_kind(input) else {
            return Some(());
        };
        let empty = DomString::new();
        let value = self.input_value(input).unwrap_or(&empty);
        tally.add(value.len() / UNITS_PER_NODE)?;
        let required = self.has_attribute(input, "required");
        let missing = match kind {
            _ if has_text_value(kind) => {
                required
                    && value.is_empty()
                    && !self.is_actually_disabled(input)
                    && !self.has_attribute(input, "readonly")
            }
            InputKind::Checkbox => required && !self.checkedness(input),
            InputKind::Radio => self.radio_value_missing(input, tally)?,
            InputKind::File => required,
            _ => false,
        };
        if missing {
            validity.insert(Validity::VALUE_MISSING);
        }
        let multiple = self.has_attribute(input, "multiple");
        let mismatch = match kind {
            InputKind::Url => !value.is_empty() && !is_absolute_url(value),
            // Ein leerer Wert ist eine leere Liste; nur leere Einträge in
            // einer Liste sind falsch.
            InputKind::Email if multiple => {
                !value.is_empty()
                    && email_values(value)
                        .iter()
                        .any(|address| !is_valid_email(&address.code_units().collect::<Vec<_>>()))
            }
            InputKind::Email => {
                !value.is_empty() && !is_valid_email(&value.code_units().collect::<Vec<_>>())
            }
            _ => false,
        };
        if mismatch {
            validity.insert(Validity::TYPE_MISMATCH);
        }
        if applies_pattern(kind)
            && !value.is_empty()
            && let Some(matcher) = self.pattern_matcher
            && let Some(pattern) = self
                .element(input)
                .and_then(|data| data.attribute("pattern"))
        {
            let values = if kind == InputKind::Email && multiple {
                email_values(value)
            } else {
                vec![value.clone()]
            };
            let found = matcher(pattern, &values, &mut |nodes| tally.add(nodes).is_some())?;
            if found == PatternMatch::Mismatch {
                validity.insert(Validity::PATTERN_MISMATCH);
            }
        }
        if let Some((_, _, default_base, _)) = step_parameters(kind)
            && let Some(number) = string_to_number(kind, value)
        {
            let (minimum, maximum) = self.range_limits(input, kind);
            match (minimum, maximum) {
                // *reversed range*: nur *Time* hat einen periodischen
                // Bereich.
                (Some(minimum), Some(maximum)) if kind == InputKind::Time && maximum < minimum => {
                    if number > maximum && number < minimum {
                        validity.insert(Validity::RANGE_UNDERFLOW);
                        validity.insert(Validity::RANGE_OVERFLOW);
                    }
                }
                _ => {
                    if minimum.is_some_and(|minimum| number < minimum) {
                        validity.insert(Validity::RANGE_UNDERFLOW);
                    }
                    if maximum.is_some_and(|maximum| number > maximum) {
                        validity.insert(Validity::RANGE_OVERFLOW);
                    }
                }
            }
            if let Some(step) = self.allowed_step(input, kind) {
                let base = self.step_base(input, kind, default_base);
                if has_step_mismatch(number - base, step) {
                    validity.insert(Validity::STEP_MISMATCH);
                }
            }
        }
        Some(())
    }

    /// *step base*: `min`, sonst das Attribut `value`, sonst die Vorgabe
    /// des Zustands.
    fn step_base(&self, input: NodeId, kind: InputKind, default_base: f64) -> f64 {
        self.number_attribute(input, kind, "min")
            .or_else(|| self.number_attribute(input, kind, "value"))
            .unwrap_or(default_base)
    }

    /// `stepUp(count)` oder, mit `down`, `stepDown(count)` an `input`
    /// (HTML, Abschnitt 4.10.5.4): der neue Wert, wenn sich etwas ändert.
    /// Ein Wert, der nicht auf einem Schritt liegt, rückt nur auf den
    /// nächsten in der Richtung; sonst geht er `count` Schritte. Danach
    /// begrenzen ihn Minimum und Maximum auf Schritte dazwischen.
    pub fn step_value(&self, input: NodeId, count: i32, down: bool) -> Step {
        let Some(kind) = self
            .input_kind(input)
            .filter(|kind| kind.has_number_value())
        else {
            return Step::Invalid;
        };
        let (Some((_, _, default_base, _)), Some(step)) =
            (step_parameters(kind), self.allowed_step(input, kind))
        else {
            return Step::Invalid;
        };
        let (minimum, maximum) = self.range_limits(input, kind);
        let base = self.step_base(input, kind, default_base);
        if let (Some(minimum), Some(maximum)) = (minimum, maximum) {
            // Kein Bereich oder kein Schritt darin.
            let lowest = base + step_count(minimum - base, step, true) * step;
            if minimum > maximum || lowest > maximum {
                return Step::Unchanged;
            }
        }
        let current = self
            .input_value(input)
            .and_then(|value| string_to_number(kind, value));
        let before = current.unwrap_or(0.0);
        let mut decimals = float_decimals(base).max(float_decimals(step));
        let mut value = if has_step_mismatch(before - base, step) {
            let mut steps = step_count(before - base, step, !down);
            // Streng in die Richtung, auch wenn das Runden anders sagt.
            if down && base + steps * step >= before {
                steps -= 1.0;
            } else if !down && base + steps * step <= before {
                steps += 1.0;
            }
            base + steps * step
        } else {
            decimals = decimals.max(float_decimals(before));
            let delta = step * f64::from(count);
            if down { before - delta } else { before + delta }
        };
        if let Some(minimum) = minimum
            && value < minimum
        {
            value = base + step_count(minimum - base, step, true) * step;
        }
        if let Some(maximum) = maximum
            && value > maximum
        {
            value = base + step_count(maximum - base, step, false) * step;
        }
        if current.is_some() && ((down && value > before) || (!down && value < before)) {
            return Step::Unchanged;
        }
        // Dezimal gerundet; bei sehr vielen Stellen gibt es nichts zu runden.
        if decimals <= 340 {
            value = format!("{value:.decimals$}").parse().unwrap_or(value);
        }
        match number_to_string(kind, value) {
            Some(text) => Step::Value(text),
            None => Step::Unchanged,
        }
    }

    /// Das Attribut `name` von `input` als Zahl nach dem Zustand `kind`.
    fn number_attribute(&self, input: NodeId, kind: InputKind, name: &str) -> Option<f64> {
        let value = self.element(input)?.attribute(name)?;
        string_to_number(kind, value)
    }

    /// *minimum* und *maximum*: `min` und `max` als Zahlen, bei *Range*
    /// mit den Vorgaben 0 und 100 und nie ein Maximum unter dem Minimum
    /// (wie in den Browsern).
    fn range_limits(&self, input: NodeId, kind: InputKind) -> (Option<f64>, Option<f64>) {
        let minimum = self.number_attribute(input, kind, "min");
        let maximum = self.number_attribute(input, kind, "max");
        if kind == InputKind::Range {
            let minimum = minimum.unwrap_or(0.0);
            let maximum = maximum.unwrap_or(100.0).max(minimum);
            return (Some(minimum), Some(maximum));
        }
        (minimum, maximum)
    }

    /// *allowed value step*: `None` für `step="any"`.
    fn allowed_step(&self, input: NodeId, kind: InputKind) -> Option<f64> {
        let (default_step, scale, _, whole) = step_parameters(kind)?;
        let Some(step) = self.element(input)?.attribute("step") else {
            return Some(default_step * scale);
        };
        if step.eq_ignore_ascii_case("any") {
            return None;
        }
        match parse_float(step).filter(|&step| step > 0.0) {
            Some(step) if whole => Some(step.round().max(1.0) * scale),
            Some(step) => Some(step * scale),
            None => Some(default_step * scale),
        }
    }

    /// *suffering from being missing* eines Radios: Ein Radio seiner
    /// Gruppe hat `required`, und keins ist gewählt.
    fn radio_value_missing(&self, radio: NodeId, tally: &mut Tally<'_>) -> Option<bool> {
        let named = self
            .element(radio)
            .and_then(|data| data.attribute("name"))
            .is_some_and(|name| !name.is_empty());
        if !named {
            return Some(false);
        }
        let group = self.radio_group(radio, &mut |nodes| tally.add(nodes).is_some())?;
        let members = || std::iter::once(radio).chain(group.iter().copied());
        let required = members().any(|member| self.has_attribute(member, "required"));
        let checked = members().any(|member| self.checkedness(member));
        Some(required && !checked)
    }

    /// *suffering from being missing* eines `select` mit `required`:
    /// Keine Option ist gewählt, oder nur die *placeholder label option*.
    fn select_value_missing(&self, select: NodeId, tally: &mut Tally<'_>) -> Option<bool> {
        if !self.has_attribute(select, "required") {
            return Some(false);
        }
        let before = self.visits();
        let options = self.list_of_options(select);
        let mut selected = options
            .iter()
            .copied()
            .filter(|&option| self.selectedness(option));
        let missing = match (selected.next(), selected.next()) {
            (None, _) => true,
            (Some(_), Some(_)) => false,
            (Some(only), None) => {
                !self.has_attribute(select, "multiple")
                    && self.display_size(select) == 1
                    && options.first() == Some(&only)
                    && !self.in_optgroup(only, select, tally)?
                    && self.option_value(only).is_empty()
            }
        };
        let walked = self.visits().saturating_sub(before);
        tally.add(usize::try_from(walked).unwrap_or(usize::MAX))?;
        tally.add(options.len())?;
        Some(missing)
    }
}

impl Document {
    /// Ob zwischen `option` und `select` ein `optgroup` liegt. Eine
    /// *placeholder label option* darf in einem anderen Element stehen
    /// (anpassbares `select`, whatwg/html#12892), aber nicht in einer
    /// Gruppe.
    fn in_optgroup(&self, option: NodeId, select: NodeId, tally: &mut Tally<'_>) -> Option<bool> {
        let mut ancestor = self.parent(option);
        while let Some(node) = ancestor {
            if node == select {
                return Some(false);
            }
            tally.visit()?;
            if self.html_name(node) == Some("optgroup") {
                return Some(true);
            }
            ancestor = self.parent(node);
        }
        Some(true)
    }
}

/// *valid absolute URL*, wie in den Browsern geprüft: Der Wert lässt sich
/// ohne Basis als URL lesen.
fn is_absolute_url(value: &DomString) -> bool {
    mb_url::Url::parse(&value.to_string_lossy(), None).is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn units(text: &str) -> Vec<u16> {
        text.encode_utf16().collect()
    }

    #[test]
    fn email_addresses_follow_the_html_rule() {
        for valid in [
            "a@b",
            "test@example.com",
            "x.y+z@sub-domain.example",
            "!#$%&'*+/=?^_`{|}~-@a1",
        ] {
            assert!(is_valid_email(&units(valid)), "{valid}");
        }
        for invalid in [
            "abc", "@b", "a@", "a@b@c", "a@-b", "a@b-", "a@b..c", "ä@b", "a b@c", "a@b,c@d",
        ] {
            assert!(!is_valid_email(&units(invalid)), "{invalid}");
        }
        let long = format!("a@{}", "b".repeat(64));
        assert!(!is_valid_email(&units(&long)));
        let longest = format!("a@{}", "b".repeat(63));
        assert!(is_valid_email(&units(&longest)));
    }

    #[test]
    fn stepping_counts_and_rounds_decimally() {
        assert_eq!(float_decimals(1.0), 0);
        assert_eq!(float_decimals(0.1), 1);
        assert_eq!(float_decimals(-12.345), 3);
        assert_eq!(float_decimals(1.5e-7), 8);
        assert_eq!(float_decimals(1e21), 0);
        assert_eq!(float_decimals(5e-324), 324);
        // Genau ein Vielfaches trotz binärer Brüche: gerundet.
        assert_eq!(step_count(0.3, 0.1, true), 3.0);
        assert_eq!(step_count(0.3, 0.1, false), 3.0);
        assert_eq!(step_count(4.0, 3.0, true), 2.0);
        assert_eq!(step_count(4.0, 3.0, false), 1.0);
        assert_eq!(step_count(-4.0, 3.0, true), -1.0);
        assert_eq!(step_count(-4.0, 3.0, false), -2.0);
    }

    #[test]
    fn step_mismatches_tolerate_binary_fractions() {
        assert!(!has_step_mismatch(3.6, 0.003));
        assert!(has_step_mismatch(17.0, 3e-15));
        assert!(!has_step_mismatch(-12_345_678.9, 1e-12));
        assert!(has_step_mismatch(-0.8, 1.0));
        assert!(!has_step_mismatch(1.1 - 0.1, 0.1));
        assert!(has_step_mismatch(86_400_000.0, 172_800_000.0));
        assert!(!has_step_mismatch(172_800_000.0, 172_800_000.0));
        // Datum und Zeit sind ganze Millisekunden: Ein Rest von einer
        // Millisekunde zählt auch bei großen Schritten.
        assert!(has_step_mismatch(86_400_001.0, 86_400_000.0));
        assert!(!has_step_mismatch(f64::NAN, 1.0));
        assert!(!has_step_mismatch(1.0, f64::INFINITY));
    }
}
