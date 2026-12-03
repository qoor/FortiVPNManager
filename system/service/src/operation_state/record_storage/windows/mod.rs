mod folder;

use std::io;
use std::path::{Path, PathBuf};

use super::RecordStorage;
use crate::operation_state::OperationStateManager;

impl RecordStorage for OperationStateManager {
    fn record_folder() -> PathBuf {
        folder::record_folder()
    }

    fn make_record_folder(folder: &Path) -> io::Result<()> {
        folder::make_record_folder(folder)
    }
}
