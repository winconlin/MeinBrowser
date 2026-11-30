//! Rechnungen mit einem Ausgangspunkt: Internal Duration Records,
//! DifferenceISODateTime, DifferencePlainDateTimeWithRounding und
//! DifferencePlainDateTimeWithTotal, RoundRelativeDuration mit
//! ComputeNudgeWindow, NudgeToCalendarUnit, NudgeToZonedTime,
//! NudgeToDayOrTime und BubbleRelativeDuration, TotalRelativeDuration,
//! DateDurationDays und damit `round`, `total` und `compare` von
//! Temporal.Duration mit einem `relativeTo`.
//!
//! Ohne Zeitzone (~unset~) zählt GetUTCEpochNanoseconds, mit einer
//! Zeitzone (seit Teil 16e-2) GetEpochNanosecondsFor mit ~compatible~; die
//! Rechnung mit einem Temporal.ZonedDateTime als Ausgangspunkt steht in
//! [`crate::zoned`]. Epochzeiten sind `i128` in Nanosekunden.

use crate::RangeError;
use crate::calendar::Calendar;
use crate::date::{self, DateTime, IsoDate};
use crate::duration::{
    DateDuration, Duration, LargestUnit, MAX_TIME_DURATION, RoundOptions, from_internal, is_valid,
};
use crate::rounding::{RoundingMode, divide_to_f64, round_to_increment, rounds_up};
use crate::time::{self, Overflow, Time};
use crate::time_zone::TimeZone;
use crate::unit::{NS_PER_DAY, Unit, validate_rounding_increment};
use crate::zoned::{self, Disambiguation, ZonedDateTime};

/// Ein Temporal.PlainDate als Ausgangspunkt: das Datum und sein Kalender.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PlainDate {
    pub date: IsoDate,
    pub calendar: Calendar,
}

/// Was GetTemporalRelativeToOption liefert, wenn `relativeTo` nicht
/// *undefined* ist: [[PlainRelativeTo]] oder [[ZonedRelativeTo]].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RelativeTo {
    Plain(PlainDate),
    Zoned(ZonedDateTime),
}

/// Ein Internal Duration Record: der Datumsteil und eine Zeitdauer in
/// Nanosekunden.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct InternalDuration {
    pub date: DateDuration,
    pub time: i128,
}

impl InternalDuration {
    /// InternalDurationSign.
    pub fn sign(&self) -> i32 {
        match self.date.sign() {
            0 => self.time.signum() as i32,
            sign => sign,
        }
    }
}

/// ToInternalDurationRecord: Tage im Datumsteil.
pub fn to_internal(duration: &Duration) -> InternalDuration {
    InternalDuration {
        date: duration.date(),
        time: duration.time(),
    }
}

/// ToInternalDurationRecordWith24HourDays: Tage zu je 24 Stunden in der
/// Zeitdauer.
pub fn to_internal_with_24_hour_days(duration: &Duration) -> InternalDuration {
    InternalDuration {
        date: DateDuration {
            days: 0.0,
            ..duration.date()
        },
        time: duration.time_with_days(),
    }
}

/// ToDateDurationRecordWithoutTime: Jahre, Monate und Wochen, dazu die
/// Tage mit den ganzen Tagen aus der Zeit.
pub fn date_duration_without_time(duration: &Duration) -> DateDuration {
    let internal = to_internal_with_24_hour_days(duration);
    DateDuration {
        days: (internal.time / NS_PER_DAY) as f64,
        ..internal.date
    }
}

/// CreateDateDurationRecord: ein RangeError, wenn die Felder keine
/// gültige Dauer sind.
fn date_duration(
    years: f64,
    months: f64,
    weeks: f64,
    days: f64,
) -> Result<DateDuration, RangeError> {
    if !is_valid(&[years, months, weeks, days, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0]) {
        return Err(RangeError);
    }
    Ok(DateDuration {
        years: years + 0.0,
        months: months + 0.0,
        weeks: weeks + 0.0,
        days: days + 0.0,
    })
}

/// AdjustDateDurationRecord: eine Kopie mit anderen Tagen und, wenn
/// angegeben, anderen Wochen und Monaten.
pub fn adjust_date_duration(
    duration: &DateDuration,
    days: f64,
    weeks: Option<f64>,
    months: Option<f64>,
) -> Result<DateDuration, RangeError> {
    date_duration(
        duration.years,
        months.unwrap_or(duration.months),
        weeks.unwrap_or(duration.weeks),
        days,
    )
}

