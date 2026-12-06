use std::cell::Cell;
use std::ffi::c_void;
use std::io;
use std::ptr;

use widestring::U16CString;
use windows_sys::Win32::Foundation::ERROR_SUCCESS;
use windows_sys::Win32::System::Services::{
    CloseServiceHandle, NotifyServiceStatusChangeW, OpenSCManagerW, OpenServiceW,
    QueryServiceStatus, SC_HANDLE, SERVICE_NOTIFY_2W, SERVICE_NOTIFY_STATUS_CHANGE, SERVICE_STATUS,
    SERVICE_STATUS_PROCESS, StartServiceW,
};
use windows_sys::Win32::System::Threading::{INFINITE, SleepEx};

/// A connection to the service control manager of this PC, open while this value lives.
pub struct ServiceManager(SC_HANDLE);

// SAFETY: a handle of the service control manager is not bound to the thread that opened it.
unsafe impl Send for ServiceManager {}

impl ServiceManager {
    /// Connects to the service control manager of this PC with `access`, a mask of its access
    /// rights.
    ///
    /// # Errors
    ///
    /// Returns the error Windows gives when it does not connect.
    pub fn open(access: u32) -> io::Result<Self> {
        // SAFETY: no other PC and no database is named.
        let manager = unsafe { OpenSCManagerW(ptr::null(), ptr::null(), access) };
        if manager.is_null() {
            return Err(io::Error::last_os_error());
        }
        Ok(Self(manager))
    }

    /// Opens the service named `name`, up to its first NUL, with `access`, a mask of the service's
    /// access rights.
    ///
    /// # Errors
    ///
    /// Returns the error Windows gives when it does not open the service, as when there is no
    /// such service or the account may not have that access.
    pub fn open_service(&self, name: &str, access: u32) -> io::Result<Service> {
        let name = U16CString::from_str_truncate(name);
        // SAFETY: the manager's handle is live, and the name is a wide C string that lives
        // through the call.
        let service = unsafe { OpenServiceW(self.0, name.as_ptr(), access) };
        if service.is_null() {
            return Err(io::Error::last_os_error());
        }
        Ok(Service(service))
    }
}

impl Drop for ServiceManager {
    fn drop(&mut self) {
        // SAFETY: the handle is live and closed once.
        unsafe { CloseServiceHandle(self.0) };
    }
}

/// A service opened through the service control manager, open while this value lives.
pub struct Service(SC_HANDLE);

// SAFETY: a service's handle is not bound to the thread that opened it.
unsafe impl Send for Service {}

impl Service {
    /// The service's status now.
    ///
    /// # Errors
    ///
    /// Returns the error Windows gives when it does not say, as when the service was not opened
    /// with the right to query its status.
    pub fn query_service_status(&self) -> io::Result<SERVICE_STATUS> {
        let mut status = SERVICE_STATUS::default();
        // SAFETY: the handle is live, and the status is written to a variable that lives through
        // the call.
        if unsafe { QueryServiceStatus(self.0, &raw mut status) } == 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(status)
    }

    /// Asks the service control manager to start the service, with no arguments.
    ///
    /// # Errors
    ///
    /// Returns the error Windows gives when the service does not start, as when its process did
    /// not connect to the service control manager in time.
    pub fn start_service(&self) -> io::Result<()> {
        // SAFETY: the handle is live, and no arguments are given.
        if unsafe { StartServiceW(self.0, 0, ptr::null()) } == 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(())
    }

    /// Waits on this thread until the service's status is one of `notify_mask`, a mask of the
    /// `SERVICE_NOTIFY_` values, and gives the status then.
    ///
    /// # Errors
    ///
    /// Returns the error Windows gives when it does not register the wait or ends it without the
    /// status, as when the service is marked for deletion.
    pub fn notify_service_status_change(
        &self,
        notify_mask: u32,
    ) -> io::Result<SERVICE_STATUS_PROCESS> {
        let notified = Cell::new(false);
        let mut notify = SERVICE_NOTIFY_2W {
            dwVersion: SERVICE_NOTIFY_STATUS_CHANGE,
            pfnNotifyCallback: Some(status_notified),
            pContext: ptr::from_ref(&notified).cast_mut().cast::<c_void>(),
            ..SERVICE_NOTIFY_2W::default()
        };
        // SAFETY: the handle is live, and the notify buffer and the flag it points to live until
        // the callback ran, which this function waits for before it returns.
        let code = unsafe { NotifyServiceStatusChangeW(self.0, notify_mask, &raw mut notify) };
        if code != ERROR_SUCCESS {
            return Err(io::Error::from_raw_os_error(code.cast_signed()));
        }
        while !notified.get() {
            // SAFETY: an alertable sleep has no arguments to keep; it returns after the callbacks
            // queued to this thread ran.
            unsafe { SleepEx(INFINITE, 1) };
        }
        if notify.dwNotificationStatus != ERROR_SUCCESS {
            return Err(io::Error::from_raw_os_error(
                notify.dwNotificationStatus.cast_signed(),
            ));
        }
        Ok(notify.ServiceStatus)
    }
}

impl Drop for Service {
    fn drop(&mut self) {
        // SAFETY: the handle is live and closed once.
        unsafe { CloseServiceHandle(self.0) };
    }
}

/// Marks the wait of `notify_service_status_change` as notified. The system calls it on the
/// waiting thread, in its alertable sleep.
unsafe extern "system" fn status_notified(parameter: *const c_void) {
    // SAFETY: the parameter is the notify buffer that `notify_service_status_change` registered,
    // whose context is its flag; both live until this call.
    unsafe {
        let notify = parameter.cast::<SERVICE_NOTIFY_2W>();
        (*(*notify).pContext.cast::<Cell<bool>>()).set(true);
    }
}

#[cfg(test)]
mod tests;
