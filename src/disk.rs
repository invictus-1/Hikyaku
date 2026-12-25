//! Reading and writing the drive itself, past Windows' file cache.
//!
//! Handles are opened unbuffered and overlapped. That lets several threads work
//! on one file through one handle, and it makes a read after a write come from
//! the drive instead of from memory.
use super::*;
use std::{
    alloc::{Layout, alloc_zeroed, dealloc},
    ops::{Deref, DerefMut},
    os::windows::fs::FileTypeExt,
};
use windows_sys::Win32::{
    Foundation::{CloseHandle, HANDLE},
    System::{
        IO::{GetOverlappedResult, OVERLAPPED},
        Threading::CreateEventW,
    },
};

const ERROR_HANDLE_EOF: i32 = 38;
const ERROR_IO_PENDING: i32 = 997;
const GENERIC_READ: u32 = 0x8000_0000;
const GENERIC_WRITE: u32 = 0x4000_0000;
/// Lengths and offsets of unbuffered transfers are multiples of this.
pub(super) const UNIT: usize = 4096;
pub(super) fn round_up(n: u64) -> u64 {
    n.div_ceil(UNIT as u64) * UNIT as u64
}

/// Page-aligned memory, as unbuffered transfers need it.
pub(super) struct Block {
    at: *mut u8,
    layout: Layout,
}
// SAFETY: a Block owns its memory. Access follows the usual borrowing rules.
unsafe impl Send for Block {}
unsafe impl Sync for Block {}
impl Block {
    pub fn new(len: usize) -> io::Result<Self> {
        let layout = Layout::from_size_align(round_up(len.max(1) as u64) as usize, UNIT)
            .map_err(|_| issue("Invalid block size"))?;
        // SAFETY: the layout is never empty.
        let at = unsafe { alloc_zeroed(layout) };
        if at.is_null() {
            return Err(issue("There isn't enough free memory for this transfer"));
        }
        Ok(Self { at, layout })
    }
}
impl Deref for Block {
    type Target = [u8];
    fn deref(&self) -> &[u8] {
        // SAFETY: `at` is valid and initialized for the whole layout.
        unsafe { std::slice::from_raw_parts(self.at, self.layout.size()) }
    }
}
impl DerefMut for Block {
    fn deref_mut(&mut self) -> &mut [u8] {
        // SAFETY: as above, and `self` is borrowed exclusively.
        unsafe { std::slice::from_raw_parts_mut(self.at, self.layout.size()) }
    }
}
impl Drop for Block {
    fn drop(&mut self) {
        // SAFETY: allocated in `new` with this very layout.
        unsafe { dealloc(self.at, self.layout) }
    }
}

/// One thread's place in line at the drive.
pub(super) struct Lane(HANDLE, Arc<Gauge>);
// SAFETY: an event handle can be used from any thread.
unsafe impl Send for Lane {}
impl Lane {
    pub fn new(gauge: &Arc<Gauge>) -> io::Result<Self> {
        // SAFETY: plain creation of an unnamed manual-reset event.
        let event = unsafe { CreateEventW(std::ptr::null(), 1, 0, std::ptr::null()) };
        if event.is_null() {
            return Err(io::Error::last_os_error());
        }
        Ok(Self(event, gauge.clone()))
    }
}
impl Drop for Lane {
    fn drop(&mut self) {
        // SAFETY: owned handle, closed once.
        unsafe { CloseHandle(self.0) };
    }
}

