use std::io;
use std::mem;
use std::ptr;

use widestring::U16CString;
use windows_sys::Win32::Foundation::{HINSTANCE, HWND, LPARAM, LRESULT, WPARAM};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::Power::{
    HPOWERNOTIFY, POWERBROADCAST_SETTING, RegisterPowerSettingNotification,
    RegisterSuspendResumeNotification, UnregisterPowerSettingNotification,
    UnregisterSuspendResumeNotification,
};
use windows_sys::Win32::System::RemoteDesktop::{
    NOTIFY_FOR_THIS_SESSION, WTSRegisterSessionNotification, WTSUnRegisterSessionNotification,
};
use windows_sys::Win32::System::Threading::GetCurrentThreadId;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DEVICE_NOTIFY_WINDOW_HANDLE, DefWindowProcW, DestroyWindow, DispatchMessageW,
    GWLP_USERDATA, GetMessageW, GetWindowLongPtrW, MSG, PBT_POWERSETTINGCHANGE, PostThreadMessageW,
    RegisterClassExW, SetWindowLongPtrW, UnregisterClassW, WM_POWERBROADCAST, WM_QUIT,
    WM_WTSSESSION_CHANGE, WNDCLASSEXW, WS_POPUP,
};
use windows_sys::core::{GUID, PCWSTR};

/// What Windows tells a window it is registered for.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum WindowNotice {
    /// The session changed, by the `WTS_` code of the change.
    Session(u32),
    /// The power state changed, by the `PBT_` code of the change.
    Power(u32),
    /// A power setting has this value.
    PowerSetting(u32),
}

type Notify = Box<dyn Fn(WindowNotice)>;

/// A window that is never shown, made to be told of changes: `notify` is called for each, on the
/// thread that made the window, while the thread dispatches its messages.
pub struct NoticeWindow {
    window: HWND,
    notify: *mut Notify,
    session: bool,
    suspend_resume: Option<HPOWERNOTIFY>,
    power_setting: Option<HPOWERNOTIFY>,
    _class: WindowClass,
}

impl NoticeWindow {
    /// Makes the window, of a class of its own named `class_name`, which no other class of the
    /// program has while the window lives.
    ///
    /// # Errors
    ///
    /// Returns the error when Windows does not register the class or make the window.
    ///
    /// # Panics
    ///
    /// Panics if the structure Windows takes for the window's class is 4 GiB or larger.
    pub fn create(class_name: &str, notify: impl Fn(WindowNotice) + 'static) -> io::Result<Self> {
        let class = WindowClass::register(class_name)?;
        // SAFETY: the class is a registered one of the program, and the window has no title, no
        // parent, no menu and no creation data.
        let window = unsafe {
            CreateWindowExW(
                0,
                class.as_name(),
                ptr::null(),
                WS_POPUP,
                0,
                0,
                0,
                0,
                ptr::null_mut(),
                ptr::null_mut(),
                class.module,
                ptr::null(),
            )
        };
        if window.is_null() {
            return Err(io::Error::last_os_error());
        }
        let notify = Box::into_raw(Box::new(Box::new(notify) as Notify));
        // SAFETY: the window is a live one of this thread, whose procedure reads the pointer as
        // the `Notify` it is.
        unsafe { SetWindowLongPtrW(window, GWLP_USERDATA, notify as isize) };
        Ok(Self {
            window,
            notify,
            session: false,
            suspend_resume: None,
            power_setting: None,
            _class: class,
        })
    }

    /// Has the window told of the changes of the session the program runs in.
    ///
    /// # Errors
    ///
    /// Returns the error when Windows does not register the window.
    pub fn register_session_notification(&mut self) -> io::Result<()> {
        // SAFETY: the window is a live one of this thread.
        if unsafe { WTSRegisterSessionNotification(self.window, NOTIFY_FOR_THIS_SESSION) } == 0 {
            return Err(io::Error::last_os_error());
        }
        self.session = true;
        Ok(())
    }

    /// Has the window told when the system suspends and resumes.
    ///
    /// # Errors
    ///
    /// Returns the error when Windows does not register the window.
    pub fn register_suspend_resume_notification(&mut self) -> io::Result<()> {
        // SAFETY: the window is a live one of this thread, and the flag says it is a window.
        let handle =
            unsafe { RegisterSuspendResumeNotification(self.window, DEVICE_NOTIFY_WINDOW_HANDLE) };
        if handle == 0 {
            return Err(io::Error::last_os_error());
        }
        self.suspend_resume = Some(handle);
        Ok(())
    }

    /// Has the window told of the value of the power setting `setting`, now and when it changes. A
    /// value that is not 32 bits long is not told.
    ///
    /// # Errors
    ///
    /// Returns the error when Windows does not register the window.
    pub fn register_power_setting_notification(&mut self, setting: &GUID) -> io::Result<()> {
        // SAFETY: the window is a live one of this thread, `setting` lives through the call, and
        // the flag says the first is a window.
        let handle = unsafe {
            RegisterPowerSettingNotification(self.window, setting, DEVICE_NOTIFY_WINDOW_HANDLE)
        };
        if handle == 0 {
            return Err(io::Error::last_os_error());
        }
        self.power_setting = Some(handle);
        Ok(())
    }

