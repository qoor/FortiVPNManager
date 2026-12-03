mod folder;
mod installation;
mod source;

use std::fs::File;
use std::io;
use std::path::{Path, PathBuf};

use super::Installer;
use crate::update::UpdateManager;

impl Installer for UpdateManager {
    type Installation = installation::Installation;

    const INSTALLER_EXTENSION: &'static str = installation::INSTALLER_EXTENSION;

    fn update_folder() -> PathBuf {
        folder::update_folder()
    }

    fn make_update_folder(folder: &Path) -> io::Result<()> {
        folder::make_update_folder(folder)
    }

    fn make_prepared_folder(folder: &Path) -> io::Result<()> {
        folder::make_prepared_folder(folder)
    }

    fn open_source(path: &Path) -> io::Result<File> {
        source::open_source(path)
    }

    fn start_installer(
        installer: &Path,
        records: &Path,
        install: u64,
    ) -> io::Result<Self::Installation> {
        installation::start_installer(installer, records, install)
    }

    fn installer_process(installation: &Self::Installation) -> Option<u32> {
        Some(installation::installer_process(installation))
    }

    fn wait_for_installation(installation: Self::Installation) -> io::Result<Option<i32>> {
        installation::wait_for_installation(installation)
    }
}
