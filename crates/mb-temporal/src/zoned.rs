//! Datum mit Uhrzeit in einer Zeitzone für Temporal.ZonedDateTime (Anker
//! sec-temporal-zoneddatetime-abstract-ops und
//! sec-temporal-timezone-abstract-ops): GetISODateTimeFor,
//! GetPossibleEpochNanoseconds, GetEpochNanosecondsFor, GetStartOfDay,
//! InterpretISODateTimeOffset, AddZonedDateTime, die Rechnung von
//! `round`, `hoursInDay` und TemporalZonedDateTimeToString.
//!
//! Ohne die Daten der IANA gibt es nur UTC und feste Abstände
//! ([`TimeZone`]). Zu jedem Datum mit Uhrzeit gibt es dann genau einen
//! Zeitpunkt, also nie eine Lücke oder eine Überschneidung; die Wahl nach
//! `disambiguation` (DisambiguatePossibleEpochNanoseconds) hat nie mehr als
//! einen Kandidaten, und jeder Tag hat 24 Stunden. Epochzeiten sind `i128`
//! in Nanosekunden wie in [`crate::instant`].

use crate::RangeError;
use crate::calendar::{self, Calendar, ShowCalendar};
use crate::date::{self, DateTime, IsoDate};
use crate::date_time;
use crate::duration::{self, Duration, Precision};
use crate::instant;
use crate::relative;
use crate::rounding::{RoundingMode, round_to_increment};
use crate::time::{self, Overflow, Time};
use crate::time_zone::{TimeZone, format_offset_rounded};
use crate::unit::Unit;

/// Die Tage, die CheckISODaysRange von der Epoche aus zulässt.
const DAYS_RANGE: i64 = 100_000_000;

/// Nanosekunden einer Minute.
const NS_PER_MINUTE: i128 = 60_000_000_000;

/// Ein Temporal.ZonedDateTime: [[EpochNanoseconds]], [[TimeZone]] und
/// [[Calendar]].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ZonedDateTime {
    pub epoch_nanoseconds: i128,
    pub time_zone: TimeZone,
    pub calendar: Calendar,
}

/// Die Werte der Option `disambiguation`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Disambiguation {
    Compatible,
    Earlier,
    Later,
    Reject,
}

impl Disambiguation {
    /// Der Wert zu einem String der Option.
    pub fn from_name(name: &str) -> Option<Disambiguation> {
        match name {
            "compatible" => Some(Disambiguation::Compatible),
            "earlier" => Some(Disambiguation::Earlier),
            "later" => Some(Disambiguation::Later),
            "reject" => Some(Disambiguation::Reject),
            _ => None,
        }
    }
}

/// Die Werte der Option `offset` beim Lesen (GetTemporalOffsetOption).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OffsetOption {
    Prefer,
    Use,
    Ignore,
    Reject,
}

impl OffsetOption {
    /// Der Wert zu einem String der Option.
    pub fn from_name(name: &str) -> Option<OffsetOption> {
        match name {
            "prefer" => Some(OffsetOption::Prefer),
            "use" => Some(OffsetOption::Use),
            "ignore" => Some(OffsetOption::Ignore),
            "reject" => Some(OffsetOption::Reject),
            _ => None,
        }
    }
}

/// Woher der Abstand für InterpretISODateTimeOffset kommt.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OffsetBehaviour {
    /// Ein Abstand, der nach der Option `offset` gilt.
    Option,
    /// `Z`: der Abstand gilt genau.
    Exact,
    /// Kein Abstand: die Uhrzeit in der Zeitzone.
    Wall,
}

/// Die Werte der Option `timeZoneName` von `toString`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ShowTimeZone {
    Auto,
    Never,
    Critical,
}

impl ShowTimeZone {
    /// Der Wert zu einem String der Option.
    pub fn from_name(name: &str) -> Option<ShowTimeZone> {
        match name {
            "auto" => Some(ShowTimeZone::Auto),
            "never" => Some(ShowTimeZone::Never),
            "critical" => Some(ShowTimeZone::Critical),
            _ => None,
        }
    }
}

