use std::io;
use std::mem;
use std::os::windows::io::{AsHandle, AsRawHandle, BorrowedHandle, FromRawHandle, OwnedHandle};
use std::ptr;
use std::sync::Arc;

use windows_sys::Win32::Foundation::{
    ERROR_ABANDONED_WAIT_0, ERROR_IO_PENDING, FALSE, HANDLE, TRUE, WAIT_FAILED, WAIT_OBJECT_0,
};
use windows_sys::Win32::Storage::FileSystem::{FlushFileBuffers, ReadFile, WriteFile};
use windows_sys::Win32::System::IO::{CancelIoEx, GetOverlappedResult, OVERLAPPED};
use windows_sys::Win32::System::Threading::{
    CreateEventW, INFINITE, ResetEvent, SetEvent, WaitForMultipleObjects,
};
use windows_sys::core::BOOL;

/// An event that stays set once it is set, until it is reset.
pub struct Event(OwnedHandle);

impl Event {
    /// A new event, not set.
    ///
    /// # Errors
    ///
    /// Returns the error when the system does not make the event.
    pub fn create() -> io::Result<Self> {
        // SAFETY: no attributes and no name are given; the event made is new.
        let event = unsafe { CreateEventW(ptr::null(), TRUE, FALSE, ptr::null()) };
        if event.is_null() {
            return Err(io::Error::last_os_error());
        }
        // SAFETY: the event was made above and nothing else owns it.
        Ok(Self(unsafe { OwnedHandle::from_raw_handle(event) }))
    }

    pub fn set(&self) {
        // SAFETY: the event is one this owns.
        unsafe { SetEvent(self.0.as_raw_handle()) };
    }

    pub fn reset(&self) {
        // SAFETY: as above.
        unsafe { ResetEvent(self.0.as_raw_handle()) };
    }
}

impl AsHandle for Event {
    fn as_handle(&self) -> BorrowedHandle<'_> {
        self.0.as_handle()
    }
}

/// One reading or writing of a file in progress, started with a record of the operation that the
/// system sets an event of its own through when the operation ends. It holds the file, its buffer
/// and the record, in memory that stays in place, until the system is done with them; dropping it
/// unfinished cancels the operation and waits for its end.
pub struct Overlapped {
    file: Arc<OwnedHandle>,
    record: Box<OVERLAPPED>,
    event: Event,
    buffer: Vec<u8>,
    finished: bool,
}

// SAFETY: the file and the event are handles, which any thread may use; the buffer and the record
// are owned and used by one thread at a time, and stay in place until the operation ends,
// whichever thread waits for that.
unsafe impl Send for Overlapped {}

impl Overlapped {
    /// Starts reading from `file` into `buffer`, as many bytes as it holds at most.
    ///
    /// # Errors
    ///
    /// Returns the error when the reading cannot start, as when the other end of a pipe closed.
    pub fn read_file(file: Arc<OwnedHandle>, mut buffer: Vec<u8>) -> io::Result<Self> {
        let (event, mut overlapped) = record()?;
        let length = u32::try_from(buffer.len()).unwrap_or(u32::MAX);
        // SAFETY: the file is held for the call, and the buffer holds `length` bytes; the buffer's
        // memory and the boxed record stay in place when they move into the result, which holds
        // them until the reading ends.
        let started = unsafe {
            ReadFile(
                file.as_raw_handle(),
                buffer.as_mut_ptr(),
                length,
                ptr::null_mut(),
                &raw mut *overlapped,
            )
        };
        started_or_pending(started)?;
        Ok(Self {
            file,
            record: overlapped,
            event,
            buffer,
            finished: false,
        })
    }

    /// Starts writing all of `buffer` to `file`.
    ///
    /// # Errors
    ///
    /// Returns the error when the writing cannot start, as when the other end of a pipe closed.
    ///
    /// # Panics
    ///
    /// Panics if `buffer` holds 4 GiB or more.
    pub fn write_file(file: Arc<OwnedHandle>, buffer: Vec<u8>) -> io::Result<Self> {
        let (event, mut overlapped) = record()?;
        let length = u32::try_from(buffer.len()).expect("a writing is shorter than 4 GiB");
        // SAFETY: as in `read_file`: the buffer holds `length` bytes, and it and the record stay
        // in place in the result until the writing ends.
        let started = unsafe {
            WriteFile(
                file.as_raw_handle(),
                buffer.as_ptr(),
                length,
                ptr::null_mut(),
                &raw mut *overlapped,
            )
        };
        started_or_pending(started)?;
        Ok(Self {
            file,
            record: overlapped,
            event,
            buffer,
            finished: false,
        })
    }

