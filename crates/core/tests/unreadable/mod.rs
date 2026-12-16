//! A file that can't be read for a while ([`Unreadable`]), for the tests of
//! what waits for the cloud.

use std::fs;
use std::path::PathBuf;

/// Another program has the file open and lets nobody read it, as a virus
/// scanner may for a moment; until this is dropped. Elsewhere than on
/// Windows a folder of the same name stands in for it: that can't be read
/// either. On Windows each read of it is tried again for 2 s before it fails
/// (`util::read_retrying`): keep the reads few.
pub struct Unreadable {
    #[cfg(windows)]
    _held: fs::File,
    #[cfg(not(windows))]
    file: PathBuf,
    #[cfg(not(windows))]
    content: Vec<u8>,
}

impl Unreadable {
    pub fn now(file: PathBuf) -> Unreadable {
        #[cfg(windows)]
        {
            use std::os::windows::fs::OpenOptionsExt;
            Unreadable { _held: fs::OpenOptions::new().read(true).share_mode(0).open(file).unwrap() }
        }
        #[cfg(not(windows))]
        {
            let content = fs::read(&file).unwrap();
            fs::remove_file(&file).unwrap();
            fs::create_dir(&file).unwrap();
            Unreadable { file, content }
        }
    }
}

#[cfg(not(windows))]
impl Drop for Unreadable {
    fn drop(&mut self) {
        let _ = fs::remove_dir(&self.file);
        let _ = fs::write(&self.file, &self.content);
    }
}