/// Add24HourDaysToTimeDuration: ein RangeError über maxTimeDuration.
fn add_24_hour_days(time: i128, days: f64) -> Result<i128, RangeError> {
    let days = days as i128;
    let result = days
        .checked_mul(NS_PER_DAY)
        .and_then(|days| days.checked_add(time))
        .ok_or(RangeError)?;
    if result.unsigned_abs() > MAX_TIME_DURATION.unsigned_abs() {
        return Err(RangeError);
    }
    Ok(result)
}

/// Die Epochzeit eines Datums mit Uhrzeit: ohne Zeitzone
/// GetUTCEpochNanoseconds, sonst GetEpochNanosecondsFor mit ~compatible~.
fn epoch_for(time_zone: Option<TimeZone>, date_time: DateTime) -> Result<i128, RangeError> {
    match time_zone {
        None => Ok(date::utc_epoch_nanoseconds(date_time)),
        Some(time_zone) => {
            zoned::epoch_nanoseconds_for(time_zone, date_time, Disambiguation::Compatible)
        }
    }
}

/// Das Datum `date` plus `duration` mit ~constrain~ und der Uhrzeit von
/// `start` als Epochzeit (CalendarDateAdd und [`epoch_for`]).
fn epoch_after(
    start: DateTime,
    time_zone: Option<TimeZone>,
    calendar: Calendar,
    duration: &DateDuration,
) -> Result<i128, RangeError> {
    let end = add_date(calendar, start.date, duration, Overflow::Constrain)?;
    epoch_for(
        time_zone,
        DateTime {
            date: end,
            time: start.time,
        },
    )
}

/// CalendarDateAdd.
pub fn add_date(
    calendar: Calendar,
    date: IsoDate,
    duration: &DateDuration,
    overflow: Overflow,
) -> Result<IsoDate, RangeError> {
    match calendar {
        Calendar::Iso8601 => date::add_duration(date, duration, overflow),
    }
}

/// CalendarDateUntil.
pub fn date_until(
    calendar: Calendar,
    one: IsoDate,
    two: IsoDate,
    largest_unit: Unit,
) -> DateDuration {
    match calendar {
        Calendar::Iso8601 => date::until(one, two, largest_unit),
    }
}

/// DifferenceISODateTime.
pub fn difference_date_time(
    one: DateTime,
    two: DateTime,
    calendar: Calendar,
    largest_unit: Unit,
) -> InternalDuration {
    let mut time = time::difference(one.time, two.time);
    let time_sign = time.signum() as i64;
    let date_sign = one.date.cmp(&two.date) as i64;
    let mut adjusted = two.date;
    if time_sign == date_sign {
        adjusted = date::add_days(adjusted, time_sign);
        time -= i128::from(time_sign) * NS_PER_DAY;
    }
    let date_largest_unit = Unit::Day.larger(largest_unit);
    let mut difference = date_until(calendar, one.date, adjusted, date_largest_unit);
    if largest_unit != date_largest_unit {
        time += difference.days as i128 * NS_PER_DAY;
        difference.days = 0.0;
    }
    InternalDuration {
        date: difference,
        time,
    }
}

/// DifferencePlainDateTimeWithRounding.
pub fn difference_with_rounding(
    one: DateTime,
    two: DateTime,
    calendar: Calendar,
    largest_unit: Unit,
    increment: i128,
    smallest_unit: Unit,
    mode: RoundingMode,
) -> Result<InternalDuration, RangeError> {
    if one == two {
        return Ok(InternalDuration::default());
    }
    if !date::date_time_within_limits(one) || !date::date_time_within_limits(two) {
        return Err(RangeError);
    }
    let difference = difference_date_time(one, two, calendar, largest_unit);
    if smallest_unit == Unit::Nanosecond && increment == 1 {
        return Ok(difference);
    }
    let origin = date::utc_epoch_nanoseconds(one);
    let destination = date::utc_epoch_nanoseconds(two);
    round_relative(
        difference,
        origin,
        destination,
        one,
        calendar,
        largest_unit,
        increment,
        smallest_unit,
        mode,
    )
}