/// Die Werte der Option `offset` von `toString`
/// (GetTemporalShowOffsetOption).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ShowOffset {
    Auto,
    Never,
}

impl ShowOffset {
    /// Der Wert zu einem String der Option.
    pub fn from_name(name: &str) -> Option<ShowOffset> {
        match name {
            "auto" => Some(ShowOffset::Auto),
            "never" => Some(ShowOffset::Never),
            _ => None,
        }
    }
}

/// GetISODateTimeFor: das Datum mit Uhrzeit des Zeitpunkts in der
/// Zeitzone.
pub fn date_time_for(time_zone: TimeZone, epoch_nanoseconds: i128) -> DateTime {
    instant::date_time_for(epoch_nanoseconds, time_zone.offset_nanoseconds())
}

/// CheckISODaysRange: ein RangeError, wenn das Datum mehr als 10⁸ Tage von
/// der Epoche entfernt ist.
fn check_days_range(date: IsoDate) -> Result<(), RangeError> {
    if date::epoch_days(date).abs() > DAYS_RANGE {
        return Err(RangeError);
    }
    Ok(())
}

/// Der Zeitpunkt zu einem Datum mit Uhrzeit, das `offset` Nanosekunden
/// vor UTC liegt: GetUTCEpochNanoseconds nach dem Verschieben, mit
/// IsValidEpochNanoseconds. Mit `check` vorher CheckISODaysRange für das
/// verschobene Datum, wie bei einem festen Abstand.
fn shifted_epoch_nanoseconds(
    date_time: DateTime,
    offset: i128,
    check: bool,
) -> Result<i128, RangeError> {
    let (days, time) = time::balance(date_time.time.nanoseconds() - offset);
    let shifted = DateTime {
        date: date::add_days(date_time.date, days as i64),
        time,
    };
    if check {
        check_days_range(shifted.date)?;
    }
    let epoch_nanoseconds = date::utc_epoch_nanoseconds(shifted);
    if !instant::is_valid_epoch_nanoseconds(epoch_nanoseconds) {
        return Err(RangeError);
    }
    Ok(epoch_nanoseconds)
}

/// GetPossibleEpochNanoseconds: ohne die Daten der IANA genau ein
/// Zeitpunkt, ein RangeError außerhalb der Grenzen. Für UTC rechnet
/// GetNamedTimeZoneEpochNanoseconds ohne CheckISODaysRange; das Ergebnis
/// ist dasselbe, weil IsValidEpochNanoseconds strenger ist.
pub fn possible_epoch_nanoseconds(
    time_zone: TimeZone,
    date_time: DateTime,
) -> Result<i128, RangeError> {
    shifted_epoch_nanoseconds(
        date_time,
        i128::from(time_zone.offset_nanoseconds()),
        time_zone.is_offset(),
    )
}

/// GetEpochNanosecondsFor. Mit genau einem möglichen Zeitpunkt wählt
/// DisambiguatePossibleEpochNanoseconds immer ihn, gleich welche
/// `disambiguation`.
pub fn epoch_nanoseconds_for(
    time_zone: TimeZone,
    date_time: DateTime,
    _disambiguation: Disambiguation,
) -> Result<i128, RangeError> {
    possible_epoch_nanoseconds(time_zone, date_time)
}

/// GetStartOfDay: der Zeitpunkt von Mitternacht, denn ohne Übergänge
/// beginnt jeder Tag um 00:00.
pub fn start_of_day(time_zone: TimeZone, date: IsoDate) -> Result<i128, RangeError> {
    possible_epoch_nanoseconds(
        time_zone,
        DateTime {
            date,
            time: Time::MIDNIGHT,
        },
    )
}