/// An open file for positioned, unbuffered transfers.
pub(super) struct Direct(pub File);
impl Direct {
    fn open_with(path: &Path, options: &mut OpenOptions, flags: u32) -> io::Result<Self> {
        let flags = flags | FILE_FLAG_OVERLAPPED;
        match options
            .custom_flags(flags | FILE_FLAG_NO_BUFFERING)
            .open(path)
        {
            // A few file systems and redirectors refuse unbuffered access.
            Err(e) if e.raw_os_error() == Some(87) => options
                .custom_flags(flags | FILE_FLAG_WRITE_THROUGH)
                .open(path),
            other => other,
        }
        .map(Self)
    }
    /// Opens a source. Nobody can write to it or remove it while it is open.
    pub fn source(path: &Path, delete: bool) -> io::Result<Self> {
        let file = Self::open_with(
            path,
            OpenOptions::new()
                .access_mode(GENERIC_READ | if delete { DELETE } else { 0 })
                .share_mode(FILE_SHARE_READ),
            FILE_FLAG_OPEN_REPARSE_POINT,
        )?;
        file.regular()?;
        Ok(file)
    }
    /// A named stream belongs to a file that is already open with DELETE access.
    pub fn stream(path: &Path) -> io::Result<Self> {
        Self::open_with(
            path,
            OpenOptions::new()
                .access_mode(GENERIC_READ)
                .share_mode(FILE_SHARE_READ | FILE_SHARE_DELETE),
            FILE_FLAG_OPEN_REPARSE_POINT,
        )
    }
    pub fn create(path: &Path, stream: bool) -> io::Result<Self> {
        Self::open_with(
            path,
            OpenOptions::new()
                .access_mode(GENERIC_READ | GENERIC_WRITE | if stream { 0 } else { DELETE })
                .write(true)
                .share_mode(FILE_SHARE_READ | if stream { FILE_SHARE_DELETE } else { 0 })
                .create_new(true),
            0,
        )
    }
    /// Continues an unfinished copy of ours.
    pub fn reopen(path: &Path) -> io::Result<Self> {
        let file = Self::open_with(
            path,
            OpenOptions::new()
                .access_mode(GENERIC_READ | GENERIC_WRITE | DELETE)
                .write(true)
                .share_mode(FILE_SHARE_READ),
            FILE_FLAG_OPEN_REPARSE_POINT,
        )?;
        file.regular()?;
        Ok(file)
    }
    fn regular(&self) -> io::Result<()> {
        let m = self.0.metadata()?;
        plain(&m)?;
        if !m.is_file() || m.file_type().is_symlink_file() {
            return Err(issue("This isn't an ordinary file"));
        }
        Ok(())
    }
    fn transfer(
        &self,
        lane: &Lane,
        write: bool,
        at: *mut u8,
        len: usize,
        offset: u64,
    ) -> io::Result<usize> {
        let mut ov = OVERLAPPED {
            hEvent: lane.0,
            ..Default::default()
        };
        ov.Anonymous.Anonymous.Offset = offset as u32;
        ov.Anonymous.Anonymous.OffsetHigh = (offset >> 32) as u32;
        let handle = self.0.as_raw_handle();
        let mut moved = 0u32;
        // SAFETY: `at` is valid for `len` bytes. Neither it nor `ov` is given up
        // before the transfer ended, because GetOverlappedResult waits for it.
        unsafe {
            let started = if write {
                WriteFile(handle, at, len as u32, std::ptr::null_mut(), &mut ov)
            } else {
                ReadFile(handle, at, len as u32, std::ptr::null_mut(), &mut ov)
            };
            if started == 0 {
                let e = io::Error::last_os_error();
                match e.raw_os_error() {
                    Some(ERROR_IO_PENDING) => (),
                    Some(ERROR_HANDLE_EOF) if !write => return Ok(0),
                    _ => return Err(e),
                }
            }
            if GetOverlappedResult(handle, &ov, &mut moved, 1) == 0 {
                let e = io::Error::last_os_error();
                return match e.raw_os_error() {
                    Some(ERROR_HANDLE_EOF) if !write => Ok(0),
                    _ => Err(e),
                };
            }
        }
        Ok(moved as usize)
    }
    /// Fills `buf[..len]` from `offset`. Every byte must be there.
    pub fn read(&self, lane: &Lane, buf: &mut [u8], offset: u64, len: usize) -> io::Result<()> {
        let whole = round_up(len as u64) as usize;
        assert!(whole <= buf.len() && offset.is_multiple_of(UNIT as u64));
        let mut have = 0;
        while have < len {
            let n = lane.1.ask(|| {
                self.transfer(
                    lane,
                    false,
                    buf[have..].as_mut_ptr(),
                    whole - have,
                    offset + have as u64,
                )
            })?;
            have += n;
            if have < len && (n == 0 || !have.is_multiple_of(UNIT)) {
                return Err(issue(
                    "The file ended early. It may have changed, or its drive may be failing",
                ));
            }
        }
        Ok(())
    }
    /// Writes `buf[..len]`, filled up with zeros to a whole unit. The caller
    /// sets the file's true length afterwards.
    pub fn write(&self, lane: &Lane, buf: &mut [u8], offset: u64, len: usize) -> io::Result<()> {
        let whole = round_up(len as u64) as usize;
        assert!(whole <= buf.len() && offset.is_multiple_of(UNIT as u64));
        buf[len..whole].fill(0);
        let mut done = 0;
        while done < whole {
            let n = lane.1.ask(|| {
                self.transfer(
                    lane,
                    true,
                    buf[done..].as_mut_ptr(),
                    whole - done,
                    offset + done as u64,
                )
            })?;
            if n == 0 || !n.is_multiple_of(UNIT) {
                return Err(issue("The drive stopped taking data"));
            }
            done += n;
        }
        Ok(())
    }
}