/// DifferencePlainDateTimeWithTotal.
pub fn difference_with_total(
    one: DateTime,
    two: DateTime,
    calendar: Calendar,
    unit: Unit,
) -> Result<f64, RangeError> {
    if one == two {
        return Ok(0.0);
    }
    if !date::date_time_within_limits(one) || !date::date_time_within_limits(two) {
        return Err(RangeError);
    }
    let difference = difference_date_time(one, two, calendar, unit);
    if unit == Unit::Nanosecond {
        return Ok(difference.time as f64);
    }
    let origin = date::utc_epoch_nanoseconds(one);
    let destination = date::utc_epoch_nanoseconds(two);
    total_relative(difference, origin, destination, one, calendar, unit)
}

/// Ein Duration Nudge Result Record.
struct Nudge {
    duration: InternalDuration,
    nudged: i128,
    did_expand: bool,
}

/// Was ComputeNudgeWindow liefert.
struct Window {
    r1: i128,
    start: i128,
    end: i128,
    start_duration: DateDuration,
    end_duration: DateDuration,
}

/// ComputeNudgeWindow.
#[allow(clippy::too_many_arguments)]
fn compute_nudge_window(
    sign: i128,
    duration: &InternalDuration,
    origin: i128,
    date_time: DateTime,
    time_zone: Option<TimeZone>,
    calendar: Calendar,
    increment: i128,
    unit: Unit,
    additional_shift: bool,
) -> Result<Window, RangeError> {
    let date = duration.date;
    let shift = |value: i128| {
        if additional_shift {
            value + increment * sign
        } else {
            value
        }
    };
    let (r1, _, start_duration, end_duration) = match unit {
        Unit::Year => {
            let r1 = shift(round_to_increment(
                date.years as i128,
                increment,
                RoundingMode::Trunc,
            ));
            let r2 = r1 + increment * sign;
            (
                r1,
                r2,
                date_duration(r1 as f64, 0.0, 0.0, 0.0)?,
                date_duration(r2 as f64, 0.0, 0.0, 0.0)?,
            )
        }
        Unit::Month => {
            let r1 = shift(round_to_increment(
                date.months as i128,
                increment,
                RoundingMode::Trunc,
            ));
            let r2 = r1 + increment * sign;
            (
                r1,
                r2,
                date_duration(date.years, r1 as f64, 0.0, 0.0)?,
                date_duration(date.years, r2 as f64, 0.0, 0.0)?,
            )
        }
        Unit::Week => {
            let years_months = DateDuration {
                weeks: 0.0,
                days: 0.0,
                ..date
            };
            let weeks_start =
                add_date(calendar, date_time.date, &years_months, Overflow::Constrain)?;
            let weeks_end = date::add_days(weeks_start, date.days as i64);
            let until = date_until(calendar, weeks_start, weeks_end, Unit::Week);
            let weeks = round_to_increment(
                (date.weeks + until.weeks) as i128,
                increment,
                RoundingMode::Trunc,
            );
            let r2 = weeks + increment * sign;
            (
                weeks,
                r2,
                date_duration(date.years, date.months, weeks as f64, 0.0)?,
                date_duration(date.years, date.months, r2 as f64, 0.0)?,
            )
        }
        _ => {
            let days = round_to_increment(date.days as i128, increment, RoundingMode::Trunc);
            let r2 = days + increment * sign;
            (
                days,
                r2,
                date_duration(date.years, date.months, date.weeks, days as f64)?,
                date_duration(date.years, date.months, date.weeks, r2 as f64)?,
            )
        }
    };
    // Die Abkürzung über den Ursprung gilt nur, wenn auch die größeren
    // Einheiten null sind (Konsens vom 19.5.2026, proposal-temporal #3319;
    // vorher genügte r1 = 0).
    let zero =
        |d: &DateDuration| d.years == 0.0 && d.months == 0.0 && d.weeks == 0.0 && d.days == 0.0;
    let start = if r1 == 0 && zero(&start_duration) {
        origin
    } else {
        epoch_after(date_time, time_zone, calendar, &start_duration)?
    };
    let end = epoch_after(date_time, time_zone, calendar, &end_duration)?;
    Ok(Window {
        r1,
        start,
        end,
        start_duration,
        end_duration,
    })
}

