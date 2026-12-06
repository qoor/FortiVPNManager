use windows_sys::Win32::Foundation::ERROR_SERVICE_DOES_NOT_EXIST;
use windows_sys::Win32::System::Services::{
    SC_MANAGER_CONNECT, SERVICE_NOTIFY_RUNNING, SERVICE_QUERY_STATUS, SERVICE_RUNNING,
};

use super::*;

/// A service of Windows that runs from the start of Windows to its end.
const ALWAYS_RUNNING: &str = "RpcSs";

fn always_running() -> Service {
    ServiceManager::open(SC_MANAGER_CONNECT)
        .unwrap()
        .open_service(ALWAYS_RUNNING, SERVICE_QUERY_STATUS)
        .unwrap()
}

#[test]
fn the_status_of_a_running_service_says_it_runs() {
    let status = always_running().query_service_status().unwrap();
    assert_eq!(status.dwCurrentState, SERVICE_RUNNING);
}

#[test]
fn a_service_that_is_not_there_cannot_be_opened() {
    let error = ServiceManager::open(SC_MANAGER_CONNECT)
        .unwrap()
        .open_service("FortiVPNManager Test Missing", SERVICE_QUERY_STATUS)
        .err()
        .unwrap();
    assert_eq!(
        error.raw_os_error(),
        Some(ERROR_SERVICE_DOES_NOT_EXIST.cast_signed())
    );
}

#[test]
fn the_wait_for_a_status_the_service_is_in_ends_with_that_status() {
    let status = always_running()
        .notify_service_status_change(SERVICE_NOTIFY_RUNNING)
        .unwrap();
    assert_eq!(status.dwCurrentState, SERVICE_RUNNING);
}
