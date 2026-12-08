use std::sync::mpsc::Sender;

use notify::{Event, RecommendedWatcher, RecursiveMode, Watcher};

use super::ConfigWork;
use super::rules::{self, WatchTargets};

/// Starts the OS's watch on the folders of `targets`, each without its subfolders. A notice that
/// matters for `targets`, and a notice of an error, put `ConfigWork::FileChanged` into `queue`. The
/// watch lasts as long as the watcher.
///
/// # Errors
///
/// Returns the error when the watcher cannot be made or a folder cannot be watched.
pub(super) fn start(
    targets: &WatchTargets,
    queue: Sender<ConfigWork>,
) -> notify::Result<RecommendedWatcher> {
    let kept = targets.clone();
    let mut watcher = notify::recommended_watcher(move |notice: notify::Result<Event>| {
        let matters = match notice {
            Ok(event) => event.need_rescan() || rules::notice_matters(&event.paths, &kept),
            Err(_) => true,
        };
        if matters {
            let _ = queue.send(ConfigWork::FileChanged);
        }
    })?;
    for folder in &targets.folders {
        watcher.watch(folder, RecursiveMode::NonRecursive)?;
    }
    Ok(watcher)
}