/// NudgeToCalendarUnit: das Ergebnis und die genaue Summe [[Total]] als
/// Number.
#[allow(clippy::too_many_arguments)]
fn nudge_to_calendar_unit(
    sign: i128,
    duration: &InternalDuration,
    origin: i128,
    destination: i128,
    date_time: DateTime,
    time_zone: Option<TimeZone>,
    calendar: Calendar,
    increment: i128,
    unit: Unit,
    mode: RoundingMode,
) -> Result<(Nudge, f64), RangeError> {
    let mut did_expand = false;
    let mut window = compute_nudge_window(
        sign, duration, origin, date_time, time_zone, calendar, increment, unit, false,
    )?;
    let inside = |window: &Window| {
        if sign == 1 {
            window.start <= destination && destination <= window.end
        } else {
            window.end <= destination && destination <= window.start
        }
    };
    if !inside(&window) {
        window = compute_nudge_window(
            sign, duration, origin, date_time, time_zone, calendar, increment, unit, true,
        )?;
        if !inside(&window) {
            return Err(RangeError);
        }
        did_expand = true;
    }
    if window.start == window.end {
        return Err(RangeError);
    }
    // progress = (destination − start) / (end − start) und
    // total = r1 + progress × increment × sign, als ein Bruch mit
    // positivem Nenner, damit nur einmal gerundet wird.
    let progressed = destination - window.start;
    let span = window.end - window.start;
    let numerator = window.r1 * span + progressed * increment * sign;
    let total = if span < 0 {
        divide_to_f64(-numerator, -span)
    } else {
        divide_to_f64(numerator, span)
    };
    let expand = if progressed == span {
        true
    } else {
        let q = window.r1.unsigned_abs() / increment.unsigned_abs();
        rounds_up(
            q,
            progressed.unsigned_abs(),
            span.unsigned_abs(),
            mode,
            sign < 0,
        )
    };
    let nudge = if expand {
        did_expand = true;
        Nudge {
            duration: InternalDuration {
                date: window.end_duration,
                time: 0,
            },
            nudged: window.end,
            did_expand,
        }
    } else {
        Nudge {
            duration: InternalDuration {
                date: window.start_duration,
                time: 0,
            },
            nudged: window.start,
            did_expand,
        }
    };
    Ok((nudge, total))
}

/// RoundTimeDurationToIncrement: ein RangeError über maxTimeDuration.
fn round_time_to_increment(
    time: i128,
    increment: i128,
    mode: RoundingMode,
) -> Result<i128, RangeError> {
    let rounded = round_to_increment(time, increment, mode);
    if rounded.unsigned_abs() > MAX_TIME_DURATION.unsigned_abs() {
        return Err(RangeError);
    }
    Ok(rounded)
}

/// NudgeToZonedTime: die Zeitdauer gerundet, und wenn sie damit über den
/// Tag hinausgeht, der Rest vom nächsten Tag aus noch einmal.
#[allow(clippy::too_many_arguments)]
fn nudge_to_zoned_time(
    sign: i128,
    duration: &InternalDuration,
    date_time: DateTime,
    time_zone: TimeZone,
    calendar: Calendar,
    increment: i128,
    unit: Unit,
    mode: RoundingMode,
) -> Result<Nudge, RangeError> {
    let start = add_date(
        calendar,
        date_time.date,
        &duration.date,
        Overflow::Constrain,
    )?;
    let end = date::add_days(start, sign as i64);
    let start_epoch = epoch_for(
        Some(time_zone),
        DateTime {
            date: start,
            time: date_time.time,
        },
    )?;
    let end_epoch = epoch_for(
        Some(time_zone),
        DateTime {
            date: end,
            time: date_time.time,
        },
    )?;
    let day_span = end_epoch - start_epoch;
    let length = unit
        .nanoseconds()
        .unwrap_or(NS_PER_DAY)
        .saturating_mul(increment);
    let rounded = round_time_to_increment(duration.time, length, mode)?;
    let beyond_day_span = rounded - day_span;
    let (time, nudged, day_delta, did_expand) = if beyond_day_span.signum() != -sign {
        let rounded = round_time_to_increment(beyond_day_span, length, mode)?;
        (rounded, end_epoch + rounded, sign, true)
    } else {
        (rounded, start_epoch + rounded, 0, false)
    };
    Ok(Nudge {
        duration: InternalDuration {
            date: DateDuration {
                days: duration.date.days + day_delta as f64,
                ..duration.date
            },
            time,
        },
        nudged,
        did_expand,
    })
}

