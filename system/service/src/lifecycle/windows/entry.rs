use std::io;
use std::sync::Mutex;

use windows_service::service_dispatcher;

/// The service's name, which the installer registers.
pub(super) const SERVICE_NAME: &str = "FortiVPNManagerHelper";

type Serve = Box<dyn FnOnce() + Send>;

/// What `enter_service` hands to the service's start, which the service control manager calls with
/// no way to pass it.
static SERVICE_WORK: Mutex<Option<Serve>> = Mutex::new(None);

/// Runs `serve` as the Helper's service: the service control manager starts it on a thread of its
/// own, and this returns once it has returned.
pub(super) fn enter_service(serve: impl FnOnce() + Send + 'static) -> io::Result<()> {
    *SERVICE_WORK.lock().expect("no thread panicked with it") = Some(Box::new(serve));
    service_dispatcher::start(SERVICE_NAME, service_main).map_err(|error| match error {
        windows_service::Error::Winapi(error) => error,
        error => io::Error::other(error),
    })
}

/// The service's start. Its arguments are the ones a service start may add, which the Helper does
/// not use.
extern "system" fn service_main(_argument_count: u32, _arguments: *mut *mut u16) {
    let serve = SERVICE_WORK
        .lock()
        .expect("no thread panicked with it")
        .take()
        .expect("the service's work is handed over before the service starts");
    serve();
}