    /// Dispatches the messages of the thread that made the window until its `MessageLoop` quits.
    pub fn dispatch_messages(&self) {
        let mut message = MSG::default();
        // SAFETY: `message` is live for the calls, which write it and read it, and the thread is
        // the window's, which this value never leaves. The result is 0 for the quitting message
        // and -1 for an error.
        unsafe {
            while GetMessageW(&raw mut message, ptr::null_mut(), 0, 0) > 0 {
                DispatchMessageW(&raw const message);
            }
        }
    }
}

impl Drop for NoticeWindow {
    fn drop(&mut self) {
        // SAFETY: the registrations are live ones of the window, which is a live one of this
        // thread, and each is given up once, the window last. The `Notify` came from
        // `Box::into_raw` and is freed once, after the window whose procedure calls it is gone.
        unsafe {
            if let Some(handle) = self.power_setting {
                UnregisterPowerSettingNotification(handle);
            }
            if let Some(handle) = self.suspend_resume {
                UnregisterSuspendResumeNotification(handle);
            }
            if self.session {
                WTSUnRegisterSessionNotification(self.window);
            }
            DestroyWindow(self.window);
            drop(Box::from_raw(self.notify));
        }
    }
}

/// A registered window class, whose windows are gone before it is.
struct WindowClass {
    atom: u16,
    module: HINSTANCE,
}

impl WindowClass {
    fn register(name: &str) -> io::Result<Self> {
        let name = U16CString::from_str_truncate(name);
        // SAFETY: a null name asks for the module of the program itself.
        let module = unsafe { GetModuleHandleW(ptr::null()) };
        let class = WNDCLASSEXW {
            cbSize: u32::try_from(mem::size_of::<WNDCLASSEXW>())
                .expect("the structure is smaller than 4 GiB"),
            lpfnWndProc: Some(window_procedure),
            hInstance: module,
            lpszClassName: name.as_ptr(),
            ..WNDCLASSEXW::default()
        };
        // SAFETY: the structure and its class name live through the call, and the procedure lives
        // as long as the program.
        let atom = unsafe { RegisterClassExW(&raw const class) };
        if atom == 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(Self { atom, module })
    }

    /// The class where Windows takes a class name: its atom in the place of the pointer.
    fn as_name(&self) -> PCWSTR {
        ptr::without_provenance(usize::from(self.atom))
    }
}

impl Drop for WindowClass {
    fn drop(&mut self) {
        // SAFETY: the class is a registered one of the program.
        unsafe { UnregisterClassW(self.as_name(), self.module) };
    }
}

/// The dispatching of messages on one thread, which another thread may end.
pub struct MessageLoop(u32);

impl MessageLoop {
    /// The one of this thread, which made a window.
    #[must_use]
    pub fn current() -> Self {
        // SAFETY: the call takes no input.
        Self(unsafe { GetCurrentThreadId() })
    }

    /// Ends the dispatching of messages, now or once it starts. The thread must not have ended.
    ///
    /// # Errors
    ///
    /// Returns the error when Windows does not take the message.
    pub fn quit(&self) -> io::Result<()> {
        // SAFETY: the message carries no pointer.
        if unsafe { PostThreadMessageW(self.0, WM_QUIT, 0, 0) } == 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(())
    }
}

unsafe extern "system" fn window_procedure(
    window: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    // SAFETY: Windows gives the message with its own parameters.
    if let Some(notice) = unsafe { notice(message, wparam, lparam) } {
        // SAFETY: the window is live while its procedure runs.
        let notify = unsafe { GetWindowLongPtrW(window, GWLP_USERDATA) } as *const Notify;
        // SAFETY: the pointer is null until the window has its `Notify`, which lives until the
        // window is gone.
        if let Some(notify) = unsafe { notify.as_ref() } {
            notify(notice);
        }
    }
    // SAFETY: the parameters are the ones Windows gave.
    unsafe { DefWindowProcW(window, message, wparam, lparam) }
}

/// What `message` tells; none when it is of another kind.
///
/// # Safety
///
/// `wparam` and `lparam` are the ones Windows gave with `message`.
unsafe fn notice(message: u32, wparam: WPARAM, lparam: LPARAM) -> Option<WindowNotice> {
    let code = u32::try_from(wparam).ok()?;
    match message {
        WM_WTSSESSION_CHANGE => Some(WindowNotice::Session(code)),
        WM_POWERBROADCAST if code == PBT_POWERSETTINGCHANGE => {
            let setting = lparam as *const POWERBROADCAST_SETTING;
            // SAFETY: `lparam` points to the setting of this message, whose value is
            // `DataLength` bytes long and starts at `Data`.
            unsafe {
                ((*setting).DataLength == 4).then(|| {
                    WindowNotice::PowerSetting(
                        (&raw const (*setting).Data).cast::<u32>().read_unaligned(),
                    )
                })
            }
        }
        WM_POWERBROADCAST => Some(WindowNotice::Power(code)),
        _ => None,
    }
}