/// NudgeToDayOrTime.
fn nudge_to_day_or_time(
    duration: &InternalDuration,
    destination: i128,
    largest_unit: Unit,
    increment: i128,
    smallest_unit: Unit,
    mode: RoundingMode,
) -> Result<Nudge, RangeError> {
    let time = add_24_hour_days(duration.time, duration.date.days)?;
    let length = smallest_unit.nanoseconds().unwrap_or(NS_PER_DAY);
    let rounded = round_to_increment(time, length.saturating_mul(increment), mode);
    if rounded.unsigned_abs() > MAX_TIME_DURATION.unsigned_abs() {
        return Err(RangeError);
    }
    let difference = rounded - time;
    let whole_days = time / NS_PER_DAY;
    let rounded_whole_days = rounded / NS_PER_DAY;
    let day_delta = rounded_whole_days - whole_days;
    let did_expand = day_delta.signum() == time.signum();
    let nudged = destination + difference;
    let mut days = 0;
    let mut remainder = rounded;
    if largest_unit.is_date() {
        days = rounded_whole_days;
        remainder = rounded - rounded_whole_days * NS_PER_DAY;
    }
    Ok(Nudge {
        duration: InternalDuration {
            date: DateDuration {
                days: days as f64,
                ..duration.date
            },
            time: remainder,
        },
        nudged,
        did_expand,
    })
}

/// BubbleRelativeDuration.
#[allow(clippy::too_many_arguments)]
fn bubble_relative_duration(
    sign: i128,
    mut duration: InternalDuration,
    nudged: i128,
    date_time: DateTime,
    time_zone: Option<TimeZone>,
    calendar: Calendar,
    largest_unit: Unit,
    smallest_unit: Unit,
) -> Result<InternalDuration, RangeError> {
    if smallest_unit == largest_unit {
        return Ok(duration);
    }
    let largest_index = largest_unit as usize;
    let mut index = smallest_unit as usize;
    while index > largest_index {
        index -= 1;
        let unit = Unit::ALL[index];
        if unit == Unit::Week && largest_unit != Unit::Week {
            continue;
        }
        let date = duration.date;
        let sign_f = sign as f64;
        let end = match unit {
            Unit::Year => date_duration(date.years + sign_f, 0.0, 0.0, 0.0)?,
            Unit::Month => date_duration(date.years, date.months + sign_f, 0.0, 0.0)?,
            _ => date_duration(date.years, date.months, date.weeks + sign_f, 0.0)?,
        };
        let end_epoch = epoch_after(date_time, time_zone, calendar, &end)?;
        let beyond = (nudged - end_epoch).signum();
        if beyond != -sign {
            duration = InternalDuration { date: end, time: 0 };
        } else {
            break;
        }
    }
    Ok(duration)
}

/// RoundRelativeDuration ohne Zeitzone.
#[allow(clippy::too_many_arguments)]
pub fn round_relative(
    duration: InternalDuration,
    origin: i128,
    destination: i128,
    date_time: DateTime,
    calendar: Calendar,
    largest_unit: Unit,
    increment: i128,
    smallest_unit: Unit,
    mode: RoundingMode,
) -> Result<InternalDuration, RangeError> {
    round_relative_duration(
        duration,
        origin,
        destination,
        date_time,
        None,
        calendar,
        largest_unit,
        increment,
        smallest_unit,
        mode,
    )
}

/// RoundRelativeDuration. Mit einer Zeitzone hat auch ein Tag keine feste
/// Länge, und Zeiteinheiten runden mit NudgeToZonedTime.
#[allow(clippy::too_many_arguments)]
pub fn round_relative_duration(
    duration: InternalDuration,
    origin: i128,
    destination: i128,
    date_time: DateTime,
    time_zone: Option<TimeZone>,
    calendar: Calendar,
    largest_unit: Unit,
    increment: i128,
    smallest_unit: Unit,
    mode: RoundingMode,
) -> Result<InternalDuration, RangeError> {
    let irregular_length_unit =
        smallest_unit.is_calendar() || (time_zone.is_some() && smallest_unit == Unit::Day);
    let sign = if duration.sign() < 0 { -1 } else { 1 };
    let nudge = if irregular_length_unit {
        nudge_to_calendar_unit(
            sign,
            &duration,
            origin,
            destination,
            date_time,
            time_zone,
            calendar,
            increment,
            smallest_unit,
            mode,
        )?
        .0
    } else if let Some(time_zone) = time_zone {
        nudge_to_zoned_time(
            sign,
            &duration,
            date_time,
            time_zone,
            calendar,
            increment,
            smallest_unit,
            mode,
        )?
    } else {
        nudge_to_day_or_time(
            &duration,
            destination,
            largest_unit,
            increment,
            smallest_unit,
            mode,
        )?
    };
    let mut duration = nudge.duration;
    if nudge.did_expand && smallest_unit != Unit::Week {
        let start_unit = smallest_unit.larger(Unit::Day);
        duration = bubble_relative_duration(
            sign,
            duration,
            nudge.nudged,
            date_time,
            time_zone,
            calendar,
            largest_unit,
            start_unit,
        )?;
    }
    Ok(duration)
}

