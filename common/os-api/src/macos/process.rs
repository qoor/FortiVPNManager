/// Ends the Helper so that launchd starts it again, as it does after a crash.
pub fn end_for_restart() -> ! {
    std::process::abort()
}
