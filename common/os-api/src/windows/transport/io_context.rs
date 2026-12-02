use std::io;
use std::mem;
use std::os::windows::io::{AsRawHandle, BorrowedHandle, FromRawHandle, OwnedHandle};
use std::ptr;

use windows_sys::Win32::Foundation::{ERROR_IO_PENDING, FALSE, HANDLE, TRUE, WAIT_OBJECT_0};
use windows_sys::Win32::Storage::FileSystem::{FlushFileBuffers, ReadFile, WriteFile};
use windows_sys::Win32::System::IO::{CancelIoEx, GetOverlappedResult, OVERLAPPED};
use windows_sys::Win32::System::Threading::{
    CreateEventW, INFINITE, ResetEvent, SetEvent, WaitForMultipleObjects,
};
use windows_sys::core::BOOL;

/// An event that stays set once it is set.
pub(super) struct Event(OwnedHandle);

impl Event {
    /// A new event, not set.
    pub(super) fn new() -> io::Result<Self> {
        // SAFETY: no attributes and no name are given; the event made is new.
        let event = unsafe { CreateEventW(ptr::null(), TRUE, FALSE, ptr::null()) };
        if event.is_null() {
            return Err(io::Error::last_os_error());
        }
        // SAFETY: the event was made above and nothing else owns it.
        Ok(Self(unsafe { OwnedHandle::from_raw_handle(event) }))
    }

    pub(super) fn set(&self) {
        // SAFETY: the event is one this owns.
        unsafe { SetEvent(self.0.as_raw_handle()) };
    }

    pub(super) fn reset(&self) {
        // SAFETY: as above.
        unsafe { ResetEvent(self.0.as_raw_handle()) };
    }
}

/// One reading or writing of a pipe in progress. It owns its buffer and holds it, with the
/// system's record of the operation in memory that stays in place, until the system is done with
/// them; dropping it unfinished cancels it and waits for the end.
pub(super) struct IoContext {
    pipe: HANDLE,
    overlapped: Box<OVERLAPPED>,
    event: Event,
    buffer: Vec<u8>,
    finished: bool,
}

// SAFETY: the pipe and the event are handles, which any thread may use; the buffer and the record
// are owned and used by one thread at a time.
unsafe impl Send for IoContext {}

impl IoContext {
    /// Starts reading from `pipe` into `buffer`. The pipe outlives the result.
    pub(super) fn read(pipe: BorrowedHandle<'_>, mut buffer: Vec<u8>) -> io::Result<Self> {
        let (event, mut overlapped) = record()?;
        let length = u32::try_from(buffer.len()).unwrap_or(u32::MAX);
        // SAFETY: the buffer holds `length` bytes; the buffer's memory and the boxed record stay in
        // place when they move into the result, which holds them until the reading ends.
        let started = unsafe {
            ReadFile(
                pipe.as_raw_handle(),
                buffer.as_mut_ptr(),
                length,
                ptr::null_mut(),
                &raw mut *overlapped,
            )
        };
        started_or_pending(started)?;
        Ok(Self {
            pipe: pipe.as_raw_handle(),
            overlapped,
            event,
            buffer,
            finished: false,
        })
    }

    /// Starts writing all of `buffer` to `pipe`. The pipe outlives the result.
    pub(super) fn write(pipe: BorrowedHandle<'_>, buffer: Vec<u8>) -> io::Result<Self> {
        let (event, mut overlapped) = record()?;
        let length = u32::try_from(buffer.len()).expect("a writing is shorter than 4 GiB");
        // SAFETY: as in `read`: the buffer holds `length` bytes, and it and the record stay in
        // place in the result until the writing ends.
        let started = unsafe {
            WriteFile(
                pipe.as_raw_handle(),
                buffer.as_ptr(),
                length,
                ptr::null_mut(),
                &raw mut *overlapped,
            )
        };
        started_or_pending(started)?;
        Ok(Self {
            pipe: pipe.as_raw_handle(),
            overlapped,
            event,
            buffer,
            finished: false,
        })
    }

    /// Set when the reading or writing ends.
    pub(super) fn event(&self) -> &Event {
        &self.event
    }

    /// The buffer back and how many bytes moved. Called once the event is set, so it does not
    /// wait.
    pub(super) fn finish(mut self) -> io::Result<(Vec<u8>, usize)> {
        let mut moved = 0;
        // SAFETY: the record is the one the reading or writing was started with.
        let succeeded = unsafe {
            GetOverlappedResult(
                self.pipe,
                &raw const *self.overlapped,
                &raw mut moved,
                FALSE,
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

impl Drop for IoContext {
    /// Cancels the reading or writing and waits for its end, so that the system no longer uses the
    /// buffer and the record once they are freed.
    fn drop(&mut self) {
        if self.finished {
            return;
        }
        let mut moved = 0;
        // SAFETY: the record is the one the reading or writing was started with; cancelling one
        // that has ended does nothing.
        unsafe {
            CancelIoEx(self.pipe, &raw const *self.overlapped);
            GetOverlappedResult(self.pipe, &raw const *self.overlapped, &raw mut moved, TRUE);
        }
    }
}

/// A new event and a record of an operation, in memory that stays in place, that the system sets
/// the event through.
fn record() -> io::Result<(Event, Box<OVERLAPPED>)> {
    let event = Event::new()?;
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

/// Waits until one of the events is set, and says which by the label given with it.
pub(super) fn wait_any<T: Copy>(events: &[(T, &Event)]) -> T {
    let handles: Vec<HANDLE> = events
        .iter()
        .map(|(_, event)| event.0.as_raw_handle())
        .collect();
    let count = u32::try_from(handles.len()).expect("a wait takes few events");
    // SAFETY: the handles are events borrowed for the call.
    let woken = unsafe { WaitForMultipleObjects(count, handles.as_ptr(), FALSE, INFINITE) };
    let index = usize::try_from(woken.wrapping_sub(WAIT_OBJECT_0)).unwrap_or(usize::MAX);
    events
        .get(index)
        .map(|(label, _)| *label)
        .expect("waiting for events that are open succeeds")
}

/// Waits until the other end of `pipe` has taken everything written to it.
pub(super) fn flush(pipe: BorrowedHandle<'_>) {
    // SAFETY: the pipe is borrowed for the call.
    unsafe { FlushFileBuffers(pipe.as_raw_handle()) };
}