fn set<T>(file: &File, class: FILE_INFO_BY_HANDLE_CLASS, value: &T) -> io::Result<()> {
    // SAFETY: `value` is a live, correctly sized structure for its class.
    let ok = unsafe {
        SetFileInformationByHandle(
            file.as_raw_handle(),
            class,
            std::ptr::from_ref(value).cast(),
            size_of::<T>() as u32,
        )
    };
    if ok == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}
pub(super) fn get<T: Default>(file: &File, class: FILE_INFO_BY_HANDLE_CLASS) -> io::Result<T> {
    let mut value = T::default();
    // SAFETY: as in `set`. All these structures accept any bit pattern.
    let ok = unsafe {
        GetFileInformationByHandleEx(
            file.as_raw_handle(),
            class,
            std::ptr::from_mut(&mut value).cast(),
            size_of::<T>() as u32,
        )
    };
    if ok == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(value)
}

/// Dates and attributes. A date of 0 means the source has none.
#[derive(Clone, Copy, Serialize, Deserialize, Default, Debug)]
pub(super) struct Basic {
    pub created: i64,
    pub modified: i64,
    pub attributes: u32,
}
// "Archive" isn't among them: Windows sets it on every new file, for backups.
const KEPT_ATTRIBUTES: u32 = FILE_ATTRIBUTE_READONLY
    | FILE_ATTRIBUTE_HIDDEN
    | FILE_ATTRIBUTE_SYSTEM
    | FILE_ATTRIBUTE_NOT_CONTENT_INDEXED;
impl Basic {
    pub fn of(m: &fs::Metadata) -> Self {
        Self {
            created: m.creation_time() as i64,
            modified: m.last_write_time() as i64,
            attributes: m.file_attributes() & KEPT_ATTRIBUTES,
        }
    }
    pub fn apply(&self, file: &File) -> io::Result<()> {
        // 0 leaves a value as it is. Attributes of 0 would, too.
        set(
            file,
            FileBasicInfo,
            &FILE_BASIC_INFO {
                CreationTime: self.created.max(0),
                LastWriteTime: self.modified.max(0),
                FileAttributes: match self.attributes {
                    0 => FILE_ATTRIBUTE_NORMAL,
                    a => a,
                },
                ..Default::default()
            },
        )
    }
    /// Folders: their own handle, and only what Explorer would keep.
    pub fn apply_folder(&self, path: &Path) -> io::Result<()> {
        let f = OpenOptions::new()
            .access_mode(FILE_WRITE_ATTRIBUTES | FILE_READ_ATTRIBUTES)
            .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE)
            .custom_flags(FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT)
            .open(path)?;
        plain(&f.metadata()?)?;
        self.apply(&f)
    }
}

/// Removes the very file this handle belongs to, whatever its name is by now.
pub(super) fn remove(file: &File) -> io::Result<()> {
    // A read-only file can't be removed.
    let _ = set(
        file,
        FileBasicInfo,
        &FILE_BASIC_INFO {
            FileAttributes: FILE_ATTRIBUTE_NORMAL,
            ..Default::default()
        },
    );
    set(
        file,
        FileDispositionInfo,
        &FILE_DISPOSITION_INFO { DeleteFile: true },
    )
}

/// What tells one file from another that took its name.
#[derive(Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Debug)]
pub(super) struct Identity {
    pub volume: u64,
    /// Missing where the file system gives no usable number.
    pub file: Option<u128>,
    pub links: u32,
}
impl Identity {
    pub fn of(file: &File) -> io::Result<Self> {
        let mut info = BY_HANDLE_FILE_INFORMATION::default();
        // SAFETY: the handle is open and the structure is ours.
        if unsafe { GetFileInformationByHandle(file.as_raw_handle(), &mut info) } == 0 {
            return Err(io::Error::last_os_error());
        }
        let short = ((info.nFileIndexHigh as u64) << 32) | info.nFileIndexLow as u64;
        let id = get::<FILE_ID_INFO>(file, FileIdInfo)
            .map_or(short as u128, |v| u128::from_le_bytes(v.FileId.Identifier));
        Ok(Self {
            // The short serial is what every way of asking agrees on.
            volume: info.dwVolumeSerialNumber as u64,
            file: (id != 0 && id != u128::MAX && short != u64::MAX).then_some(id),
            links: info.nNumberOfLinks,
        })
    }
    pub fn same_file(&self, other: &Self) -> bool {
        self.volume == other.volume && self.file == other.file
    }
}

