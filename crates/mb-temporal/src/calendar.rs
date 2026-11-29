//! Kalender (Abschnitt „Calendars“): der Kalender iso8601 als einziger
//! eingebauter Kalender ohne ECMA-402, CanonicalizeCalendar, Monatscodes
//! (ParseMonthCode, CreateMonthCode), Calendar Fields Records mit
//! CalendarMergeFields, CalendarResolveFields, CalendarDateFromFields,
//! CalendarYearMonthFromFields, CalendarMonthDayFromFields mit
//! CalendarMonthDayToISOReferenceDate, ISODateToFields und
//! FormatCalendarAnnotation.
//!
//! AvailableCalendars enthält ohne ECMA-402 nur *"iso8601"*: Die übrigen
//! Kalender kommen mit Intl (M5). Was eine Engine aus Objekten liest
//! (PrepareCalendarFields), steht in der Engine; hier sind nur die
//! Felder, ihre Namen und was mit ihnen gerechnet wird.

use crate::RangeError;
use crate::date::{self, IsoDate};
use crate::time::Overflow;

/// Ein Kalender. Ohne ECMA-402 gibt es nur iso8601.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Calendar {
    #[default]
    Iso8601,
}

impl Calendar {
    /// Der Bezeichner in kanonischer Form.
    pub fn identifier(self) -> &'static str {
        match self {
            Calendar::Iso8601 => "iso8601",
        }
    }

    /// CanonicalizeCalendar: ein RangeError, wenn es den Kalender nicht
    /// gibt; Groß- und Kleinschreibung zählen nicht.
    pub fn canonicalize(identifier: &str) -> Result<Calendar, RangeError> {
        if identifier.eq_ignore_ascii_case("iso8601") {
            Ok(Calendar::Iso8601)
        } else {
            Err(RangeError)
        }
    }

    /// Die Nummer des Kalenders, wie ein Objekt sie speichert.
    pub fn index(self) -> u8 {
        self as u8
    }

    /// Der Kalender zu einer Nummer aus [`Calendar::index`].
    pub fn from_index(index: u8) -> Option<Calendar> {
        match index {
            0 => Some(Calendar::Iso8601),
            _ => None,
        }
    }
}

/// Wann `toString` den Kalender nennt (GetTemporalShowCalendarNameOption).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ShowCalendar {
    Auto,
    Always,
    Never,
    Critical,
}

impl ShowCalendar {
    /// Der Wert zu einem Namen der Option `calendarName`.
    pub fn from_name(name: &str) -> Option<ShowCalendar> {
        match name {
            "auto" => Some(ShowCalendar::Auto),
            "always" => Some(ShowCalendar::Always),
            "never" => Some(ShowCalendar::Never),
            "critical" => Some(ShowCalendar::Critical),
            _ => None,
        }
    }
}

/// FormatCalendarAnnotation.
pub fn format_annotation(calendar: Calendar, show: ShowCalendar) -> String {
    match show {
        ShowCalendar::Never => String::new(),
        ShowCalendar::Auto if calendar == Calendar::Iso8601 => String::new(),
        ShowCalendar::Critical => format!("[!u-ca={}]", calendar.identifier()),
        _ => format!("[u-ca={}]", calendar.identifier()),
    }
}

/// Ein Monatscode nach ParseMonthCode: die Nummer und ob es ein
/// Schaltmonat ist.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MonthCode {
    pub number: u8,
    pub leap: bool,
}

impl MonthCode {
    /// ParseMonthCode ab dem String: ein RangeError, wenn er nicht zur
    /// Grammatik |MonthCode| passt (`M00L`, `M01` bis `M99` mit oder ohne
    /// `L`).
    pub fn parse(text: &[u16]) -> Result<MonthCode, RangeError> {
        let bytes: Vec<u8> = text
            .iter()
            .map(|&unit| u8::try_from(unit).unwrap_or(0))
            .collect();
        let (digits, leap) = match bytes.as_slice() {
            [b'M', a, b] => ([*a, *b], false),
            [b'M', a, b, b'L'] => ([*a, *b], true),
            _ => return Err(RangeError),
        };
        if !digits.iter().all(u8::is_ascii_digit) {
            return Err(RangeError);
        }
        let number = (digits[0] - b'0') * 10 + (digits[1] - b'0');
        if number == 0 && !leap {
            return Err(RangeError);
        }
        Ok(MonthCode { number, leap })
    }