    /// The event the system sets when the operation ends.
    #[must_use]
    pub fn event(&self) -> BorrowedHandle<'_> {
        self.event.as_handle()
    }

    /// Waits for the operation to end, and gives the buffer back with how many bytes moved.
    ///
    /// # Errors
    ///
    /// Returns the error the operation ended with, as when the other end of a pipe closed.
    ///
    /// # Panics
    ///
    /// Panics if the count of the bytes that moved does not fit in `usize`.
    pub fn overlapped_result(mut self) -> io::Result<(Vec<u8>, usize)> {
        let mut moved = 0;
        // SAFETY: the record is the one the operation was started with, on the file this holds;
        // the call returns once the operation has ended.
        let succeeded = unsafe {
            GetOverlappedResult(
                self.file.as_raw_handle(),
                &raw const *self.record,
                &raw mut moved,
                TRUE,
            )
        };
        self.finished = true;
        if succeeded == 0 {
            return Err(io::Error::last_os_error());
        }
        let moved = usize::try_from(moved).expect("what moved fits in memory");
        Ok((mem::take(&mut self.buffer), moved))
    }
}

impl Drop for Overlapped {
    /// Cancels the operation and waits for its end, so that the system no longer uses the buffer
    /// and the record once they are freed.
    fn drop(&mut self) {
        if self.finished {
            return;
        }
        let mut moved = 0;
        // SAFETY: the record is the one the operation was started with, on the file this holds;
        // cancelling an operation that has ended does nothing.
        unsafe {
            CancelIoEx(self.file.as_raw_handle(), &raw const *self.record);
            GetOverlappedResult(
                self.file.as_raw_handle(),
                &raw const *self.record,
                &raw mut moved,
                TRUE,
            );
        }
    }
}

/// A new event and a record of an operation, in memory that stays in place, that the system sets
/// the event through.
fn record() -> io::Result<(Event, Box<OVERLAPPED>)> {
    let event = Event::create()?;
    let overlapped = Box::new(OVERLAPPED {
        hEvent: event.0.as_raw_handle(),
        ..OVERLAPPED::default()
    });
    Ok((event, overlapped))
}

/// Ok when a reading or writing ended at once or goes on in the background.
fn started_or_pending(started: BOOL) -> io::Result<()> {
    if started != 0 {
        return Ok(());
    }
    let error = io::Error::last_os_error();
    if error.raw_os_error() == Some(ERROR_IO_PENDING.cast_signed()) {
        Ok(())
    } else {
        Err(error)
    }
}

/// Waits until one of `objects` is signaled, and says which by the label given with it.
///
/// # Errors
///
/// Returns the error when the wait fails, as when there are more than 64 objects, and
/// `ERROR_ABANDONED_WAIT_0` when the object is a mutex whose owner ended without releasing it.
///
/// # Panics
///
/// Panics if there are 4 Gi objects or more.
pub fn wait_for_multiple_objects<T: Copy>(objects: &[(T, BorrowedHandle<'_>)]) -> io::Result<T> {
    let handles: Vec<HANDLE> = objects
        .iter()
        .map(|(_, object)| object.as_raw_handle())
        .collect();
    let count = u32::try_from(handles.len()).expect("a wait takes fewer than 4 Gi objects");
    // SAFETY: `count` handles are there, borrowed for the call.
    let woken = unsafe { WaitForMultipleObjects(count, handles.as_ptr(), FALSE, INFINITE) };
    if woken == WAIT_FAILED {
        return Err(io::Error::last_os_error());
    }
    let index = usize::try_from(woken.wrapping_sub(WAIT_OBJECT_0)).unwrap_or(usize::MAX);
    objects
        .get(index)
        .map(|(label, _)| *label)
        .ok_or_else(|| io::Error::from_raw_os_error(ERROR_ABANDONED_WAIT_0.cast_signed()))
}

/// Waits until what was written to `file` is through: for a pipe, until the other end has read
/// it.
///
/// # Errors
///
/// Returns the error when the system does not flush the file, as when the other end of a pipe
/// closed.
pub fn flush_file_buffers(file: BorrowedHandle<'_>) -> io::Result<()> {
    // SAFETY: the file is borrowed for the call.
    if unsafe { FlushFileBuffers(file.as_raw_handle()) } == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}
