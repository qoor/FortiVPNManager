use std::time::SystemTime;

use fvm_user_protocol::service::{IdleState, ScheduleState, SleepState};
use fvm_user_protocol::ui::{Schedule, TimeOfDay, Weekday};
use jiff::civil::{self, Date};
use jiff::tz::TimeZone;
use jiff::{Timestamp, ToSpan};

use super::OsEvent;

/// What the OS told of the use of the device.
#[derive(Clone, Copy, Default)]
pub(super) struct DeviceUse {
    pub screen_locked: bool,
    pub displays_off: bool,
    pub asleep: bool,
}

/// The use of the device after `event`.
pub(super) fn device_use(before: DeviceUse, event: OsEvent) -> DeviceUse {
    match event {
        OsEvent::ScreenLocked => DeviceUse {
            screen_locked: true,
            ..before
        },
        OsEvent::ScreenUnlocked => DeviceUse {
            screen_locked: false,
            ..before
        },
        OsEvent::DisplaysOff => DeviceUse {
            displays_off: true,
            ..before
        },
        OsEvent::DisplaysOn => DeviceUse {
            displays_off: false,
            ..before
        },
        OsEvent::Slept => DeviceUse {
            asleep: true,
            ..before
        },
        OsEvent::Woke => DeviceUse {
            asleep: false,
            ..before
        },
    }
}

/// Whether the device sleeps, when that changed from `before` to `now`.
pub(super) fn sleep_change(before: DeviceUse, now: DeviceUse) -> Option<SleepState> {
    (before.asleep != now.asleep).then_some(if now.asleep {
        SleepState::Asleep
    } else {
        SleepState::Awake
    })
}

/// Whether the user is away, when that changed from `before` to `now`.
pub(super) fn idle_change(before: DeviceUse, now: DeviceUse) -> Option<IdleState> {
    (is_away(before) != is_away(now)).then_some(if is_away(now) {
        IdleState::Away
    } else {
        IdleState::InUse
    })
}

fn is_away(device: DeviceUse) -> bool {
    device.screen_locked || device.displays_off || device.asleep
}

/// The schedule's state at `now`, for a schedule that is new or changed.
pub(super) fn schedule_state(
    schedule: &Schedule,
    now: SystemTime,
    time_zone: &TimeZone,
) -> ScheduleState {
    state_at(schedule, now, time_zone, false)
}

/// The schedule's state at `now`, when a start or an end came since `looked_at`; None when none
/// did.
pub(super) fn schedule_change(
    schedule: &Schedule,
    looked_at: SystemTime,
    now: SystemTime,
    time_zone: &TimeZone,
) -> Option<ScheduleState> {
    next_boundary(schedule, looked_at, time_zone)
        .is_some_and(|at| at <= now)
        .then(|| state_at(schedule, now, time_zone, true))
}

/// Whether `state` says something else of the time than `reported`. How the time came to be in
/// the schedule makes no difference.
pub(super) fn is_news(reported: Option<ScheduleState>, state: ScheduleState) -> bool {
    match (reported, state) {
        (Some(ScheduleState::Inside { end: reported, .. }), ScheduleState::Inside { end, .. }) => {
            reported != end
        }
        (reported, state) => reported != Some(state),
    }
}

fn state_at(
    schedule: &Schedule,
    now: SystemTime,
    time_zone: &TimeZone,
    started: bool,
) -> ScheduleState {
    if !schedule.enabled {
        return ScheduleState::Off;
    }
    let windows = windows(schedule, now, time_zone);
    match windows.iter().find(|window| now < window.end) {
        Some(window) if window.start <= now => ScheduleState::Inside {
            end: window.end,
            started,
        },
        next => ScheduleState::Outside {
            next_start: next.map(|window| window.start),
        },
    }
}

/// The first start or end after `after`; None when the schedule is off or has no day.
pub(super) fn next_boundary(
    schedule: &Schedule,
    after: SystemTime,
    time_zone: &TimeZone,
) -> Option<SystemTime> {
    if !schedule.enabled {
        return None;
    }
    windows(schedule, after, time_zone)
        .into_iter()
        .flat_map(|window| [window.start, window.end])
        .find(|boundary| *boundary > after)
}

/// The scheduled hours of one day: from `start` on, until `end`.
struct Window {
    start: SystemTime,
    end: SystemTime,
}

/// The scheduled hours of the days from `around` to two weeks after it, in order: they hold the
/// next ones when a day is chosen, also when a clock change takes the hours of one day away.
fn windows(schedule: &Schedule, around: SystemTime, time_zone: &TimeZone) -> Vec<Window> {
    let today = Timestamp::try_from(around)
        .expect("a time within the calendar")
        .to_zoned(time_zone.clone())
        .date();
    (0..=14)
        .map(|days| {
            today
                .checked_add(days.days())
                .expect("a day within the calendar")
        })
        .filter(|day| schedule.days.contains(&weekday(*day)))
        .map(|day| Window {
            start: local_time(day, schedule.start, time_zone),
            end: local_time(day, schedule.end, time_zone),
        })
        .filter(|window| window.start < window.end)
        .collect()
}

/// `time` on `day`. A time a clock change skips is moved past the change, and of one that comes
/// twice it is the first.
fn local_time(day: Date, time: TimeOfDay, time_zone: &TimeZone) -> SystemTime {
    let hour = i8::try_from(time.hour).expect("an hour of the day");
    let minute = i8::try_from(time.minute).expect("a minute of the hour");
    day.at(hour, minute, 0, 0)
        .to_zoned(time_zone.clone())
        .expect("a time within the calendar")
        .timestamp()
        .into()
}

fn weekday(day: Date) -> Weekday {
    match day.weekday() {
        civil::Weekday::Monday => Weekday::Mon,
        civil::Weekday::Tuesday => Weekday::Tue,
        civil::Weekday::Wednesday => Weekday::Wed,
        civil::Weekday::Thursday => Weekday::Thu,
        civil::Weekday::Friday => Weekday::Fri,
        civil::Weekday::Saturday => Weekday::Sat,
        civil::Weekday::Sunday => Weekday::Sun,
    }
}

#[cfg(test)]
mod tests;