/// A file as it was at one moment.
#[derive(Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Debug)]
pub(super) struct Version {
    pub id: Identity,
    pub size: u64,
    pub modified: i64,
    /// Moves with every change to the content or the properties.
    pub changed: i64,
}
impl Version {
    pub fn of(file: &File) -> io::Result<Self> {
        let basic = get::<FILE_BASIC_INFO>(file, FileBasicInfo)?;
        Ok(Self {
            id: Identity::of(file)?,
            size: file.metadata()?.len(),
            modified: basic.LastWriteTime,
            changed: basic.ChangeTime,
        })
    }
}

/// Names and sizes of a file's extra data streams.
pub(super) fn streams_of(file: &File) -> io::Result<Vec<(String, u64)>> {
    let mut size = 1 << 10;
    loop {
        let mut buf = vec![0u64; size / 8];
        // SAFETY: the buffer is 8-byte aligned and its size is passed along.
        let ok = unsafe {
            GetFileInformationByHandleEx(
                file.as_raw_handle(),
                FileStreamInfo,
                buf.as_mut_ptr().cast(),
                size as u32,
            )
        };
        if ok == 0 {
            let e = io::Error::last_os_error();
            match e.raw_os_error() {
                Some(234 | 122) if size < 1 << 22 => {
                    size *= 8;
                    continue;
                }
                // No streams, or a file system that has none.
                Some(1 | ERROR_HANDLE_EOF | 50 | 87) => return Ok(vec![]),
                _ => return Err(e),
            }
        }
        let bytes = buf.iter().flat_map(|v| v.to_ne_bytes()).collect::<Vec<_>>();
        return parse_streams(&bytes);
    }
}
fn parse_streams(bytes: &[u8]) -> io::Result<Vec<(String, u64)>> {
    let bad = || issue("Windows gave an unreadable list of extra data");
    let field = |at: usize, n: usize| bytes.get(at..at.checked_add(n)?);
    let int = |at: usize| Some(u32::from_ne_bytes(field(at, 4)?.try_into().ok()?) as usize);
    let mut list = vec![];
    let mut at = 0;
    loop {
        let next = int(at).ok_or_else(bad)?;
        let len = int(at + 4).ok_or_else(bad)?;
        let size = field(at + 8, 8).ok_or_else(bad)?;
        let name = field(at + 24, len).ok_or_else(bad)?;
        let name = name
            .as_chunks()
            .0
            .iter()
            .map(|c| u16::from_ne_bytes(*c))
            .collect::<Vec<_>>();
        let name = String::from_utf16(&name).map_err(|_| bad())?;
        if !name.is_empty() && name != "::$DATA" {
            // ":name:$DATA". Other kinds aren't data.
            if !name.starts_with(':') || !name.ends_with(":$DATA") {
                return Err(bad());
            }
            let size = u64::from_ne_bytes(size.try_into().map_err(|_| bad())?);
            list.push((name, size));
        }
        if next == 0 {
            return Ok(list);
        }
        if next < 24 {
            return Err(bad());
        }
        at += next;
    }
}
pub(super) fn stream_path(path: &Path, name: &str) -> PathBuf {
    let mut s = path.as_os_str().to_owned();
    s.push(name);
    s.into()
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Format {
    Ntfs,
    ExFat,
    Fat,
    Other,
}
/// What the drive behind a folder can and can't do.
#[derive(Clone, Debug)]
pub(super) struct Volume {
    pub serial: u64,
    pub format: Format,
    pub streams: bool,
    pub kind: i32,
    pub free: Option<u64>,
    mount: Vec<u16>,
}
impl Volume {
    pub fn of(folder: &Path) -> io::Result<Self> {
        let path = wide(folder);
        let mut root = vec![0u16; 32768];
        let (mut serial, mut longest, mut flags) = (0u32, 0u32, 0u32);
        let mut name = [0u16; 64];
        // SAFETY: every buffer is passed with its own length.
        unsafe {
            if GetVolumePathNameW(path.as_ptr(), root.as_mut_ptr(), root.len() as u32) == 0
                || GetVolumeInformationW(
                    root.as_ptr(),
                    std::ptr::null_mut(),
                    0,
                    &mut serial,
                    &mut longest,
                    &mut flags,
                    name.as_mut_ptr(),
                    name.len() as u32,
                ) == 0
            {
                return Err(io::Error::last_os_error());
            }
        }
        let mut free = 0u64;
        // SAFETY: one plain output value. The others aren't asked for.
        let known = unsafe {
            GetDiskFreeSpaceExW(
                path.as_ptr(),
                &mut free,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
            )
        } != 0;
        let end = name.iter().position(|&c| c == 0).unwrap_or(name.len());
        Ok(Self {
            serial: serial as u64,
            format: match String::from_utf16_lossy(&name[..end]).as_str() {
                "NTFS" => Format::Ntfs,
                "exFAT" => Format::ExFat,
                "FAT32" | "FAT" => Format::Fat,
                _ => Format::Other,
            },
            streams: flags & 0x0004_0000 != 0,
            // SAFETY: a zero-terminated path.
            kind: unsafe { disk_kind(path.as_ptr()) },
            free: known.then_some(free),
            mount: fold(root.into_iter().take_while(|&c| c != 0)),
        })
    }
    /// The same drive, reached the same way.
    pub fn same(&self, other: &Self) -> bool {
        self.serial == other.serial && self.mount == other.mount
    }
    pub fn remote(&self) -> bool {
        self.kind == 1
    }
}

#[repr(C)]
#[derive(Default)]
struct StatusBlock {
    status: usize,
    information: usize,
}
#[link(name = "ntdll")]
unsafe extern "system" {
    fn NtFlushBuffersFileEx(
        file: HANDLE,
        flags: u32,
        parameters: *const std::ffi::c_void,
        length: u32,
        status: *mut StatusBlock,
    ) -> i32;
    fn RtlUpcaseUnicodeChar(c: u16) -> u16;
}
/// Upper case the way Windows compares file names, which isn't the way of any
/// language. "ß" stays "ß".
pub(super) fn fold(name: impl Iterator<Item = u16>) -> Vec<u16> {
    // SAFETY: a pure lookup.
    name.map(|c| unsafe { RtlUpcaseUnicodeChar(c) }).collect()
}

/// Makes written files survive a power cut, many at a time.
///
/// Writing a file out and telling the drive to empty its own memory are two
/// steps. The second covers the whole drive, so threads that finish at about the
/// same time share one instead of waiting for one each.
pub(super) struct Commit {
    shared: bool,
    turn: Mutex<Turn>,
    wake: Condvar,
}
#[derive(Default)]
struct Turn {
    started: u64,
    finished: u64,
    running: bool,
}
impl Commit {
    pub fn new(format: Format) -> Self {
        Self {
            shared: format == Format::Ntfs,
            turn: Mutex::default(),
            wake: Condvar::new(),
        }
    }
    /// Step one, for each file.
    pub fn write_out(&self, file: &File) -> io::Result<()> {
        if self.shared {
            const NO_SYNC: u32 = 2;
            let mut status = StatusBlock::default();
            // SAFETY: an open handle with write access and our own status block.
            if unsafe {
                NtFlushBuffersFileEx(
                    file.as_raw_handle(),
                    NO_SYNC,
                    std::ptr::null(),
                    0,
                    &mut status,
                )
            } >= 0
            {
                return Ok(());
            }
        }
        file.sync_all()
    }
    /// Step two, once for all files written out before. Returns only after an
    /// emptying that began after this call.
    pub fn settle(&self, last: &File) -> io::Result<()> {
        if !self.shared {
            return Ok(());
        }
        let mut turn = self.turn.lock().unwrap();
        let wanted = turn.started + 1;
        loop {
            if turn.finished >= wanted {
                return Ok(());
            }
            if !turn.running {
                turn.running = true;
                turn.started += 1;
                let mine = turn.started;
                drop(turn);
                let result = last.sync_all();
                turn = self.turn.lock().unwrap();
                turn.running = false;
                if result.is_ok() {
                    turn.finished = mine;
                }
                // After an error the others try with their own file.
                self.wake.notify_all();
                return result;
            }
            turn = self.wake.wait(turn).unwrap();
        }
    }
}
