use super::*;

/// Monday to Friday, 09:00 to 18:00.
fn weekdays() -> Schedule {
    Schedule {
        enabled: true,
        days: vec![
            Weekday::Mon,
            Weekday::Tue,
            Weekday::Wed,
            Weekday::Thu,
            Weekday::Fri,
        ],
        start: TimeOfDay { hour: 9, minute: 0 },
        end: TimeOfDay {
            hour: 18,
            minute: 0,
        },
    }
}

fn seoul() -> TimeZone {
    TimeZone::fixed(jiff::tz::offset(9))
}

fn in_zone(time_zone: &TimeZone, month: i8, day: i8, hour: i8, minute: i8) -> SystemTime {
    civil::date(2026, month, day)
        .at(hour, minute, 0, 0)
        .to_zoned(time_zone.clone())
        .unwrap()
        .timestamp()
        .into()
}

/// A time in May 2026 in Seoul, where the 18th is a Monday.
fn at(day: i8, hour: i8, minute: i8) -> SystemTime {
    in_zone(&seoul(), 5, day, hour, minute)
}

fn state(schedule: &Schedule, now: SystemTime) -> ScheduleState {
    schedule_state(schedule, now, &seoul())
}

fn inside(end: SystemTime, started: bool) -> ScheduleState {
    ScheduleState::Inside { end, started }
}

fn outside(next_start: SystemTime) -> ScheduleState {
    ScheduleState::Outside {
        next_start: Some(next_start),
    }
}

#[test]
fn the_user_is_away_until_nothing_of_the_device_says_so() {
    let steps = [
        (OsEvent::ScreenLocked, Some(IdleState::Away)),
        (OsEvent::DisplaysOff, None),
        (OsEvent::Slept, None),
        (OsEvent::Woke, None),
        (OsEvent::DisplaysOn, None),
        (OsEvent::ScreenUnlocked, Some(IdleState::InUse)),
        (OsEvent::DisplaysOff, Some(IdleState::Away)),
        (OsEvent::DisplaysOn, Some(IdleState::InUse)),
        (OsEvent::Slept, Some(IdleState::Away)),
        (OsEvent::Woke, Some(IdleState::InUse)),
    ];
    let mut before = DeviceUse::default();
    for (step, (event, expected)) in steps.into_iter().enumerate() {
        let now = device_use(before, event);
        assert_eq!(
            idle_change(before, now),
            expected,
            "step {step}, after {event:?}"
        );
        before = now;
    }
}

#[test]
fn sleep_is_told_when_it_starts_and_when_it_ends() {
    let awake = DeviceUse::default();
    let asleep = device_use(awake, OsEvent::Slept);
    assert_eq!(sleep_change(awake, asleep), Some(SleepState::Asleep));
    assert_eq!(sleep_change(asleep, awake), Some(SleepState::Awake));
    assert_eq!(sleep_change(asleep, asleep), None);
    assert_eq!(
        sleep_change(awake, device_use(awake, OsEvent::ScreenLocked)),
        None
    );
}

#[test]
fn the_schedule_runs_from_its_start_until_its_end_on_its_days() {
    let schedule = weekdays();
    for (now, expected) in [
        (at(18, 8, 59), outside(at(18, 9, 0))),
        (at(18, 9, 0), inside(at(18, 18, 0), false)),
        (at(18, 17, 59), inside(at(18, 18, 0), false)),
        (at(18, 18, 0), outside(at(19, 9, 0))),
        (at(22, 18, 0), outside(at(25, 9, 0))),
        (at(23, 10, 0), outside(at(25, 9, 0))),
    ] {
        assert_eq!(state(&schedule, now), expected);
    }
}

#[test]
fn a_single_day_comes_again_a_week_later() {
    let mondays = Schedule {
        days: vec![Weekday::Mon],
        ..weekdays()
    };
    assert_eq!(state(&mondays, at(18, 18, 0)), outside(at(25, 9, 0)));
}