/// TotalRelativeDuration ohne Zeitzone.
pub fn total_relative(
    duration: InternalDuration,
    origin: i128,
    destination: i128,
    date_time: DateTime,
    calendar: Calendar,
    unit: Unit,
) -> Result<f64, RangeError> {
    total_relative_duration(
        duration,
        origin,
        destination,
        date_time,
        None,
        calendar,
        unit,
    )
}

/// TotalRelativeDuration. Mit einer Zeitzone zählt auch ein Tag wie eine
/// Einheit des Kalenders.
pub fn total_relative_duration(
    duration: InternalDuration,
    origin: i128,
    destination: i128,
    date_time: DateTime,
    time_zone: Option<TimeZone>,
    calendar: Calendar,
    unit: Unit,
) -> Result<f64, RangeError> {
    if unit.is_calendar() || (time_zone.is_some() && unit == Unit::Day) {
        let sign = if duration.sign() < 0 { -1 } else { 1 };
        let (_, total) = nudge_to_calendar_unit(
            sign,
            &duration,
            origin,
            destination,
            date_time,
            time_zone,
            calendar,
            1,
            unit,
            RoundingMode::Trunc,
        )?;
        return Ok(total);
    }
    let time = add_24_hour_days(duration.time, duration.date.days)?;
    Ok(divide_to_f64(
        time,
        unit.nanoseconds().unwrap_or(NS_PER_DAY),
    ))
}

/// DateDurationDays: die Tage der Dauer ab `relative`, Jahre, Monate und
/// Wochen nach dem Kalender gezählt.
pub fn date_duration_days(date: &DateDuration, relative: PlainDate) -> Result<f64, RangeError> {
    let years_months_weeks = DateDuration { days: 0.0, ..*date };
    if years_months_weeks.sign() == 0 {
        return Ok(date.days);
    }
    let later = add_date(
        relative.calendar,
        relative.date,
        &years_months_weeks,
        Overflow::Constrain,
    )?;
    let days = date::epoch_days(later) - date::epoch_days(relative.date);
    Ok(date.days + days as f64)
}

/// Das Ziel von `round` und `total` mit einem Datum: das Datum plus die
/// Dauer, Tage zu je 24 Stunden.
fn target(duration: &Duration, relative: PlainDate) -> Result<(DateTime, DateTime), RangeError> {
    let internal = to_internal_with_24_hour_days(duration);
    let (days, target_time) = time::add(Time::MIDNIGHT, internal.time);
    let date_duration = DateDuration {
        days: days as f64,
        ..internal.date
    };
    let target_date = add_date(
        relative.calendar,
        relative.date,
        &date_duration,
        Overflow::Constrain,
    )?;
    Ok((
        DateTime {
            date: relative.date,
            time: Time::MIDNIGHT,
        },
        DateTime {
            date: target_date,
            time: target_time,
        },
    ))
}

/// Temporal.Duration.prototype.round mit einem Temporal.PlainDate als
/// `relativeTo`, nach den Prüfungen der Optionen.
pub fn round_relative_to(
    duration: &Duration,
    largest_unit: Unit,
    increment: i128,
    smallest_unit: Unit,
    mode: RoundingMode,
    relative: PlainDate,
) -> Result<Duration, RangeError> {
    let (start, end) = target(duration, relative)?;
    let internal = difference_with_rounding(
        start,
        end,
        relative.calendar,
        largest_unit,
        increment,
        smallest_unit,
        mode,
    )?;
    from_internal(internal.date, internal.time, largest_unit)
}

