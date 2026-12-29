use windows_sys::Win32::System::SystemServices::{PowerMonitorDim, PowerMonitorOn};
use windows_sys::Win32::UI::WindowsAndMessaging::{PBT_APMRESUMESUSPEND, WTS_SESSION_LOGOFF};

use super::*;

#[test]
fn a_notice_tells_of_the_lock_the_displays_or_the_sleep() {
    let setting = |status: i32| WindowNotice::PowerSetting(status.cast_unsigned());
    for (notice, expected) in [
        (
            WindowNotice::Session(WTS_SESSION_LOCK),
            Some(OsEvent::ScreenLocked),
        ),
        (
            WindowNotice::Session(WTS_SESSION_UNLOCK),
            Some(OsEvent::ScreenUnlocked),
        ),
        (WindowNotice::Session(WTS_SESSION_LOGOFF), None),
        (setting(PowerMonitorOff), Some(OsEvent::DisplaysOff)),
        (setting(PowerMonitorOn), Some(OsEvent::DisplaysOn)),
        (setting(PowerMonitorDim), Some(OsEvent::DisplaysOn)),
        (WindowNotice::Power(PBT_APMSUSPEND), Some(OsEvent::Slept)),
        (
            WindowNotice::Power(PBT_APMRESUMEAUTOMATIC),
            Some(OsEvent::Woke),
        ),
        (WindowNotice::Power(PBT_APMRESUMESUSPEND), None),
    ] {
        assert_eq!(event(notice), expected, "{notice:?}");
    }
}