    /// CreateMonthCode.
    pub fn to_code(self) -> String {
        format!("M{:02}{}", self.number, if self.leap { "L" } else { "" })
    }
}

/// Die Felder eines Calendar Fields Record in der Reihenfolge der Tabelle
/// („Enumeration Key“).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum FieldKey {
    Era,
    EraYear,
    Year,
    Month,
    MonthCode,
    Day,
    Hour,
    Minute,
    Second,
    Millisecond,
    Microsecond,
    Nanosecond,
    Offset,
    TimeZone,
}

/// Wie PrepareCalendarFields einen Wert umwandelt (Spalte „Conversion“).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Conversion {
    ToString,
    ToIntegerWithTruncation,
    ToPositiveIntegerWithTruncation,
    ToMonthCode,
    ToOffsetString,
    ToTimeZoneIdentifier,
}

impl FieldKey {
    /// Der Name der Eigenschaft (Spalte „Property Key“).
    pub fn property(self) -> &'static str {
        match self {
            FieldKey::Era => "era",
            FieldKey::EraYear => "eraYear",
            FieldKey::Year => "year",
            FieldKey::Month => "month",
            FieldKey::MonthCode => "monthCode",
            FieldKey::Day => "day",
            FieldKey::Hour => "hour",
            FieldKey::Minute => "minute",
            FieldKey::Second => "second",
            FieldKey::Millisecond => "millisecond",
            FieldKey::Microsecond => "microsecond",
            FieldKey::Nanosecond => "nanosecond",
            FieldKey::Offset => "offset",
            FieldKey::TimeZone => "timeZone",
        }
    }

    /// Die Umwandlung des Felds.
    pub fn conversion(self) -> Conversion {
        match self {
            FieldKey::Era => Conversion::ToString,
            FieldKey::Month | FieldKey::Day => Conversion::ToPositiveIntegerWithTruncation,
            FieldKey::MonthCode => Conversion::ToMonthCode,
            FieldKey::Offset => Conversion::ToOffsetString,
            FieldKey::TimeZone => Conversion::ToTimeZoneIdentifier,
            _ => Conversion::ToIntegerWithTruncation,
        }
    }

    /// Ob das Feld einen Vorgabewert hat (Spalte „Default“): die Felder
    /// der Uhrzeit mit 0.
    pub fn has_default(self) -> bool {
        matches!(
            self,
            FieldKey::Hour
                | FieldKey::Minute
                | FieldKey::Second
                | FieldKey::Millisecond
                | FieldKey::Microsecond
                | FieldKey::Nanosecond
        )
    }
}

/// CalendarExtraFields: für iso8601 keine.
pub fn extra_fields(calendar: Calendar, _fields: &[FieldKey]) -> Vec<FieldKey> {
    match calendar {
        Calendar::Iso8601 => Vec::new(),
    }
}

/// Die Namen der Eigenschaften zu `keys` und den zusätzlichen Feldern des
/// Kalenders, sortiert nach Codeeinheiten, wie PrepareCalendarFields sie
/// liest.
pub fn sorted_fields(
    calendar: Calendar,
    calendar_keys: &[FieldKey],
    other: &[FieldKey],
) -> Vec<FieldKey> {
    let mut keys: Vec<FieldKey> = calendar_keys.iter().chain(other).copied().collect();
    keys.extend(extra_fields(calendar, calendar_keys));
    keys.sort_by_key(|key| key.property());
    keys.dedup();
    keys
}

/// Ein Calendar Fields Record; `None` ist ~unset~.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Fields {
    pub era: Option<String>,
    pub era_year: Option<f64>,
    pub year: Option<f64>,
    pub month: Option<f64>,
    pub month_code: Option<MonthCode>,
    pub day: Option<f64>,
    pub hour: Option<f64>,
    pub minute: Option<f64>,
    pub second: Option<f64>,
    pub millisecond: Option<f64>,
    pub microsecond: Option<f64>,
    pub nanosecond: Option<f64>,
    pub offset: Option<String>,
    pub time_zone: Option<String>,
}

/// Ein Wert eines Felds, für [`Fields::set`].
#[derive(Clone, Debug, PartialEq)]
pub enum FieldValue {
    Number(f64),
    MonthCode(MonthCode),
    String(String),
}

