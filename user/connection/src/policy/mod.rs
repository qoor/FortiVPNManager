mod device;
mod rules;

use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::{Mutex, MutexGuard};
use std::time::SystemTime;

use fvm_common_base::protocol::LogLevel;
use fvm_user_log::LogManager;
use fvm_user_protocol::service::{ScheduleState, ServiceClient, ServiceMessage};
use fvm_user_protocol::ui::{Schedule, Settings};
use jiff::tz::TimeZone;

use self::device::Device;
use self::rules::DeviceUse;

/// One piece of work for the connection policy manager.
pub enum PolicyWork {
    SettingsChanged(Box<Settings>),
    /// Something the OS told of.
    Os(OsEvent),
    Stop,
}

/// What the OS told of.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum OsEvent {
    ScreenLocked,
    ScreenUnlocked,
    DisplaysOff,
    DisplaysOn,
    Slept,
    Woke,
}

/// The facts a connection is judged by that come from time and use: the schedule and idleness.
pub struct ConnectionPolicyManager {
    service: ServiceClient,
    queue: Sender<PolicyWork>,
    work: Mutex<Receiver<PolicyWork>>,
    state: Mutex<State>,
}

/// What the manager keeps from one piece of work to the next.
struct State {
    /// The schedule, once the settings came.
    schedule: Option<FollowedSchedule>,
    device: DeviceUse,
    /// The OS watch on the use of the device, while it is watched.
    watch: Option<<ConnectionPolicyManager as Device>::Watch>,
}

struct FollowedSchedule {
    schedule: Schedule,
    /// Up to when the starts and ends that came were taken in.
    looked_at: SystemTime,
    reported: ScheduleState,
}

impl ConnectionPolicyManager {
    /// Creates the manager with the client it tells the main service through.
    #[must_use]
    pub fn new(service: ServiceClient) -> Self {
        let (queue, work) = mpsc::channel();
        Self {
            service,
            queue,
            work: Mutex::new(work),
            state: Mutex::new(State {
                schedule: None,
                device: DeviceUse::default(),
                watch: None,
            }),
        }
    }

    /// Makes what the manager needs before it can run: has the OS tell of the use of the device.
    /// When it cannot, that is recorded as an error, and the user is never taken as away.
    pub fn init(&self) {
        let queue = self.queue.clone();
        let watch = Self::start_watch(move |event| {
            let _ = queue.send(PolicyWork::Os(event));
        });
        match watch {
            Ok(watch) => self.state().watch = Some(watch),
            Err(error) => LogManager::record_app(
                None,
                LogLevel::Error,
                &format!("the use of the device cannot be watched: {error}"),
            ),
        }
    }

    /// Takes the manager's work one at a time, and follows the time, until it is told to stop.
    pub fn run(&self) {
        loop {
            match self.next_work() {
                Some(PolicyWork::SettingsChanged(settings)) => self.apply_settings(&settings),
                Some(PolicyWork::Os(event)) => self.follow_os_event(event),
                Some(PolicyWork::Stop) => break,
                None => self.report_schedule(&mut self.state()),
            }
        }
        let watch = self.state().watch.take();
        if let Some(watch) = watch {
            Self::stop_watch(watch);
        }
    }

    /// Puts one piece of work into the manager's queue.
    ///
    /// # Panics
    ///
    /// Panics if the other end of the queue is gone, which the manager holds.
    pub fn push(&self, work: PolicyWork) {
        self.queue
            .send(work)
            .expect("the manager holds the other end of its queue");
    }

    /// Waits for the next work, or for the schedule's next start or end; None when that comes
    /// first.
    fn next_work(&self) -> Option<PolicyWork> {
        let next_boundary = self.state().schedule.as_ref().and_then(|followed| {
            rules::next_boundary(&followed.schedule, followed.looked_at, &TimeZone::system())
        });
        let work = self.work.lock().expect("no thread panicked with it");
        let Some(next_boundary) = next_boundary else {
            return Some(
                work.recv()
                    .expect("the manager holds the other end of its queue"),
            );
        };
        let wait = next_boundary
            .duration_since(SystemTime::now())
            .unwrap_or_default();
        match work.recv_timeout(wait) {
            Ok(work) => Some(work),
            Err(RecvTimeoutError::Timeout) => None,
            Err(RecvTimeoutError::Disconnected) => {
                panic!("the manager holds the other end of its queue")
            }
        }
    }

    /// Takes in the schedule when it changed, and reports what the change makes of the time.
    fn apply_settings(&self, settings: &Settings) {
        let schedule = &settings.connection.schedule;
        let mut state = self.state();
        if state
            .schedule
            .as_ref()
            .is_some_and(|followed| followed.schedule == *schedule)
        {
            return;
        }
        let now = SystemTime::now();
        let seen = rules::schedule_state(schedule, now, &TimeZone::system());
        let reported = state.schedule.as_ref().map(|followed| followed.reported);
        if rules::is_news(reported, seen) {
            self.service
                .push(ServiceMessage::ScheduleStateChanged(seen));
        }
        state.schedule = Some(FollowedSchedule {
            schedule: schedule.clone(),
            looked_at: now,
            reported: seen,
        });
    }

    /// Takes in what the OS told of the use of the device, and reports what changed with it and with
    /// the time.
    fn follow_os_event(&self, event: OsEvent) {
        let mut state = self.state();
        let before = state.device;
        state.device = rules::device_use(before, event);
        self.report_schedule(&mut state);
        if let Some(idle) = rules::idle_change(before, state.device) {
            self.service.push(ServiceMessage::IdleStateChanged(idle));
        }
        if let Some(sleep) = rules::sleep_change(before, state.device) {
            self.service.push(ServiceMessage::SleepStateChanged(sleep));
        }
    }

    /// Reports the schedule's state when a start or an end came since it was last looked at.
    fn report_schedule(&self, state: &mut State) {
        let Some(followed) = &mut state.schedule else {
            return;
        };
        let now = SystemTime::now();
        let change = rules::schedule_change(
            &followed.schedule,
            followed.looked_at,
            now,
            &TimeZone::system(),
        );
        if let Some(seen) = change {
            self.service
                .push(ServiceMessage::ScheduleStateChanged(seen));
            followed.reported = seen;
        }
        followed.looked_at = now;
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().expect("no thread panicked with it")
    }
}
