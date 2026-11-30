//! Die Rundungsarten (Tabelle „Rounding modes“ aus ECMA-402 mit den Werten
//! der Spezifikation), GetUnsignedRoundingMode, ApplyUnsignedRoundingMode,
//! RoundNumberToIncrement und RoundNumberToIncrementAsIfPositive für ganze
//! Zahlen und Brüche ganzer Zahlen, dazu die genaue Division, die
//! TotalTimeDuration verlangt.
//!
//! Gerundet wird geschlossen mit Quotient und Rest in `u128`, ohne
//! Gleitkomma: Der Wert ist immer ein Bruch `n / d` mit `d > 0`, etwa eine
//! Zeitdauer geteilt durch die Länge einer Einheit mal Schrittweite.

/// Eine Rundungsart.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum RoundingMode {
    Ceil,
    Floor,
    Expand,
    Trunc,
    HalfCeil,
    HalfFloor,
    HalfExpand,
    HalfTrunc,
    HalfEven,
}

/// Eine Rundungsart für den Betrag (Spalte „Unsigned Rounding Mode“).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Unsigned {
    Zero,
    Infinity,
    HalfZero,
    HalfInfinity,
    HalfEven,
}

impl RoundingMode {
    /// Alle Rundungsarten in der Reihenfolge der Tabelle.
    pub const ALL: [RoundingMode; 9] = [
        RoundingMode::Ceil,
        RoundingMode::Floor,
        RoundingMode::Expand,
        RoundingMode::Trunc,
        RoundingMode::HalfCeil,
        RoundingMode::HalfFloor,
        RoundingMode::HalfExpand,
        RoundingMode::HalfTrunc,
        RoundingMode::HalfEven,
    ];

    /// Der Name aus der Spalte „String Identifier“, etwa `"halfExpand"`.
    pub fn name(self) -> &'static str {
        match self {
            RoundingMode::Ceil => "ceil",
            RoundingMode::Floor => "floor",
            RoundingMode::Expand => "expand",
            RoundingMode::Trunc => "trunc",
            RoundingMode::HalfCeil => "halfCeil",
            RoundingMode::HalfFloor => "halfFloor",
            RoundingMode::HalfExpand => "halfExpand",
            RoundingMode::HalfTrunc => "halfTrunc",
            RoundingMode::HalfEven => "halfEven",
        }
    }

    /// Die Rundungsart zu einem Namen, für GetRoundingModeOption.
    pub fn from_name(name: &str) -> Option<RoundingMode> {
        RoundingMode::ALL
            .into_iter()
            .find(|mode| mode.name() == name)
    }

    /// NegateRoundingMode.
    pub fn negate(self) -> RoundingMode {
        match self {
            RoundingMode::Ceil => RoundingMode::Floor,
            RoundingMode::Floor => RoundingMode::Ceil,
            RoundingMode::HalfCeil => RoundingMode::HalfFloor,
            RoundingMode::HalfFloor => RoundingMode::HalfCeil,
            other => other,
        }
    }

    /// GetUnsignedRoundingMode.
    fn unsigned(self, negative: bool) -> Unsigned {
        match (self, negative) {
            (RoundingMode::Ceil, false)
            | (RoundingMode::Floor, true)
            | (RoundingMode::Expand, _) => Unsigned::Infinity,
            (RoundingMode::Ceil, true)
            | (RoundingMode::Floor, false)
            | (RoundingMode::Trunc, _) => Unsigned::Zero,
            (RoundingMode::HalfCeil, false)
            | (RoundingMode::HalfFloor, true)
            | (RoundingMode::HalfExpand, _) => Unsigned::HalfInfinity,
            (RoundingMode::HalfCeil, true)
            | (RoundingMode::HalfFloor, false)
            | (RoundingMode::HalfTrunc, _) => Unsigned::HalfZero,
            (RoundingMode::HalfEven, _) => Unsigned::HalfEven,
        }
    }
}

/// Die ganze Zahl, auf die RoundNumberToIncrement den Quotienten `n / d`
/// rundet, bevor es mit der Schrittweite malnimmt. `d` muss positiv sein;
/// sonst ist das Ergebnis 0.
pub fn round_quotient(n: i128, d: i128, mode: RoundingMode) -> i128 {
    let Ok(divisor) = u128::try_from(d) else {
        return 0;
    };
    if divisor == 0 {
        return 0;
    }
    let negative = n < 0;
    let rounded = round_unsigned(n.unsigned_abs(), divisor, mode.unsigned(negative));
    let rounded = i128::try_from(rounded).unwrap_or(i128::MAX);
    if negative { -rounded } else { rounded }
}