impl Fields {
    /// Setzt das Feld `key` auf `value`. Ein Wert der falschen Art wird
    /// nicht gesetzt.
    pub fn set(&mut self, key: FieldKey, value: FieldValue) {
        match (key, value) {
            (FieldKey::Era, FieldValue::String(text)) => self.era = Some(text),
            (FieldKey::Offset, FieldValue::String(text)) => self.offset = Some(text),
            (FieldKey::TimeZone, FieldValue::String(text)) => self.time_zone = Some(text),
            (FieldKey::MonthCode, FieldValue::MonthCode(code)) => self.month_code = Some(code),
            (key, FieldValue::Number(number)) => {
                if let Some(field) = self.number_mut(key) {
                    *field = Some(number);
                }
            }
            _ => {}
        }
    }

    fn number_mut(&mut self, key: FieldKey) -> Option<&mut Option<f64>> {
        Some(match key {
            FieldKey::EraYear => &mut self.era_year,
            FieldKey::Year => &mut self.year,
            FieldKey::Month => &mut self.month,
            FieldKey::Day => &mut self.day,
            FieldKey::Hour => &mut self.hour,
            FieldKey::Minute => &mut self.minute,
            FieldKey::Second => &mut self.second,
            FieldKey::Millisecond => &mut self.millisecond,
            FieldKey::Microsecond => &mut self.microsecond,
            FieldKey::Nanosecond => &mut self.nanosecond,
            _ => return None,
        })
    }

    /// Der Wert eines Felds mit einer Zahl.
    fn number(&self, key: FieldKey) -> Option<f64> {
        match key {
            FieldKey::EraYear => self.era_year,
            FieldKey::Year => self.year,
            FieldKey::Month => self.month,
            FieldKey::Day => self.day,
            FieldKey::Hour => self.hour,
            FieldKey::Minute => self.minute,
            FieldKey::Second => self.second,
            FieldKey::Millisecond => self.millisecond,
            FieldKey::Microsecond => self.microsecond,
            FieldKey::Nanosecond => self.nanosecond,
            _ => None,
        }
    }

    /// Ob das Feld `key` gesetzt ist (CalendarFieldKeysPresent).
    pub fn has(&self, key: FieldKey) -> bool {
        match key {
            FieldKey::Era => self.era.is_some(),
            FieldKey::Offset => self.offset.is_some(),
            FieldKey::TimeZone => self.time_zone.is_some(),
            FieldKey::MonthCode => self.month_code.is_some(),
            key => self.number(key).is_some(),
        }
    }

    /// Setzt das Feld `key` zurück auf ~unset~.
    fn unset(&mut self, key: FieldKey) {
        match key {
            FieldKey::Era => self.era = None,
            FieldKey::Offset => self.offset = None,
            FieldKey::TimeZone => self.time_zone = None,
            FieldKey::MonthCode => self.month_code = None,
            key => {
                if let Some(field) = self.number_mut(key) {
                    *field = None;
                }
            }
        }
    }

    /// Die sechs Felder der Uhrzeit, ~unset~ als 0.
    pub fn time(&self) -> [f64; 6] {
        [
            self.hour,
            self.minute,
            self.second,
            self.millisecond,
            self.microsecond,
            self.nanosecond,
        ]
        .map(|field| field.unwrap_or(0.0))
    }
}

/// Die Felder, die CalendarMergeFields der Reihe nach durchgeht.
const ALL_KEYS: [FieldKey; 14] = [
    FieldKey::Era,
    FieldKey::EraYear,
    FieldKey::Year,
    FieldKey::Month,
    FieldKey::MonthCode,
    FieldKey::Day,
    FieldKey::Hour,
    FieldKey::Minute,
    FieldKey::Second,
    FieldKey::Millisecond,
    FieldKey::Microsecond,
    FieldKey::Nanosecond,
    FieldKey::Offset,
    FieldKey::TimeZone,
];

/// CalendarFieldKeysToIgnore für iso8601: jeder Schlüssel selbst, dazu
/// `monthCode` für `month` und umgekehrt.
fn keys_to_ignore(calendar: Calendar, keys: &[FieldKey]) -> Vec<FieldKey> {
    match calendar {
        Calendar::Iso8601 => {
            let mut ignored = Vec::new();
            for &key in keys {
                ignored.push(key);
                match key {
                    FieldKey::Month => ignored.push(FieldKey::MonthCode),
                    FieldKey::MonthCode => ignored.push(FieldKey::Month),
                    _ => {}
                }
            }
            ignored
        }
    }
}

