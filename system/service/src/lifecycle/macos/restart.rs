/// Ends the Helper so that launchd starts it again, as it does after a crash.
pub(super) fn end_process_for_restart() -> ! {
    std::process::abort()
}