/// ApplyUnsignedRoundingMode für `x = n / d` zwischen `r1 = ⌊x⌋` und
/// `r2 = r1 + 1`.
fn round_unsigned(n: u128, d: u128, mode: Unsigned) -> u128 {
    let quotient = n / d;
    let remainder = n % d;
    if remainder == 0 {
        return quotient;
    }
    let up = quotient.saturating_add(1);
    // Die Abstände zu r1 und r2 sind remainder / d und (d − remainder) / d.
    let other = d - remainder;
    match mode {
        Unsigned::Zero => quotient,
        Unsigned::Infinity => up,
        _ if remainder < other => quotient,
        _ if remainder > other => up,
        Unsigned::HalfZero => quotient,
        Unsigned::HalfInfinity => up,
        // Die Kardinalität (r1 / (r2 − r1)) modulo 2.
        Unsigned::HalfEven if quotient.is_multiple_of(2) => quotient,
        Unsigned::HalfEven => up,
    }
}

/// ApplyUnsignedRoundingMode für einen Betrag `x` zwischen `r1 = q · s`
/// und `r2 = (q + 1) · s` mit `x = r1 + s · n / d` und `0 ≤ n < d`: ob
/// `r2` gewählt wird. Die Rundungsart gilt für einen Wert mit dem
/// Vorzeichen `negative`; bei Gleichstand mit halfEven entscheidet, ob
/// `q` gerade ist.
pub(crate) fn rounds_up(q: u128, n: u128, d: u128, mode: RoundingMode, negative: bool) -> bool {
    if n == 0 || d == 0 {
        return false;
    }
    let total = q.saturating_mul(d).saturating_add(n);
    round_unsigned(total, d, mode.unsigned(negative)) > q
}

/// RoundNumberToIncrement für die ganze Zahl `x`. Ist das Ergebnis größer
/// als `i128`, ist es `i128::MAX` oder `i128::MIN`; die Aufrufer prüfen
/// danach ohnehin gegen viel kleinere Grenzen.
pub fn round_to_increment(x: i128, increment: i128, mode: RoundingMode) -> i128 {
    let quotient = round_quotient(x, increment, mode);
    quotient
        .checked_mul(increment)
        .unwrap_or(if quotient < 0 { i128::MIN } else { i128::MAX })
}

/// RoundNumberToIncrementAsIfPositive für die ganze Zahl `x`: gerundet
/// wird, als wäre `x` positiv, `floor` und `trunc` sind also gleich.
pub fn round_to_increment_as_if_positive(x: i128, increment: i128, mode: RoundingMode) -> i128 {
    if increment <= 0 {
        return 0;
    }
    let quotient = x.div_euclid(increment);
    let remainder = x.rem_euclid(increment);
    // Zwischen r1 = quotient und r2 = quotient + 1; bei halfEven zählt, ob
    // r1 gerade ist, auch für ein negatives r1.
    let parity = quotient.rem_euclid(2).unsigned_abs();
    let up = rounds_up(
        parity,
        remainder.unsigned_abs(),
        increment.unsigned_abs(),
        mode,
        false,
    );
    let rounded = if up {
        quotient.saturating_add(1)
    } else {
        quotient
    };
    rounded.saturating_mul(increment)
}

/// `n / d` als Number, genau gerundet (zur nächsten, bei Gleichstand zur
/// geraden Mantisse), für TotalTimeDuration. `d` muss positiv sein; sonst
/// ist das Ergebnis NaN.
///
/// Der Quotient bekommt durch schriftliches Teilen weitere Bits, bis er
/// mindestens 55 Bits hat; ein Rest geht als unterstes Bit („sticky“) ein.
/// Die Umwandlung von `u128` nach `f64` rundet dann wie die genaue
/// Division, und das Malnehmen mit einer Zweierpotenz ist exakt.
pub fn divide_to_f64(n: i128, d: i128) -> f64 {
    if d <= 0 {
        return f64::NAN;
    }
    let divisor = d.unsigned_abs();
    let mut quotient = n.unsigned_abs() / divisor;
    let mut remainder = n.unsigned_abs() % divisor;
    let mut scale = 0;
    // Der Rest ist kleiner als der Divisor und damit als 2¹²⁷; doppelt
    // passt er in `u128`.
    while remainder != 0 && quotient.leading_zeros() > 128 - 55 {
        remainder <<= 1;
        quotient <<= 1;
        if remainder >= divisor {
            remainder -= divisor;
            quotient |= 1;
        }
        scale -= 1;
    }
    let value = (quotient | u128::from(remainder != 0)) as f64 * power_of_two(scale);
    if n < 0 { -value } else { value }
}