/// InterpretISODateTimeOffset; `time` ist `None` für ~start-of-day~.
/// `match_minutes` ist ~match-minutes~: Ein Abstand aus einem Text mit
/// höchstens Minuten passt auch zu einem Abstand der Zeitzone, der auf
/// Minuten gerundet gleich ist.
#[allow(clippy::too_many_arguments)]
pub fn interpret_offset(
    date: IsoDate,
    time: Option<Time>,
    behaviour: OffsetBehaviour,
    offset: i64,
    time_zone: TimeZone,
    disambiguation: Disambiguation,
    option: OffsetOption,
    match_minutes: bool,
) -> Result<i128, RangeError> {
    let Some(time) = time else {
        return start_of_day(time_zone, date);
    };
    let date_time = DateTime { date, time };
    match (behaviour, option) {
        (OffsetBehaviour::Wall, _) | (OffsetBehaviour::Option, OffsetOption::Ignore) => {
            return epoch_nanoseconds_for(time_zone, date_time, disambiguation);
        }
        (OffsetBehaviour::Exact, _) | (OffsetBehaviour::Option, OffsetOption::Use) => {
            return shifted_epoch_nanoseconds(date_time, i128::from(offset), true);
        }
        _ => {}
    }
    check_days_range(date)?;
    let utc = date::utc_epoch_nanoseconds(date_time);
    let candidate = possible_epoch_nanoseconds(time_zone, date_time)?;
    let candidate_offset = utc - candidate;
    if candidate_offset == i128::from(offset) {
        return Ok(candidate);
    }
    if match_minutes
        && round_to_increment(candidate_offset, NS_PER_MINUTE, RoundingMode::HalfExpand)
            == i128::from(offset)
    {
        return Ok(candidate);
    }
    if option == OffsetOption::Reject {
        return Err(RangeError);
    }
    Ok(candidate)
}

/// AddZonedDateTime: der Datumsteil nach dem Kalender in der Ortszeit, der
/// Zeitteil als genaue Zeit.
pub fn add(
    zoned: ZonedDateTime,
    duration: &Duration,
    overflow: Overflow,
) -> Result<i128, RangeError> {
    let internal = relative::to_internal(duration);
    if internal.date.sign() == 0 {
        return instant::add_time(zoned.epoch_nanoseconds, internal.time);
    }
    let date_time = date_time_for(zoned.time_zone, zoned.epoch_nanoseconds);
    let added = relative::add_date(zoned.calendar, date_time.date, &internal.date, overflow)?;
    let intermediate = DateTime {
        date: added,
        time: date_time.time,
    };
    if !date::date_time_within_limits(intermediate) {
        return Err(RangeError);
    }
    let intermediate =
        epoch_nanoseconds_for(zoned.time_zone, intermediate, Disambiguation::Compatible)?;
    instant::add_time(intermediate, internal.time)
}

/// Die Rechnung von Temporal.ZonedDateTime.prototype.round nach dem Lesen
/// der Optionen: mit ~day~ auf den Anfang des nächstgelegenen Tags, sonst
/// das Datum mit Uhrzeit gerundet und wieder in der Zeitzone gelesen.
pub fn round(
    zoned: ZonedDateTime,
    increment: i128,
    unit: Unit,
    mode: RoundingMode,
) -> Result<i128, RangeError> {
    let time_zone = zoned.time_zone;
    let date_time = date_time_for(time_zone, zoned.epoch_nanoseconds);
    if unit == Unit::Day {
        let start = start_of_day(time_zone, date_time.date)?;
        let end = start_of_day(time_zone, date::add_days(date_time.date, 1))?;
        let progress = zoned.epoch_nanoseconds - start;
        return Ok(start + round_to_increment(progress, end - start, mode));
    }
    let rounded = date_time::round(date_time, increment, unit, mode);
    interpret_offset(
        rounded.date,
        Some(rounded.time),
        OffsetBehaviour::Option,
        time_zone.offset_nanoseconds(),
        time_zone,
        Disambiguation::Compatible,
        OffsetOption::Prefer,
        false,
    )
}

