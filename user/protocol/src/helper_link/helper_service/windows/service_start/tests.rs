use windows_sys::Win32::Foundation::ERROR_SERVICE_LOGON_FAILED;

use super::*;

fn refused(code: u32) -> io::Result<()> {
    Err(io::Error::from_raw_os_error(code.cast_signed()))
}

#[test]
fn a_running_service_is_done_whether_or_not_it_was_asked_to_start() {
    assert_eq!(after_status(SERVICE_RUNNING, false), Step::Done);
    assert_eq!(after_status(SERVICE_RUNNING, true), Step::Done);
}

#[test]
fn a_stopped_service_is_asked_to_start() {
    assert_eq!(after_status(SERVICE_STOPPED, false), Step::Start);
}

#[test]
fn a_service_that_stopped_after_it_was_asked_to_start_failed() {
    assert_eq!(
        after_status(SERVICE_STOPPED, true),
        Step::Fail(HelperServiceFailure::StoppedWhileStarting)
    );
}

#[test]
fn a_service_on_its_way_to_run_or_stop_is_waited_for() {
    for start_asked in [false, true] {
        assert_eq!(after_status(SERVICE_START_PENDING, start_asked), Step::Wait);
        assert_eq!(after_status(SERVICE_STOP_PENDING, start_asked), Step::Wait);
    }
}

#[test]
fn a_start_that_was_taken_or_that_finds_the_service_running_is_waited_for() {
    assert_eq!(after_start(&Ok(())), Step::Wait);
    assert_eq!(
        after_start(&refused(ERROR_SERVICE_ALREADY_RUNNING)),
        Step::Wait
    );
}

#[test]
fn a_start_not_taken_in_time_is_asked_for_again() {
    assert_eq!(
        after_start(&refused(ERROR_SERVICE_REQUEST_TIMEOUT)),
        Step::StartAgain
    );
}

#[test]
fn a_refused_start_fails_with_its_reason() {
    for (code, reason) in [
        (ERROR_SERVICE_DISABLED, HelperServiceFailure::Disabled),
        (
            ERROR_SERVICE_DOES_NOT_EXIST,
            HelperServiceFailure::NotInstalled,
        ),
        (
            ERROR_SERVICE_MARKED_FOR_DELETE,
            HelperServiceFailure::NotInstalled,
        ),
        (ERROR_ACCESS_DENIED, HelperServiceFailure::NoPermission),
        (
            ERROR_SERVICE_LOGON_FAILED,
            HelperServiceFailure::Os(ERROR_SERVICE_LOGON_FAILED.cast_signed()),
        ),
    ] {
        assert_eq!(after_start(&refused(code)), Step::Fail(reason));
    }
}