/// 2 hoch `exponent` für Exponenten, die ein normales `f64` darstellt.
fn power_of_two(exponent: i32) -> f64 {
    let biased = u64::try_from(exponent.saturating_add(1023).clamp(1, 2046)).unwrap_or(1023);
    f64::from_bits(biased << 52)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Die Beispiele der Tabelle in ECMA-402: −1,5, 0,4, 0,5, 0,6 und 1,5
    /// auf ganze Zahlen gerundet.
    #[test]
    fn table_of_rounding_modes() {
        let values = [(-15, 10), (4, 10), (5, 10), (6, 10), (15, 10)];
        let expected = [
            (RoundingMode::Ceil, [-1, 1, 1, 1, 2]),
            (RoundingMode::Floor, [-2, 0, 0, 0, 1]),
            (RoundingMode::Expand, [-2, 1, 1, 1, 2]),
            (RoundingMode::Trunc, [-1, 0, 0, 0, 1]),
            (RoundingMode::HalfCeil, [-1, 0, 1, 1, 2]),
            (RoundingMode::HalfFloor, [-2, 0, 0, 1, 1]),
            (RoundingMode::HalfExpand, [-2, 0, 1, 1, 2]),
            (RoundingMode::HalfTrunc, [-1, 0, 0, 1, 1]),
            (RoundingMode::HalfEven, [-2, 0, 0, 1, 2]),
        ];
        for (mode, results) in expected {
            for ((n, d), result) in values.into_iter().zip(results) {
                assert_eq!(round_quotient(n, d, mode), result, "{n}/{d} {mode:?}");
            }
            assert_eq!(RoundingMode::from_name(mode.name()), Some(mode));
        }
        assert_eq!(RoundingMode::from_name("HalfEven"), None);
    }

    #[test]
    fn increments_and_as_if_positive() {
        assert_eq!(round_to_increment(-25, 10, RoundingMode::HalfEven), -20);
        assert_eq!(round_to_increment(35, 10, RoundingMode::HalfEven), 40);
        assert_eq!(round_to_increment(-1, 5, RoundingMode::Floor), -5);
        assert_eq!(
            round_to_increment_as_if_positive(-1, 5, RoundingMode::Trunc),
            -5
        );
        assert_eq!(
            round_to_increment_as_if_positive(-1, 5, RoundingMode::Ceil),
            0
        );
        assert_eq!(
            round_to_increment_as_if_positive(-15, 10, RoundingMode::HalfExpand),
            -10
        );
        assert_eq!(
            round_to_increment_as_if_positive(-15, 10, RoundingMode::HalfEven),
            -20
        );
        // Bei Gleichstand entscheidet, ob ⌊x / 10⌋ gerade ist.
        for (x, result) in [
            (35, 40),
            (25, 20),
            (-25, -20),
            (-35, -40),
            (36, 40),
            (-36, -40),
        ] {
            assert_eq!(
                round_to_increment_as_if_positive(x, 10, RoundingMode::HalfEven),
                result,
                "{x}"
            );
        }
        assert_eq!(
            round_to_increment(i128::MAX, 7, RoundingMode::Ceil),
            i128::MAX
        );
    }

    #[test]
    fn exact_division() {
        assert_eq!(divide_to_f64(1, 3), 1.0 / 3.0);
        assert_eq!(divide_to_f64(-7, 2), -3.5);
        assert_eq!(divide_to_f64(0, 5), 0.0);
        assert!(divide_to_f64(1, 0).is_nan());
        // 2⁵³ + 1 ist genau zwischen zwei Numbers und rundet zur geraden.
        let between = (1_i128 << 53) + 1;
        assert_eq!(divide_to_f64(between, 1), 9_007_199_254_740_992.0);
        // Ein Rest knapp über der Hälfte rundet auf, auch wenn der
        // Quotient allein abrunden würde.
        let above = ((1_i128 << 53) + 1) * 1_000_000_000 + 1;
        assert_eq!(divide_to_f64(above, 1_000_000_000), 9_007_199_254_740_994.0);
        // Die größte Zeitdauer in Tagen.
        let max = (1_i128 << 53) * 1_000_000_000 - 1;
        let days = divide_to_f64(max, 86_400_000_000_000);
        assert_eq!(days, 9_007_199_254_740_992.0 / 86_400.0);
        // Eine Nanosekunde in Tagen, ohne den Umweg über Gleitkomma.
        assert_eq!(
            divide_to_f64(1, 86_400_000_000_000),
            1.0 / 86_400_000_000_000.0
        );
        assert_eq!(divide_to_f64(i128::MAX, 1), i128::MAX as f64);
        assert_eq!(divide_to_f64(1, i128::MAX), 1.0 / (i128::MAX as f64));
    }
}