/// CalendarMergeFields: die Felder aus `additional` überschreiben die aus
/// `fields`, und was sie ungültig machen könnten, fällt weg.
pub fn merge_fields(calendar: Calendar, fields: &Fields, additional: &Fields) -> Fields {
    let additional_keys: Vec<FieldKey> = ALL_KEYS
        .into_iter()
        .filter(|&key| additional.has(key))
        .collect();
    let overridden = keys_to_ignore(calendar, &additional_keys);
    let mut merged = fields.clone();
    for key in ALL_KEYS {
        if overridden.contains(&key) {
            merged.unset(key);
        }
    }
    for &key in &additional_keys {
        copy_field(&mut merged, additional, key);
    }
    merged
}

fn copy_field(target: &mut Fields, source: &Fields, key: FieldKey) {
    match key {
        FieldKey::Era => target.era.clone_from(&source.era),
        FieldKey::Offset => target.offset.clone_from(&source.offset),
        FieldKey::TimeZone => target.time_zone.clone_from(&source.time_zone),
        FieldKey::MonthCode => target.month_code = source.month_code,
        key => {
            let value = source.number(key);
            if let Some(field) = target.number_mut(key) {
                *field = value;
            }
        }
    }
}

/// Was beim Auflösen von Feldern schiefgeht: ein fehlendes Feld ist ein
/// TypeError, ein unmögliches ein RangeError.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FieldsError {
    Missing,
    Range,
}

impl From<RangeError> for FieldsError {
    fn from(_: RangeError) -> FieldsError {
        FieldsError::Range
    }
}

/// Wofür Felder aufgelöst werden.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FieldsType {
    Date,
    YearMonth,
    MonthDay,
}

/// CalendarResolveFields: prüft, ob die Felder für `kind` reichen, und
/// setzt [[Month]] aus [[MonthCode]].
pub fn resolve_fields(
    calendar: Calendar,
    fields: &mut Fields,
    kind: FieldsType,
) -> Result<(), FieldsError> {
    match calendar {
        Calendar::Iso8601 => {
            let needs_year = matches!(kind, FieldsType::Date | FieldsType::YearMonth);
            let needs_day = matches!(kind, FieldsType::Date | FieldsType::MonthDay);
            if needs_year && fields.year.is_none() {
                return Err(FieldsError::Missing);
            }
            if needs_day && fields.day.is_none() {
                return Err(FieldsError::Missing);
            }
            if fields.month.is_none() && fields.month_code.is_none() {
                return Err(FieldsError::Missing);
            }
            if let Some(code) = fields.month_code {
                if code.leap || code.number > 12 {
                    return Err(FieldsError::Range);
                }
                let month = f64::from(code.number);
                if fields.month.is_some_and(|given| given != month) {
                    return Err(FieldsError::Range);
                }
                fields.month = Some(month);
            }
            Ok(())
        }
    }
}

/// CalendarDateFromFields.
pub fn date_from_fields(
    calendar: Calendar,
    fields: &mut Fields,
    overflow: Overflow,
) -> Result<IsoDate, FieldsError> {
    resolve_fields(calendar, fields, FieldsType::Date)?;
    let result = date_to_iso(calendar, fields, overflow)?;
    if !date::within_limits(result) {
        return Err(FieldsError::Range);
    }
    Ok(result)
}

/// CalendarDateToISO.
fn date_to_iso(
    calendar: Calendar,
    fields: &Fields,
    overflow: Overflow,
) -> Result<IsoDate, RangeError> {
    match calendar {
        Calendar::Iso8601 => date::regulate(
            fields.year.unwrap_or(0.0),
            fields.month.unwrap_or(1.0),
            fields.day.unwrap_or(1.0),
            overflow,
        ),
    }
}

/// Das Bezugsjahr eines Monats mit Tag im Kalender iso8601: 1972, das
/// erste Schaltjahr nach der Epoche.
pub const MONTH_DAY_REFERENCE_YEAR: i64 = 1972;

/// CalendarYearMonthFromFields: der erste Tag des Monats; ein RangeError
/// außerhalb von ISOYearMonthWithinLimits.
pub fn year_month_from_fields(
    calendar: Calendar,
    fields: &mut Fields,
    overflow: Overflow,
) -> Result<IsoDate, FieldsError> {
    fields.day = Some(1.0);
    resolve_fields(calendar, fields, FieldsType::YearMonth)?;
    let result = date_to_iso(calendar, fields, overflow)?;
    if !date::year_month_within_limits(result) {
        return Err(FieldsError::Range);
    }
    Ok(result)
}