#[test]
fn a_schedule_that_is_off_or_has_no_day_never_starts() {
    let off = Schedule {
        enabled: false,
        ..weekdays()
    };
    let no_day = Schedule {
        days: vec![],
        ..weekdays()
    };
    assert_eq!(state(&off, at(18, 10, 0)), ScheduleState::Off);
    assert_eq!(
        state(&no_day, at(18, 10, 0)),
        ScheduleState::Outside { next_start: None }
    );
    for schedule in [off, no_day] {
        assert_eq!(
            schedule_change(&schedule, at(18, 8, 0), at(19, 10, 0), &seoul()),
            None
        );
        assert_eq!(next_boundary(&schedule, at(18, 8, 0), &seoul()), None);
    }
}

#[test]
fn a_clock_change_keeps_the_local_times_and_drops_the_hours_it_takes_away() {
    let new_york = TimeZone::posix("EST5EDT,M3.2.0,M11.1.0").unwrap();
    let time = |month, day, hour, minute| in_zone(&new_york, month, day, hour, minute);
    let sundays = Schedule {
        days: vec![Weekday::Sun],
        ..weekdays()
    };
    for (month, day) in [(3, 8), (11, 1)] {
        assert_eq!(
            schedule_state(&sundays, time(month, day, 0, 0), &new_york),
            outside(time(month, day, 9, 0))
        );
        assert_eq!(
            schedule_state(&sundays, time(month, day, 9, 0), &new_york),
            inside(time(month, day, 18, 0), false)
        );
    }

    let skipped = Schedule {
        start: TimeOfDay {
            hour: 2,
            minute: 30,
        },
        end: TimeOfDay { hour: 3, minute: 0 },
        ..sundays
    };
    assert_eq!(
        schedule_state(&skipped, time(3, 2, 12, 0), &new_york),
        outside(time(3, 15, 2, 30))
    );
}

#[test]
fn a_start_or_an_end_that_came_is_told() {
    let schedule = weekdays();
    let change = |looked_at, now| schedule_change(&schedule, looked_at, now, &seoul());
    assert_eq!(change(at(18, 8, 0), at(18, 8, 59)), None);
    assert_eq!(
        change(at(18, 8, 59), at(18, 9, 0)),
        Some(inside(at(18, 18, 0), true))
    );
    assert_eq!(change(at(18, 9, 0), at(18, 17, 59)), None);
    assert_eq!(
        change(at(18, 17, 59), at(18, 18, 0)),
        Some(outside(at(19, 9, 0)))
    );
}

#[test]
fn after_a_sleep_the_time_is_told_as_it_is_then() {
    let schedule = weekdays();
    let change = |looked_at, now| schedule_change(&schedule, looked_at, now, &seoul());
    assert_eq!(
        change(at(18, 17, 0), at(19, 10, 0)),
        Some(inside(at(19, 18, 0), true))
    );
    assert_eq!(
        change(at(18, 17, 0), at(19, 20, 0)),
        Some(outside(at(20, 9, 0)))
    );
}

#[test]
fn a_changed_schedule_is_news_when_it_says_something_else_of_the_time() {
    let reported = Some(inside(at(18, 18, 0), true));
    assert!(!is_news(reported, inside(at(18, 18, 0), false)));
    assert!(is_news(reported, inside(at(18, 19, 0), false)));
    assert!(is_news(reported, outside(at(19, 9, 0))));
    assert!(is_news(reported, ScheduleState::Off));
    assert!(is_news(None, ScheduleState::Off));
    assert!(!is_news(Some(ScheduleState::Off), ScheduleState::Off));
}

#[test]
fn the_next_boundary_is_the_first_start_or_end_after_a_time() {
    let schedule = weekdays();
    for (after, expected) in [
        (at(18, 8, 0), at(18, 9, 0)),
        (at(18, 9, 0), at(18, 18, 0)),
        (at(18, 18, 0), at(19, 9, 0)),
    ] {
        assert_eq!(next_boundary(&schedule, after, &seoul()), Some(expected));
    }
}
