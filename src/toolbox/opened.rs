// A file that is open for reading, with a place of its own in it, and as long as it was when it was opened: what is added to it
// meanwhile is not there, and another file that takes its name is not looked at. What was cut off it ends the reading there.
// The process that reads files (apart.rs) was given one that is open already, and opens nothing by its place.
// And the two ways to open a file whose place was allowed to a chat: what was opened is asked where it lies, since a folder on the way
// can have become a link after the place was looked at.
use crate::util::*;
use std::fs::File;
use std::io::{Error, ErrorKind, Read, Result, Seek, SeekFrom};
use std::os::windows::fs::{FileExt, OpenOptionsExt};
use std::os::windows::io::AsRawHandle;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

#[derive(Clone)]
pub struct Opened {
    f: Arc<File>,
    at: u64,
    pub len: u64,
    #[cfg(test)]
    pub odd: Odd,
}
/// a file as none should be, for the tests of the process that reads them
#[cfg(test)]
#[derive(Clone, Copy, Default)]
pub enum Odd {
    #[default]
    No,
    /// it begins again whenever it ends
    Endless,
    /// it cannot be read from here on
    Broken(u64),
}
impl Opened {
    pub fn new(f: File) -> Result<Opened> {
        let len = f.metadata()?.len();
        Ok(Opened { f: Arc::new(f), at: 0, len, #[cfg(test)] odd: Odd::No })
    }
    fn piece(&self, b: &mut [u8]) -> Result<usize> {
        #[cfg(test)]
        match self.odd {
            Odd::Endless => {
                let long = self.f.metadata()?.len();
                let n = (b.len() as u64).min(long - self.at % long) as usize;
                return self.f.seek_read(&mut b[..n], self.at % long);
            }
            Odd::Broken(n) if self.at + b.len() as u64 > n => return Err(ErrorKind::Other.into()),
            _ => {}
        }
        self.f.seek_read(b, self.at)
    }
}
impl Read for Opened {
    fn read(&mut self, b: &mut [u8]) -> Result<usize> {
        let room = self.len.saturating_sub(self.at).min(b.len() as u64) as usize;
        let n = if room == 0 { 0 } else { self.piece(&mut b[..room])? };
        self.at += n as u64;
        Ok(n)
    }
}
impl Seek for Opened {
    fn seek(&mut self, to: SeekFrom) -> Result<u64> {
        let at = match to {
            SeekFrom::Start(n) => Some(n),
            SeekFrom::End(n) => self.len.checked_add_signed(n),
            SeekFrom::Current(n) => self.at.checked_add_signed(n),
        };
        self.at = at.ok_or(Error::from(ErrorKind::InvalidInput))?;
        Ok(self.at)
    }
}

/// where an open file really lies, asked of the file itself
fn place(f: &File) -> Result<PathBuf> {
    use windows_sys::Win32::Storage::FileSystem::GetFinalPathNameByHandleW;
    let mut b = vec![0u16; 1024];
    loop {
        // SAFETY: the handle is open as long as `f` is, and the length is that of the buffer
        let n = unsafe { GetFinalPathNameByHandleW(f.as_raw_handle(), b.as_mut_ptr(), b.len() as u32, 0) } as usize;
        match n {
            0 => return Err(Error::last_os_error()),
            n if n < b.len() => return Ok(short_form(PathBuf::from(String::from_utf16_lossy(&b[..n])))),
            n => b.resize(n + 1, 0),
        }
    }
}
fn at(f: File, p: &Path) -> Result<File> {
    if same_path(&place(&f)?, p) { Ok(f) } else { Err(Error::new(ErrorKind::PermissionDenied, "its place leads somewhere else now")) }
}
/// opens a file that was allowed to a chat, by its place as it really is
pub fn the(p: &Path) -> Result<File> {
    at(File::open(p)?, p)
}
pub fn bytes(p: &Path) -> Result<Vec<u8>> {
    let mut b = vec![];
    the(p)?.read_to_end(&mut b)?;
    Ok(b)
}
/// the same, and as long as it is open its place stays what it is: the file cannot be renamed or deleted, nor a folder on the way. So
/// a program that is given the place (Python, the speech recognition) gets this file too
pub fn held(p: &Path) -> Result<File> {
    const READ_AND_WRITE: u32 = 3;
    at(File::options().read(true).share_mode(READ_AND_WRITE).open(p)?, p)
}

static GIVEN: Mutex<Option<Opened>> = Mutex::new(None);
/// the file this process was given; None: it opens files by their place, as every other one
pub fn given() -> Option<Opened> {
    GIVEN.lock().unwrap_or_else(|e| e.into_inner()).clone()
}
pub fn hold(f: Option<Opened>) {
    *GIVEN.lock().unwrap_or_else(|e| e.into_inner()) = f;
}
pub fn open(p: &Path) -> Result<Opened> {
    given().map_or_else(|| Opened::new(File::open(p)?), Ok)
}