/// get Temporal.ZonedDateTime.prototype.hoursInDay: die Stunden vom
/// Anfang des Tags bis zum Anfang des nächsten.
pub fn hours_in_day(zoned: ZonedDateTime) -> Result<f64, RangeError> {
    let today = date_time_for(zoned.time_zone, zoned.epoch_nanoseconds).date;
    let tomorrow = date::add_days(today, 1);
    let today = start_of_day(zoned.time_zone, today)?;
    let tomorrow = start_of_day(zoned.time_zone, tomorrow)?;
    Ok(duration::total_time(tomorrow - today, Unit::Hour))
}

/// Was TemporalZonedDateTimeToString außer dem Objekt bekommt.
#[derive(Clone, Copy, Debug)]
pub struct ToStringOptions {
    pub precision: Precision,
    pub show_calendar: ShowCalendar,
    pub show_time_zone: ShowTimeZone,
    pub show_offset: ShowOffset,
    pub increment: i128,
    pub unit: Unit,
    pub mode: RoundingMode,
}

impl ToStringOptions {
    /// Die Vorgaben von `toJSON` und `toLocaleString`.
    pub const AUTO: ToStringOptions = ToStringOptions {
        precision: Precision::Auto,
        show_calendar: ShowCalendar::Auto,
        show_time_zone: ShowTimeZone::Auto,
        show_offset: ShowOffset::Auto,
        increment: 1,
        unit: Unit::Nanosecond,
        mode: RoundingMode::Trunc,
    };
}

