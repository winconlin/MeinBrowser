//! Datum mit Uhrzeit in einer Zeitzone für Temporal.ZonedDateTime (Anker
//! sec-temporal-zoneddatetime-abstract-ops und
//! sec-temporal-timezone-abstract-ops): GetISODateTimeFor,
//! GetPossibleEpochNanoseconds, GetEpochNanosecondsFor, GetStartOfDay,
//! InterpretISODateTimeOffset, AddZonedDateTime, DifferenceZonedDateTime
//! mit Rundung und mit Summe, DifferenceTemporalZonedDateTime nach dem
//! Lesen der Optionen, die Rechnung von `round`, `hoursInDay`,
//! TemporalZonedDateTimeToString und die von `round` und `total` einer
//! Temporal.Duration mit einem Temporal.ZonedDateTime als `relativeTo`.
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
use crate::relative::{self, InternalDuration};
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

/// AddZonedDateTime mit einer Temporal.Duration.
pub fn add(
    zoned: ZonedDateTime,
    duration: &Duration,
    overflow: Overflow,
) -> Result<i128, RangeError> {
    add_internal(zoned, &relative::to_internal(duration), overflow)
}

/// AddZonedDateTime: der Datumsteil nach dem Kalender in der Ortszeit, der
/// Zeitteil als genaue Zeit.
pub fn add_internal(
    zoned: ZonedDateTime,
    internal: &InternalDuration,
    overflow: Overflow,
) -> Result<i128, RangeError> {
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

/// DifferenceZonedDateTime: Tage und größere Einheiten nach dem Kalender
/// in der Ortszeit, der Rest als genaue Zeit. Das Vorzeichen `sign` ist
/// wie in der Spezifikation das umgekehrte der Differenz.
pub fn difference(
    one: i128,
    two: i128,
    time_zone: TimeZone,
    calendar: Calendar,
    largest_unit: Unit,
) -> Result<InternalDuration, RangeError> {
    if one == two {
        return Ok(InternalDuration::default());
    }
    let start = date_time_for(time_zone, one);
    let end = date_time_for(time_zone, two);
    if start.date == end.date {
        return Ok(InternalDuration {
            time: two - one,
            ..InternalDuration::default()
        });
    }
    let sign: i64 = if two - one < 0 { 1 } else { -1 };
    let max_day_correction = if sign == -1 { 2 } else { 1 };
    let mut day_correction = 0;
    if time::difference(start.time, end.time).signum() as i64 == sign {
        day_correction += 1;
    }
    while day_correction <= max_day_correction {
        let intermediate = DateTime {
            date: date::add_days(end.date, day_correction * sign),
            time: start.time,
        };
        let intermediate_ns =
            epoch_nanoseconds_for(time_zone, intermediate, Disambiguation::Compatible)?;
        let time = two - intermediate_ns;
        if time.signum() as i64 != sign {
            let date_largest_unit = largest_unit.larger(Unit::Day);
            let date =
                relative::date_until(calendar, start.date, intermediate.date, date_largest_unit);
            return Ok(InternalDuration { date, time });
        }
        day_correction += 1;
    }
    // Ohne Übergänge passt schon die erste oder zweite Korrektur.
    Err(RangeError)
}

/// DifferenceInstant: die Zeitdauer zwischen zwei Zeitpunkten, gerundet.
fn difference_instant(
    one: i128,
    two: i128,
    increment: i128,
    smallest_unit: Unit,
    mode: RoundingMode,
) -> Result<InternalDuration, RangeError> {
    Ok(InternalDuration {
        time: duration::round_time(two - one, increment, smallest_unit, mode)?,
        ..InternalDuration::default()
    })
}

/// DifferenceZonedDateTimeWithRounding.
#[allow(clippy::too_many_arguments)]
pub fn difference_with_rounding(
    one: i128,
    two: i128,
    time_zone: TimeZone,
    calendar: Calendar,
    largest_unit: Unit,
    increment: i128,
    smallest_unit: Unit,
    mode: RoundingMode,
) -> Result<InternalDuration, RangeError> {
    if !largest_unit.is_date() {
        return difference_instant(one, two, increment, smallest_unit, mode);
    }
    let difference = difference(one, two, time_zone, calendar, largest_unit)?;
    if smallest_unit == Unit::Nanosecond && increment == 1 {
        return Ok(difference);
    }
    relative::round_relative_duration(
        difference,
        one,
        two,
        date_time_for(time_zone, one),
        Some(time_zone),
        calendar,
        largest_unit,
        increment,
        smallest_unit,
        mode,
    )
}

/// DifferenceZonedDateTimeWithTotal.
pub fn difference_with_total(
    one: i128,
    two: i128,
    time_zone: TimeZone,
    calendar: Calendar,
    unit: Unit,
) -> Result<f64, RangeError> {
    if !unit.is_date() {
        return Ok(duration::total_time(two - one, unit));
    }
    let difference = difference(one, two, time_zone, calendar, unit)?;
    relative::total_relative_duration(
        difference,
        one,
        two,
        date_time_for(time_zone, one),
        Some(time_zone),
        calendar,
        unit,
    )
}

/// DifferenceTemporalZonedDateTime nach CalendarEquals und
/// GetDifferenceSettings, für `until`; `since` negiert das Ergebnis und die
/// Rundungsart. Mit Tagen oder größeren Einheiten müssen die Zeitzonen
/// gleich sein.
pub fn until(
    one: ZonedDateTime,
    two: ZonedDateTime,
    largest_unit: Unit,
    increment: i128,
    smallest_unit: Unit,
    mode: RoundingMode,
) -> Result<Duration, RangeError> {
    if !largest_unit.is_date() {
        return instant::difference(
            one.epoch_nanoseconds,
            two.epoch_nanoseconds,
            increment,
            smallest_unit,
            mode,
            largest_unit,
        );
    }
    if one.time_zone != two.time_zone {
        return Err(RangeError);
    }
    if one.epoch_nanoseconds == two.epoch_nanoseconds {
        return Ok(Duration::default());
    }
    let internal = difference_with_rounding(
        one.epoch_nanoseconds,
        two.epoch_nanoseconds,
        one.time_zone,
        one.calendar,
        largest_unit,
        increment,
        smallest_unit,
        mode,
    )?;
    duration::from_internal(internal.date, internal.time, Unit::Hour)
}

/// Temporal.Duration.prototype.round mit einem Temporal.ZonedDateTime als
/// `relativeTo`, nach den Prüfungen der Optionen.
pub fn round_duration(
    duration: &Duration,
    largest_unit: Unit,
    increment: i128,
    smallest_unit: Unit,
    mode: RoundingMode,
    relative: ZonedDateTime,
) -> Result<Duration, RangeError> {
    let internal = relative::to_internal(duration);
    let target = add_internal(relative, &internal, Overflow::Constrain)?;
    let internal = difference_with_rounding(
        relative.epoch_nanoseconds,
        target,
        relative.time_zone,
        relative.calendar,
        largest_unit,
        increment,
        smallest_unit,
        mode,
    )?;
    let largest_unit = if largest_unit.is_date() {
        Unit::Hour
    } else {
        largest_unit
    };
    duration::from_internal(internal.date, internal.time, largest_unit)
}

/// Temporal.Duration.prototype.total mit einem Temporal.ZonedDateTime als
/// `relativeTo`.
pub fn total_duration(
    duration: &Duration,
    unit: Unit,
    relative: ZonedDateTime,
) -> Result<f64, RangeError> {
    let internal = relative::to_internal(duration);
    let target = add_internal(relative, &internal, Overflow::Constrain)?;
    difference_with_total(
        relative.epoch_nanoseconds,
        target,
        relative.time_zone,
        relative.calendar,
        unit,
    )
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

    fn fields(hours: f64, minutes: f64, [years, months, weeks, days]: [f64; 4]) -> [f64; 10] {
        [
            years, months, weeks, days, hours, minutes, 0.0, 0.0, 0.0, 0.0,
        ]
    }

    #[test]
    fn differences() {
        let plus_one = TimeZone::Offset(60);
        let until_in = |one, two, largest, increment, smallest, mode| {
            until(one, two, largest, increment, smallest, mode).map(|d| d.fields())
        };
        let exact = |one, two, largest| {
            until_in(one, two, largest, 1, Unit::Nanosecond, RoundingMode::Trunc)
        };
        // 1970-01-01T00:00+01:00 bis 1970-02-15T12:30+01:00.
        let one = zoned(-HOUR, plus_one);
        let two = zoned(45 * NS_PER_DAY + 11 * HOUR + HOUR / 2, plus_one);
        assert_eq!(
            exact(one, two, Unit::Hour),
            Ok(fields(1092.0, 30.0, [0.0; 4]))
        );
        assert_eq!(
            exact(one, two, Unit::Month),
            Ok(fields(12.0, 30.0, [0.0, 1.0, 0.0, 14.0]))
        );
        assert_eq!(
            exact(one, two, Unit::Week),
            Ok(fields(12.0, 30.0, [0.0, 0.0, 6.0, 3.0]))
        );
        assert_eq!(
            exact(two, one, Unit::Year),
            Ok(fields(-12.0, -30.0, [0.0, -1.0, 0.0, -14.0]))
        );
        // Die Uhrzeit des Ziels liegt vor der des Starts: ein Tag weniger.
        let evening = zoned(18 * HOUR, TimeZone::Utc);
        let morning = zoned(2 * NS_PER_DAY + 6 * HOUR, TimeZone::Utc);
        assert_eq!(
            exact(evening, morning, Unit::Day),
            Ok(fields(12.0, 0.0, [0.0, 0.0, 0.0, 1.0]))
        );
        assert_eq!(
            exact(morning, evening, Unit::Day),
            Ok(fields(-12.0, 0.0, [0.0, 0.0, 0.0, -1.0]))
        );
        // Tage sind mit einer Zeitzone eine Einheit des Kalenders.
        let days = |mode| until_in(evening, morning, Unit::Day, 1, Unit::Day, mode);
        assert_eq!(
            days(RoundingMode::HalfExpand),
            Ok(fields(0.0, 0.0, [0.0, 0.0, 0.0, 2.0]))
        );
        assert_eq!(
            days(RoundingMode::Trunc),
            Ok(fields(0.0, 0.0, [0.0, 0.0, 0.0, 1.0]))
        );
        assert_eq!(
            until_in(
                evening,
                morning,
                Unit::Day,
                8,
                Unit::Hour,
                RoundingMode::HalfExpand
            ),
            Ok(fields(16.0, 0.0, [0.0, 0.0, 0.0, 1.0]))
        );
        // Andere Zeitzone: nur mit Stunden oder kleineren Einheiten.
        let elsewhere = zoned(two.epoch_nanoseconds, TimeZone::Utc);
        assert_eq!(exact(one, elsewhere, Unit::Day), Err(RangeError));
        assert_eq!(
            exact(one, elsewhere, Unit::Hour),
            Ok(fields(1092.0, 30.0, [0.0; 4]))
        );
        assert_eq!(exact(one, one, Unit::Year), Ok([0.0; 10]));
        assert_eq!(
            difference(
                evening.epoch_nanoseconds,
                morning.epoch_nanoseconds,
                TimeZone::Utc,
                Calendar::Iso8601,
                Unit::Day
            )
            .map(|d| d.time),
            Ok(12 * HOUR)
        );
    }

    #[test]
    fn durations_relative_to_a_zone() {
        let start = zoned(0, TimeZone::Utc);
        let duration = |hours, minutes, date| Duration::from_fields(fields(hours, minutes, date));
        let round_in = |d: &Duration, largest, smallest| {
            round_duration(d, largest, 1, smallest, RoundingMode::HalfExpand, start)
                .map(|d| d.fields())
        };
        assert_eq!(
            round_in(&duration(36.0, 0.0, [0.0; 4]), Unit::Day, Unit::Nanosecond),
            Ok(fields(12.0, 0.0, [0.0, 0.0, 0.0, 1.0]))
        );
        assert_eq!(
            round_in(&duration(36.0, 30.0, [0.0; 4]), Unit::Day, Unit::Hour),
            Ok(fields(13.0, 0.0, [0.0, 0.0, 0.0, 1.0]))
        );
        // Über die Länge des Tages hinaus gerundet: ein ganzer Tag mehr.
        assert_eq!(
            round_in(&duration(47.0, 45.0, [0.0; 4]), Unit::Day, Unit::Hour),
            Ok(fields(0.0, 0.0, [0.0, 0.0, 0.0, 2.0]))
        );
        assert_eq!(
            round_in(
                &duration(0.0, 0.0, [0.0, 0.0, 0.0, 1.0]),
                Unit::Hour,
                Unit::Nanosecond
            ),
            Ok(fields(24.0, 0.0, [0.0; 4]))
        );
        let one_and_a_half = duration(12.0, 0.0, [0.0, 0.0, 0.0, 1.0]);
        assert_eq!(total_duration(&one_and_a_half, Unit::Day, start), Ok(1.5));
        assert_eq!(total_duration(&one_and_a_half, Unit::Hour, start), Ok(36.0));
        // Ein Monat und 14 Tage ab dem 1. Januar (+01:00): der Februar hat
        // 28 Tage.
        let january = zoned(-HOUR, TimeZone::Offset(60));
        let february = zoned(31 * NS_PER_DAY - HOUR, TimeZone::Offset(60));
        assert_eq!(
            total_duration(
                &duration(0.0, 0.0, [0.0, 1.0, 0.0, 14.0]),
                Unit::Month,
                january
            ),
            Ok(1.5)
        );
        let month = duration(0.0, 0.0, [0.0, 1.0, 0.0, 0.0]);
        let days = duration(0.0, 0.0, [0.0, 0.0, 0.0, 31.0]);
        let compare_in = |relative| {
            relative::compare(&month, &days, Some(relative::RelativeTo::Zoned(relative)))
        };
        assert_eq!(compare_in(january), Ok(0));
        assert_eq!(compare_in(february), Ok(-1));
        assert_eq!(
            relative::compare(
                &duration(24.0, 0.0, [0.0; 4]),
                &duration(0.0, 0.0, [0.0, 0.0, 0.0, 1.0]),
                Some(relative::RelativeTo::Zoned(start))
            ),
            Ok(0)
        );
        // Über den letzten Zeitpunkt hinaus.
        let max = zoned(NS_MAX_INSTANT, TimeZone::Utc);
        assert_eq!(
            total_duration(&duration(0.0, 0.0, [0.0, 0.0, 0.0, 1.0]), Unit::Day, max),
            Err(RangeError)
        );
    }
}