/// Temporal.Duration.prototype.total mit einem Temporal.PlainDate als
/// `relativeTo`.
pub fn total_relative_to(
    duration: &Duration,
    unit: Unit,
    relative: PlainDate,
) -> Result<f64, RangeError> {
    let (start, end) = target(duration, relative)?;
    difference_with_total(start, end, relative.calendar, unit)
}

/// Temporal.Duration.compare nach dem Lesen der Argumente, mit oder ohne
/// `relativeTo`. Mit einem Temporal.ZonedDateTime zählen beide Dauern ab
/// ihm, sobald eine Tage oder größere Einheiten hat.
pub fn compare(
    one: &Duration,
    two: &Duration,
    relative: Option<RelativeTo>,
) -> Result<i32, RangeError> {
    if one.fields() == two.fields() {
        return Ok(0);
    }
    let largest_one = one.default_largest_unit();
    let largest_two = two.default_largest_unit();
    let first = to_internal(one);
    let second = to_internal(two);
    if let Some(RelativeTo::Zoned(zoned)) = relative
        && (largest_one.is_date() || largest_two.is_date())
    {
        let after_one = zoned::add_internal(zoned, &first, Overflow::Constrain)?;
        let after_two = zoned::add_internal(zoned, &second, Overflow::Constrain)?;
        return Ok(after_one.cmp(&after_two) as i32);
    }
    let calendar_units = largest_one.is_calendar() || largest_two.is_calendar();
    let (days_one, days_two) = if calendar_units {
        let Some(RelativeTo::Plain(relative)) = relative else {
            return Err(RangeError);
        };
        (
            date_duration_days(&first.date, relative)?,
            date_duration_days(&second.date, relative)?,
        )
    } else {
        (one.days, two.days)
    };
    let time_one = add_24_hour_days(first.time, days_one)?;
    let time_two = add_24_hour_days(second.time, days_two)?;
    Ok(time_one.cmp(&time_two) as i32)
}

/// Die Prüfungen von Temporal.Duration.prototype.round nach dem Lesen der
/// Optionen und die Rechnung mit oder ohne `relativeTo`.
pub fn round(
    duration: &Duration,
    options: RoundOptions,
    relative: Option<RelativeTo>,
) -> Result<Duration, RangeError> {
    let Some(relative) = relative else {
        return crate::duration::round(duration, options);
    };
    let smallest_unit = options.smallest_unit.unwrap_or(Unit::Nanosecond);
    let default_largest_unit = duration.default_largest_unit().larger(smallest_unit);
    let largest_unit = match options.largest_unit {
        LargestUnit::Unset if options.smallest_unit.is_none() => return Err(RangeError),
        LargestUnit::Unset | LargestUnit::Auto => default_largest_unit,
        LargestUnit::Unit(unit) => unit,
    };
    if largest_unit.larger(smallest_unit) != largest_unit {
        return Err(RangeError);
    }
    if let Some(maximum) = smallest_unit.maximum_increment() {
        validate_rounding_increment(options.increment, maximum, false)?;
    }
    if options.increment > 1 && largest_unit != smallest_unit && smallest_unit.is_date() {
        return Err(RangeError);
    }
    match relative {
        RelativeTo::Zoned(zoned) => zoned::round_duration(
            duration,
            largest_unit,
            options.increment,
            smallest_unit,
            options.mode,
            zoned,
        ),
        RelativeTo::Plain(relative) => round_relative_to(
            duration,
            largest_unit,
            options.increment,
            smallest_unit,
            options.mode,
            relative,
        ),
    }
}