/// CalendarMonthDayFromFields mit CalendarMonthDayToISOReferenceDate:
/// Monat und Tag im Bezugsjahr. Ein Jahr in den Feldern zählt nur für
/// `overflow`, also dafür, ob es den Tag in diesem Jahr gibt.
pub fn month_day_from_fields(
    calendar: Calendar,
    fields: &mut Fields,
    overflow: Overflow,
) -> Result<IsoDate, FieldsError> {
    resolve_fields(calendar, fields, FieldsType::MonthDay)?;
    match calendar {
        Calendar::Iso8601 => {
            // Vom Jahr zählt nur, ob es ein Schaltjahr ist, denn es fällt
            // danach weg. Der Rest modulo 400 hat dieselben Schaltjahre;
            // date::regulate würde ein Jahr über ±2⁴⁰ dagegen begrenzen und
            // damit etwa aus 2⁴⁰ + 1 ein Schaltjahr machen.
            let year = fields.year.map_or(MONTH_DAY_REFERENCE_YEAR as f64, |year| {
                year.rem_euclid(400.0)
            });
            let result = date::regulate(
                year,
                fields.month.unwrap_or(1.0),
                fields.day.unwrap_or(1.0),
                overflow,
            )?;
            Ok(IsoDate {
                year: MONTH_DAY_REFERENCE_YEAR,
                month: result.month,
                day: result.day,
            })
        }
    }
}

/// ISODateToFields: [[MonthCode]] immer, [[Day]] für ~date~ und
/// ~month-day~, [[Year]] für ~date~ und ~year-month~.
pub fn iso_date_to_fields(calendar: Calendar, date: IsoDate, kind: FieldsType) -> Fields {
    match calendar {
        Calendar::Iso8601 => {
            let mut fields = Fields {
                month_code: Some(MonthCode {
                    number: date.month,
                    leap: false,
                }),
                ..Fields::default()
            };
            if matches!(kind, FieldsType::Date | FieldsType::MonthDay) {
                fields.day = Some(f64::from(date.day));
            }
            if matches!(kind, FieldsType::Date | FieldsType::YearMonth) {
                fields.year = Some(date.year as f64);
            }
            fields
        }
    }
}