/// TemporalZonedDateTimeToString.
pub fn to_iso_string(zoned: ZonedDateTime, options: ToStringOptions) -> String {
    let epoch_nanoseconds = instant::round(
        zoned.epoch_nanoseconds,
        options.increment,
        options.unit,
        options.mode,
    );
    let time_zone = zoned.time_zone;
    let date_time = date_time_for(time_zone, epoch_nanoseconds);
    let mut text = date_time::to_iso_string(
        date_time,
        Calendar::Iso8601,
        options.precision,
        ShowCalendar::Never,
    );
    if options.show_offset != ShowOffset::Never {
        text.push_str(&format_offset_rounded(time_zone.offset_nanoseconds()));
    }
    match options.show_time_zone {
        ShowTimeZone::Never => {}
        show => {
            let flag = if show == ShowTimeZone::Critical {
                "!"
            } else {
                ""
            };
            text.push_str(&format!("[{flag}{}]", time_zone.identifier()));
        }
    }
    text.push_str(&calendar::format_annotation(
        zoned.calendar,
        options.show_calendar,
    ));
    text
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::date::NS_MAX_INSTANT;
    use crate::unit::NS_PER_DAY;

    const HOUR: i128 = 3_600_000_000_000;

    fn date(year: i64, month: u8, day: u8) -> IsoDate {
        IsoDate { year, month, day }
    }

    fn at(year: i64, month: u8, day: u8, hour: u8) -> DateTime {
        DateTime {
            date: date(year, month, day),
            time: Time {
                hour,
                ..Time::MIDNIGHT
            },
        }
    }

    fn zoned(epoch_nanoseconds: i128, time_zone: TimeZone) -> ZonedDateTime {
        ZonedDateTime {
            epoch_nanoseconds,
            time_zone,
            calendar: Calendar::Iso8601,
        }
    }

    #[test]
    fn epoch_nanoseconds_in_a_zone() {
        let plus_one = TimeZone::Offset(60);
        assert_eq!(
            possible_epoch_nanoseconds(TimeZone::Utc, at(1970, 1, 1, 1)),
            Ok(HOUR)
        );
        assert_eq!(
            possible_epoch_nanoseconds(plus_one, at(1970, 1, 1, 1)),
            Ok(0)
        );
        assert_eq!(date_time_for(plus_one, 0), at(1970, 1, 1, 1));
        assert_eq!(
            date_time_for(TimeZone::Offset(-60), 0),
            at(1969, 12, 31, 23)
        );
        assert_eq!(start_of_day(plus_one, date(1970, 1, 2)), Ok(23 * HOUR));
        // Die Grenzen von Temporal.Instant gelten in jeder Zeitzone.
        assert_eq!(
            possible_epoch_nanoseconds(TimeZone::Utc, at(275_760, 9, 13, 0)),
            Ok(NS_MAX_INSTANT)
        );
        assert_eq!(
            possible_epoch_nanoseconds(TimeZone::Utc, at(275_760, 9, 13, 1)),
            Err(RangeError)
        );
        assert_eq!(
            possible_epoch_nanoseconds(plus_one, at(275_760, 9, 13, 1)),
            Ok(NS_MAX_INSTANT)
        );
        assert_eq!(
            possible_epoch_nanoseconds(TimeZone::Offset(-60), at(-271_821, 4, 19, 23)),
            Ok(-NS_MAX_INSTANT)
        );
        assert_eq!(
            start_of_day(TimeZone::Offset(1), date(-271_821, 4, 20)),
            Err(RangeError)
        );
        for disambiguation in [
            Disambiguation::Compatible,
            Disambiguation::Earlier,
            Disambiguation::Later,
            Disambiguation::Reject,
        ] {
            assert_eq!(
                epoch_nanoseconds_for(plus_one, at(2000, 1, 1, 0), disambiguation),
                possible_epoch_nanoseconds(plus_one, at(2000, 1, 1, 0))
            );
        }
    }

    #[test]
    fn offsets_by_behaviour_and_option() {
        let plus_one = TimeZone::Offset(60);
        let day = date(1970, 1, 1);
        let one = Some(at(1970, 1, 1, 1).time);
        let interpret = |behaviour, offset, option, minutes| {
            interpret_offset(
                day,
                one,
                behaviour,
                offset,
                plus_one,
                Disambiguation::Compatible,
                option,
                minutes,
            )
        };
        let hour = HOUR as i64;
        assert_eq!(
            interpret(OffsetBehaviour::Wall, 0, OffsetOption::Reject, false),
            Ok(0)
        );
        assert_eq!(
            interpret(OffsetBehaviour::Exact, 0, OffsetOption::Reject, false),
            Ok(HOUR)
        );
        assert_eq!(
            interpret(OffsetBehaviour::Option, 2 * hour, OffsetOption::Use, false),
            Ok(-HOUR)
        );
        assert_eq!(
            interpret(
                OffsetBehaviour::Option,
                2 * hour,
                OffsetOption::Ignore,
                false
            ),
            Ok(0)
        );
        assert_eq!(
            interpret(
                OffsetBehaviour::Option,
                2 * hour,
                OffsetOption::Prefer,
                false
            ),
            Ok(0)
        );
        assert_eq!(
            interpret(
                OffsetBehaviour::Option,
                2 * hour,
                OffsetOption::Reject,
                false
            ),
            Err(RangeError)
        );
        assert_eq!(
            interpret(OffsetBehaviour::Option, hour, OffsetOption::Reject, false),
            Ok(0)
        );
        // Ein Abstand mit Sekunden passt nur mit ~match-minutes~ und nur,
        // wenn der Abstand der Zeitzone gerundet gleich ist; der ist hier
        // immer ganz, also passt nur der Abstand selbst.
        assert_eq!(
            interpret(
                OffsetBehaviour::Option,
                hour + 30_000_000_000,
                OffsetOption::Reject,
                true
            ),
            Err(RangeError)
        );
        assert_eq!(
            interpret_offset(
                day,
                None,
                OffsetBehaviour::Wall,
                0,
                plus_one,
                Disambiguation::Reject,
                OffsetOption::Reject,
                false
            ),
            Ok(-HOUR)
        );
        // CheckISODaysRange vor der Prüfung der Grenzen.
        assert_eq!(
            interpret_offset(
                date(-271_821, 4, 19),
                one,
                OffsetBehaviour::Option,
                0,
                TimeZone::Utc,
                Disambiguation::Compatible,
                OffsetOption::Prefer,
                false
            ),
            Err(RangeError)
        );
    }

    #[test]
    fn additions() {
        let plus_one = TimeZone::Offset(60);
        let start = zoned(0, plus_one);
        let duration = |fields: [f64; 10]| Duration::from_fields(fields);
        let month = duration([0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0]);
        let thirty_days = 30 * NS_PER_DAY;
        let january_31 = zoned(thirty_days, plus_one);
        assert_eq!(add(start, &month, Overflow::Constrain), Ok(31 * NS_PER_DAY));
        assert_eq!(
            add(january_31, &month, Overflow::Constrain),
            Ok(thirty_days + 28 * NS_PER_DAY)
        );
        assert_eq!(add(january_31, &month, Overflow::Reject), Err(RangeError));
        let hours = duration([0.0, 0.0, 0.0, 0.0, 25.0, 0.0, 0.0, 0.0, 0.0, 0.0]);
        assert_eq!(add(start, &hours, Overflow::Reject), Ok(25 * HOUR));
        let max = zoned(NS_MAX_INSTANT, TimeZone::Utc);
        let nanosecond = duration([0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 1.0]);
        assert_eq!(add(max, &nanosecond, Overflow::Constrain), Err(RangeError));
        let day = duration([0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0]);
        assert_eq!(add(max, &day, Overflow::Constrain), Err(RangeError));
        assert_eq!(
            add(max, &day.negated(), Overflow::Constrain),
            Ok(NS_MAX_INSTANT - NS_PER_DAY)
        );
    }

    #[test]
    fn rounding_and_days() {
        let plus_one = TimeZone::Offset(60);
        // 1970-01-01T12:30+01:00
        let noon = zoned(11 * HOUR + HOUR / 2, plus_one);
        assert_eq!(
            round(noon, 1, Unit::Day, RoundingMode::HalfExpand),
            Ok(23 * HOUR)
        );
        assert_eq!(round(noon, 1, Unit::Day, RoundingMode::Floor), Ok(-HOUR));
        assert_eq!(
            round(noon, 1, Unit::Hour, RoundingMode::HalfExpand),
            Ok(12 * HOUR)
        );
        assert_eq!(
            round(noon, 6, Unit::Hour, RoundingMode::Trunc),
            Ok(11 * HOUR)
        );
        assert_eq!(hours_in_day(noon), Ok(24.0));
        assert_eq!(
            hours_in_day(zoned(NS_MAX_INSTANT, TimeZone::Utc)),
            Err(RangeError)
        );
        assert_eq!(
            round(
                zoned(NS_MAX_INSTANT, TimeZone::Offset(-1)),
                1,
                Unit::Hour,
                RoundingMode::Ceil
            ),
            Err(RangeError)
        );
    }

    #[test]
    fn strings() {
        let zoned = |epoch_nanoseconds, time_zone| ZonedDateTime {
            epoch_nanoseconds,
            time_zone,
            calendar: Calendar::Iso8601,
        };
        let text = zoned(1_500_000_000, TimeZone::Offset(-330));
        assert_eq!(
            to_iso_string(text, ToStringOptions::AUTO),
            "1969-12-31T18:30:01.5-05:30[-05:30]"
        );
        assert_eq!(
            to_iso_string(zoned(0, TimeZone::Utc), ToStringOptions::AUTO),
            "1970-01-01T00:00:00+00:00[UTC]"
        );
        let options = ToStringOptions {
            precision: Precision::Minute,
            show_calendar: ShowCalendar::Always,
            show_time_zone: ShowTimeZone::Critical,
            show_offset: ShowOffset::Never,
            increment: 1,
            unit: Unit::Minute,
            mode: RoundingMode::Ceil,
        };
        assert_eq!(
            to_iso_string(text, options),
            "1969-12-31T18:31[!-05:30][u-ca=iso8601]"
        );
        let options = ToStringOptions {
            show_time_zone: ShowTimeZone::Never,
            show_offset: ShowOffset::Auto,
            show_calendar: ShowCalendar::Never,
            ..options
        };
        assert_eq!(to_iso_string(text, options), "1969-12-31T18:31-05:30");
    }
}