/// Temporal.Duration.prototype.total mit oder ohne `relativeTo`.
pub fn total(
    duration: &Duration,
    unit: Unit,
    relative: Option<RelativeTo>,
) -> Result<f64, RangeError> {
    match relative {
        Some(RelativeTo::Zoned(zoned)) => zoned::total_duration(duration, unit, zoned),
        Some(RelativeTo::Plain(relative)) => total_relative_to(duration, unit, relative),
        None => crate::duration::total(duration, unit),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn plain(year: i64, month: u8, day: u8) -> RelativeTo {
        RelativeTo::Plain(PlainDate {
            date: IsoDate { year, month, day },
            calendar: Calendar::Iso8601,
        })
    }

    fn duration(fields: [f64; 10]) -> Duration {
        Duration::new(fields).unwrap()
    }

    fn years_months(years: f64, months: f64, days: f64) -> Duration {
        duration([years, months, 0.0, days, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0])
    }

    fn options(largest: Option<Unit>, smallest: Option<Unit>, mode: RoundingMode) -> RoundOptions {
        RoundOptions {
            largest_unit: largest.map_or(LargestUnit::Unset, LargestUnit::Unit),
            smallest_unit: smallest,
            increment: 1,
            mode,
        }
    }

    #[test]
    fn rounding_with_a_date() {
        // Ein Monat ab dem 31. Januar 2020 ist der 29. Februar, also
        // 29 Tage.
        let one_month = years_months(0.0, 1.0, 0.0);
        let result = round(
            &one_month,
            options(Some(Unit::Day), None, RoundingMode::HalfExpand),
            Some(plain(2020, 1, 31)),
        )
        .unwrap();
        assert_eq!(result.days, 29.0);
        // 45 Tage ab dem 1. Januar 2020 sind ein Monat und 14 Tage; auf
        // Monate gerundet zwei (14 von 29 Tagen sind weniger als die
        // Hälfte), mit ceil zwei.
        let days = years_months(0.0, 0.0, 45.0);
        let result = round(
            &days,
            options(
                Some(Unit::Month),
                Some(Unit::Month),
                RoundingMode::HalfExpand,
            ),
            Some(plain(2020, 1, 1)),
        )
        .unwrap();
        assert_eq!(result.months, 1.0);
        let result = round(
            &days,
            options(Some(Unit::Month), Some(Unit::Month), RoundingMode::Ceil),
            Some(plain(2020, 1, 1)),
        )
        .unwrap();
        assert_eq!(result.months, 2.0);
        // 400 Tage in Jahren mit Monaten.
        let result = round(
            &years_months(0.0, 0.0, 400.0),
            options(Some(Unit::Year), Some(Unit::Day), RoundingMode::HalfExpand),
            Some(plain(2020, 1, 1)),
        )
        .unwrap();
        assert_eq!((result.years, result.months, result.days), (1.0, 1.0, 3.0));
        // Ein Jahr und elf Monate und 20 Tage auf Jahre gerundet: zwei.
        let result = round(
            &years_months(1.0, 11.0, 20.0),
            options(Some(Unit::Year), Some(Unit::Year), RoundingMode::HalfExpand),
            Some(plain(2020, 1, 1)),
        )
        .unwrap();
        assert_eq!(result.years, 2.0);
        // Rückwärts.
        let result = round(
            &years_months(0.0, 0.0, -45.0),
            options(Some(Unit::Month), Some(Unit::Day), RoundingMode::HalfExpand),
            Some(plain(2020, 3, 1)),
        )
        .unwrap();
        assert_eq!((result.months, result.days), (-1.0, -16.0));
    }

    #[test]
    fn totals_and_comparison() {
        let total_of = |d: &Duration, unit, relative| total(d, unit, Some(relative)).unwrap();
        assert_eq!(
            total_of(
                &years_months(0.0, 0.0, 45.0),
                Unit::Month,
                plain(2020, 1, 1)
            ),
            1.0 + 14.0 / 29.0
        );
        assert_eq!(
            total_of(&years_months(1.0, 0.0, 0.0), Unit::Day, plain(2020, 1, 1)),
            366.0
        );
        assert_eq!(
            total_of(&years_months(1.0, 0.0, 0.0), Unit::Day, plain(2021, 1, 1)),
            365.0
        );
        assert_eq!(
            total_of(&years_months(0.0, 6.0, 0.0), Unit::Year, plain(2020, 1, 1)),
            182.0 / 366.0
        );
        let month = years_months(0.0, 1.0, 0.0);
        let days = years_months(0.0, 0.0, 30.0);
        assert_eq!(compare(&month, &days, Some(plain(2020, 2, 1))), Ok(-1));
        assert_eq!(compare(&month, &days, Some(plain(2020, 1, 1))), Ok(1));
        assert_eq!(compare(&month, &days, Some(plain(2020, 4, 1))), Ok(0));
        assert_eq!(compare(&month, &days, None), Err(RangeError));
        assert_eq!(
            total(
                &years_months(300_000.0, 0.0, 0.0),
                Unit::Day,
                Some(plain(2020, 1, 1))
            ),
            Err(RangeError)
        );
    }
}
