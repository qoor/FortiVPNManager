mod file;

use std::fs::File;
use std::io;
use std::path::Path;

use super::Storage;
use crate::log::LogFolder;

impl Storage for LogFolder {
    fn open_log_file(path: &Path, private: bool) -> io::Result<File> {
        file::open_log_file(path, private)
    }
}