/// ISODateToFields mit ~date~.
pub fn date_to_fields(calendar: Calendar, date: IsoDate) -> Fields {
    iso_date_to_fields(calendar, date, FieldsType::Date)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn units(text: &str) -> Vec<u16> {
        text.encode_utf16().collect()
    }

    #[test]
    fn identifiers_and_annotations() {
        assert_eq!(Calendar::canonicalize("ISO8601"), Ok(Calendar::Iso8601));
        assert_eq!(Calendar::canonicalize("gregory"), Err(RangeError));
        assert_eq!(format_annotation(Calendar::Iso8601, ShowCalendar::Auto), "");
        assert_eq!(
            format_annotation(Calendar::Iso8601, ShowCalendar::Always),
            "[u-ca=iso8601]"
        );
        assert_eq!(
            format_annotation(Calendar::Iso8601, ShowCalendar::Critical),
            "[!u-ca=iso8601]"
        );
    }

    #[test]
    fn month_codes() {
        let code = |text| MonthCode::parse(&units(text));
        assert_eq!(
            code("M01"),
            Ok(MonthCode {
                number: 1,
                leap: false
            })
        );
        assert_eq!(
            code("M00L"),
            Ok(MonthCode {
                number: 0,
                leap: true
            })
        );
        assert_eq!(code("M13L").map(MonthCode::to_code), Ok("M13L".to_string()));
        for bad in ["M00", "M1", "m01", "M001", "M01l", "", "M0A"] {
            assert_eq!(code(bad), Err(RangeError), "{bad}");
        }
    }

    #[test]
    fn merging_and_resolving() {
        let date = IsoDate {
            year: 2020,
            month: 1,
            day: 31,
        };
        let fields = date_to_fields(Calendar::Iso8601, date);
        let additional = Fields {
            month: Some(2.0),
            ..Fields::default()
        };
        let mut merged = merge_fields(Calendar::Iso8601, &fields, &additional);
        assert_eq!(merged.month_code, None);
        assert_eq!(
            date_from_fields(Calendar::Iso8601, &mut merged, Overflow::Constrain),
            Ok(IsoDate {
                year: 2020,
                month: 2,
                day: 29
            })
        );
        let mut conflicting = Fields {
            year: Some(2020.0),
            month: Some(2.0),
            month_code: Some(MonthCode {
                number: 3,
                leap: false,
            }),
            day: Some(1.0),
            ..Fields::default()
        };
        assert_eq!(
            date_from_fields(Calendar::Iso8601, &mut conflicting, Overflow::Constrain),
            Err(FieldsError::Range)
        );
        let mut missing = Fields {
            year: Some(2020.0),
            day: Some(1.0),
            ..Fields::default()
        };
        assert_eq!(
            date_from_fields(Calendar::Iso8601, &mut missing, Overflow::Constrain),
            Err(FieldsError::Missing)
        );
        assert_eq!(
            sorted_fields(
                Calendar::Iso8601,
                &[
                    FieldKey::Year,
                    FieldKey::Month,
                    FieldKey::MonthCode,
                    FieldKey::Day
                ],
                &[FieldKey::Hour, FieldKey::Offset, FieldKey::TimeZone]
            ),
            [
                FieldKey::Day,
                FieldKey::Hour,
                FieldKey::Month,
                FieldKey::MonthCode,
                FieldKey::Offset,
                FieldKey::TimeZone,
                FieldKey::Year
            ]
        );
    }

    #[test]
    fn year_months_and_month_days() {
        let iso = Calendar::Iso8601;
        let date = |year, month, day| IsoDate { year, month, day };
        let code = |number| {
            Some(MonthCode {
                number,
                leap: false,
            })
        };
        // Der Tag fällt weg, der erste des Monats bleibt.
        let mut fields = iso_date_to_fields(iso, date(2020, 5, 17), FieldsType::YearMonth);
        assert_eq!((fields.day, fields.month_code), (None, code(5)));
        assert_eq!(
            year_month_from_fields(iso, &mut fields, Overflow::Reject),
            Ok(date(2020, 5, 1))
        );
        // An den Grenzen zählt der Monat, nicht der Tag.
        for (year, month, ok) in [
            (-271_821, 4, true),
            (-271_821, 3, false),
            (275_760, 9, true),
            (275_760, 10, false),
        ] {
            let mut fields = Fields {
                year: Some(f64::from(year)),
                month: Some(f64::from(month)),
                ..Fields::default()
            };
            let result = year_month_from_fields(iso, &mut fields, Overflow::Constrain);
            assert_eq!(result.is_ok(), ok, "{year}-{month}");
        }
        let mut no_year = Fields {
            month: Some(5.0),
            ..Fields::default()
        };
        assert_eq!(
            year_month_from_fields(iso, &mut no_year, Overflow::Constrain),
            Err(FieldsError::Missing)
        );
        // Monat mit Tag: das Jahr zählt nur für overflow.
        let month_day = |year: Option<f64>, month: f64, day: f64, overflow| {
            let mut fields = Fields {
                year,
                month: Some(month),
                day: Some(day),
                ..Fields::default()
            };
            month_day_from_fields(iso, &mut fields, overflow)
        };
        assert_eq!(
            month_day(None, 2.0, 29.0, Overflow::Reject),
            Ok(date(1972, 2, 29))
        );
        assert_eq!(
            month_day(Some(2021.0), 2.0, 29.0, Overflow::Constrain),
            Ok(date(1972, 2, 28))
        );
        assert_eq!(
            month_day(Some(2021.0), 2.0, 29.0, Overflow::Reject),
            Err(FieldsError::Range)
        );
        assert_eq!(
            month_day(Some(1e300), 12.0, 40.0, Overflow::Constrain),
            Ok(date(1972, 12, 31))
        );
        // Auch über ±2⁴⁰ gelten die Schaltjahre des genannten Jahrs: 2⁴⁰ ist
        // eines, 2⁴⁰ + 1 nicht, 2⁴⁰ + 24 endet auf 00 und ist nicht durch 400
        // teilbar, 2⁴⁰ + 224 schon.
        let limit = 2f64.powi(40);
        for (year, leap) in [
            (limit, true),
            (limit + 1.0, false),
            (limit + 24.0, false),
            (limit + 224.0, true),
            (-limit - 3.0, false),
            (-limit - 176.0, true),
        ] {
            let constrained = if leap { 29 } else { 28 };
            assert_eq!(
                month_day(Some(year), 2.0, 29.0, Overflow::Constrain),
                Ok(date(1972, 2, constrained)),
                "{year}"
            );
            assert_eq!(
                month_day(Some(year), 2.0, 29.0, Overflow::Reject).is_ok(),
                leap,
                "{year}"
            );
        }
        let fields = iso_date_to_fields(iso, date(2021, 7, 3), FieldsType::MonthDay);
        assert_eq!((fields.year, fields.day), (None, Some(3.0)));
    }
}
