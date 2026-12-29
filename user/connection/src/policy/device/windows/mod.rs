use std::io;
use std::sync::mpsc;
use std::thread::{self, JoinHandle};

use fvm_common_os_api::window::{MessageLoop, NoticeWindow, WindowNotice};
use windows_sys::Win32::System::SystemServices::{GUID_SESSION_DISPLAY_STATUS, PowerMonitorOff};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    PBT_APMRESUMEAUTOMATIC, PBT_APMSUSPEND, WTS_SESSION_LOCK, WTS_SESSION_UNLOCK,
};

use super::Device;
use crate::policy::{ConnectionPolicyManager, OsEvent};

const WINDOW_CLASS: &str = "FortiVPNManagerNotice";

/// Watches the use of the device: `notify` is called on a thread of its own, which holds a window
/// that is never shown, as Windows tells of the lock to windows alone.
pub struct Watch {
    message_loop: MessageLoop,
    thread: JoinHandle<()>,
}

impl Device for ConnectionPolicyManager {
    type Watch = Watch;

    fn start_watch(notify: impl Fn(OsEvent) + Send + Sync + 'static) -> io::Result<Watch> {
        let (started, start) = mpsc::channel();
        let thread = thread::spawn(move || {
            let (reply, window) = match open_window(notify) {
                Ok(window) => (Ok(MessageLoop::current()), Some(window)),
                Err(error) => (Err(error), None),
            };
            started
                .send(reply)
                .expect("the caller waits for the answer of the thread that watches");
            if let Some(window) = window {
                window.dispatch_messages();
            }
        });
        let message_loop = start
            .recv()
            .expect("the thread that watches answers before it ends")?;
        Ok(Watch {
            message_loop,
            thread,
        })
    }

    fn stop_watch(watch: Watch) {
        watch
            .message_loop
            .quit()
            .expect("the thread that watches dispatches messages");
        watch.thread.join().expect("the thread that watches ends");
    }
}

/// A window that calls `notify` for what Windows tells it of the use of the device.
fn open_window(notify: impl Fn(OsEvent) + 'static) -> io::Result<NoticeWindow> {
    let mut window = NoticeWindow::create(WINDOW_CLASS, move |notice| {
        if let Some(event) = event(notice) {
            notify(event);
        }
    })?;
    window.register_session_notification()?;
    window.register_suspend_resume_notification()?;
    window.register_power_setting_notification(&GUID_SESSION_DISPLAY_STATUS)?;
    Ok(window)
}

/// What `notice` tells of the use of the device; none when it tells nothing of it. A dimmed
/// display is on.
fn event(notice: WindowNotice) -> Option<OsEvent> {
    match notice {
        WindowNotice::Session(WTS_SESSION_LOCK) => Some(OsEvent::ScreenLocked),
        WindowNotice::Session(WTS_SESSION_UNLOCK) => Some(OsEvent::ScreenUnlocked),
        WindowNotice::Power(PBT_APMSUSPEND) => Some(OsEvent::Slept),
        WindowNotice::Power(PBT_APMRESUMEAUTOMATIC) => Some(OsEvent::Woke),
        WindowNotice::PowerSetting(status) if status == PowerMonitorOff.cast_unsigned() => {
            Some(OsEvent::DisplaysOff)
        }
        WindowNotice::PowerSetting(_) => Some(OsEvent::DisplaysOn),
        WindowNotice::Session(_) | WindowNotice::Power(_) => None,
    }
}

#[cfg(test)]
mod tests;
