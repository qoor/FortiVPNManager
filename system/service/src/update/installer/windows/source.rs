use std::fs::File;
use std::io;
use std::path::Path;

/// Opens a file an app named, for reading.
pub(super) fn open_source(path: &Path) -> io::Result<File> {
    File::open(path)
}
