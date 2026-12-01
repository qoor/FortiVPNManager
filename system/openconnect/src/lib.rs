#![allow(unsafe_code)]

mod ffi;

use std::ffi::{CStr, CString, c_char, c_int, c_void};
#[cfg(unix)]
use std::fs::File;
use std::io;
#[cfg(unix)]
use std::io::Write;
#[cfg(unix)]
use std::mem::ManuallyDrop;
#[cfg(unix)]
use std::os::fd::FromRawFd;
#[cfg(target_os = "macos")]
use std::os::fd::{AsRawFd, OwnedFd};
use std::ptr::{self, NonNull};
#[cfg(target_os = "macos")]
use std::sync::OnceLock;
use std::sync::atomic::{AtomicPtr, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};

#[cfg(target_os = "macos")]
use nix::sys::socket::{
    AddressFamily, SockFlag, SockProtocol, SockType, SysControlAddr, connect, socket,
};

use self::ffi::{CmdSocket, OcAuthForm, OcFormOpt, OcIpInfo, OcSplitInclude, OpenConnectInfo};

/// The shortest time openconnect waits between two attempts to reconnect, in seconds.
pub const RECONNECT_INTERVAL_MIN: i32 = 10;

const USER_AGENT: &CStr = c"AnyConnect-compatible OpenConnect VPN Agent";
#[cfg(target_os = "macos")]
const UTUN_CONTROL_NAME: &str = "com.apple.net.utun_control";

/// Makes openconnect ready for sessions. The Helper calls it once, before its first session. On
/// Windows it also loads `wintun.dll` from the Helper's folder and keeps it loaded for the life of
/// the process.
///
/// # Errors
///
/// Returns the error when `wintun.dll` cannot be loaded.
///
/// # Panics
///
/// Panics if openconnect cannot make its TLS library ready.
pub fn init() -> io::Result<()> {
    // SAFETY: The call takes nothing.
    let code = unsafe { ffi::openconnect_init_ssl() };
    assert_eq!(code, 0, "openconnect makes its TLS library ready");
    // SAFETY: `line` has the shim's line type and lives as long as the process.
    unsafe { ffi::fvm_oc_set_line(line) };
    #[cfg(windows)]
    keep_wintun_loaded()?;
    Ok(())
}

/// The version of the linked openconnect, such as `9.21`.
#[must_use]
pub fn version() -> String {
    // SAFETY: The call takes nothing and returns the library's static, NUL-terminated version.
    let version = unsafe { CStr::from_ptr(ffi::openconnect_get_version()) }.to_string_lossy();
    version.strip_prefix('v').unwrap_or(&version).to_owned()
}

/// How serious a line openconnect wrote is.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Level {
    Info,
    Error,
}

/// What the handler of a form did with it.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum FormResult {
    /// The fields were filled in, and the form is to be sent.
    Filled,
    /// The form is not to be sent, which ends the login.
    Cancelled,
    /// A field could not be filled in.
    Failed,
}

/// What openconnect tells while it runs a session. It is called on the thread that runs the
/// session, and `line` also on the threads of other sessions.
pub trait Handler: Sync {
    /// Whether to trust the gateway whose certificate's public key has the hash `hash`, written as
    /// `pin-sha256:` and the base64 of the hash.
    fn certificate(&self, hash: &str) -> bool;
    /// Fills in a form the gateway sent.
    fn auth_form(&self, form: &mut Form<'_>) -> FormResult;
    /// One line openconnect wrote, without its line break.
    fn line(&self, level: Level, text: &str);
    /// The tunnel device was opened, with the name the OS gives it, or could not be, with why; and
    /// the settings the gateway gave the tunnel.
    fn tunnel(&self, device: Result<String, String>, settings: &IpInfo);
}

/// The tunnel settings the gateway gave a session, as openconnect holds them.
#[derive(Default)]
pub struct IpInfo {
    pub address: Option<String>,
    pub netmask: Option<String>,
    pub address6: Option<String>,
    pub netmask6: Option<String>,
    pub dns: Vec<String>,
    /// The WINS servers.
    pub nbns: Vec<String>,
    /// The domains a short name is tried in, separated by spaces.
    pub domain: Option<String>,
    pub mtu: i32,
    pub split_dns: Vec<String>,
    /// The networks that go through the tunnel.
    pub split_includes: Vec<String>,
    /// The networks that go around the tunnel.
    pub split_excludes: Vec<String>,
    /// The gateway's address.
    pub gateway: Option<String>,
}

/// Sends commands to a session from other threads. A command sent before the session is created
/// reaches it once it is, and one sent after the session is freed reaches nothing.
#[derive(Clone, Default)]
pub struct Commands(Arc<Mutex<CommandState>>);

#[derive(Default)]
struct CommandState {
    pipe: Option<CmdSocket>,
    pending: Option<u8>,
}

impl Commands {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Asks the session to end. A session whose tunnel is up logs out of the gateway first.
    pub fn cancel(&self) {
        self.send(ffi::OC_CMD_CANCEL);
    }

    /// Asks the session to end at once, without logging out.
    pub fn detach(&self) {
        self.send(ffi::OC_CMD_DETACH);
    }

    fn send(&self, command: u8) {
        let mut state = self.state();
        match state.pipe {
            Some(pipe) => send_command(pipe, command),
            None => state.pending = Some(command),
        }
    }

    fn arm(&self, pipe: CmdSocket) {
        let mut state = self.state();
        if let Some(command) = state.pending.take() {
            send_command(pipe, command);
        }
        state.pipe = Some(pipe);
    }

    fn disarm(&self) {
        self.state().pipe = None;
    }

    fn state(&self) -> MutexGuard<'_, CommandState> {
        self.0.lock().expect("no thread panicked with it")
    }
}

/// One session of openconnect's fortinet protocol, run step by step on one thread: the login, the
/// tunnel and the main loop.
pub struct Session<'h> {
    raw: NonNull<OpenConnectInfo>,
    /// What openconnect's callbacks reach, kept where it is until the session is freed.
    _callbacks: Box<Callbacks<'h>>,
    commands: Commands,
}

impl<'h> Session<'h> {
    /// Creates a session that tells `handler` what openconnect sees and takes the commands sent
    /// through `commands`. It writes lines at the info level and trusts a gateway's certificate only
    /// when `handler` does.
    ///
    /// # Errors
    ///
    /// Returns openconnect's error code when the channel the commands go through cannot be made.
    ///
    /// # Panics
    ///
    /// Panics if openconnect cannot allocate the session or has no fortinet protocol.
    pub fn new(handler: &'h dyn Handler, commands: &Commands) -> Result<Self, i32> {
        let callbacks = Box::new(Callbacks {
            handler,
            vpninfo: AtomicPtr::new(ptr::null_mut()),
            #[cfg(target_os = "macos")]
            tun: OnceLock::new(),
        });
        let privdata = ptr::from_ref::<Callbacks<'h>>(&callbacks).cast_mut().cast();
        // SAFETY: The user agent is NUL-terminated, the callbacks have openconnect's types, and
        // `privdata` points to the boxed callbacks, which the session frees only after
        // openconnect_vpninfo_free.
        let raw = unsafe {
            ffi::openconnect_vpninfo_new(
                USER_AGENT.as_ptr(),
                Some(validate_peer_cert),
                ptr::null(),
                Some(process_auth_form),
                Some(ffi::fvm_oc_progress),
                privdata,
            )
        };
        let raw = NonNull::new(raw).expect("openconnect allocates a session");
        callbacks.vpninfo.store(raw.as_ptr(), Ordering::SeqCst);
        let session = Self {
            raw,
            _callbacks: callbacks,
            commands: commands.clone(),
        };
        // SAFETY: The session is live, the protocol name NUL-terminated and the handler has
        // openconnect's type.
        let protocol = unsafe {
            ffi::openconnect_set_setup_tun_handler(raw.as_ptr(), Some(setup_tun));
            ffi::openconnect_set_loglevel(raw.as_ptr(), ffi::PRG_INFO);
            ffi::openconnect_set_system_trust(raw.as_ptr(), 0);
            ffi::openconnect_set_protocol(raw.as_ptr(), c"fortinet".as_ptr())
        };
        assert_eq!(protocol, 0, "openconnect has the fortinet protocol");
        // SAFETY: The session is live.
        let pipe = unsafe { ffi::openconnect_setup_cmd_pipe(raw.as_ptr()) };
        if pipe == ffi::CMD_PIPE_ERR {
            return Err(-ffi::EIO);
        }
        session.commands.arm(pipe);
        Ok(session)
    }

    /// Sets the gateway to `url`, such as `https://vpn.example.com:443/realm`. Returns
    /// openconnect's code, 0 when it took the URL.
    #[must_use]
    pub fn parse_url(&self, url: &str) -> i32 {
        let Ok(url) = CString::new(url) else {
            return -ffi::EINVAL;
        };
        // SAFETY: The session is live and the URL NUL-terminated; openconnect copies its parts.
        unsafe { ffi::openconnect_parse_url(self.raw.as_ptr(), url.as_ptr()) }
    }

    /// Logs in to the gateway, filling in its forms through the handler. Returns openconnect's code,
    /// 0 when the login succeeded.
    #[must_use]
    pub fn obtain_cookie(&self) -> i32 {
        // SAFETY: The session is live.
        unsafe { ffi::openconnect_obtain_cookie(self.raw.as_ptr()) }
    }

    /// Opens the tunnel over TLS. Returns openconnect's code, 0 when the tunnel is open.
    #[must_use]
    pub fn make_cstp_connection(&self) -> i32 {
        // SAFETY: The session is live.
        unsafe { ffi::openconnect_make_cstp_connection(self.raw.as_ptr()) }
    }

    /// Starts DTLS, which openconnect tries for `attempt_period` seconds. Returns openconnect's
    /// code, 0 when DTLS was started.
    #[must_use]
    pub fn setup_dtls(&self, attempt_period: i32) -> i32 {
        // SAFETY: The session is live.
        unsafe { ffi::openconnect_setup_dtls(self.raw.as_ptr(), attempt_period) }
    }

    /// Keeps the session to the tunnel over TLS.
    pub fn disable_dtls(&self) {
        // SAFETY: The session is live.
        unsafe { ffi::openconnect_disable_dtls(self.raw.as_ptr()) };
    }

    /// Carries the tunnel's traffic until the session ends, trying to reconnect for
    /// `reconnect_timeout` seconds after a drop, `reconnect_interval` seconds apart at first.
    /// Returns openconnect's code for why the session ended.
    #[must_use]
    pub fn mainloop(&self, reconnect_timeout: i32, reconnect_interval: i32) -> i32 {
        // SAFETY: The session is live.
        unsafe {
            ffi::openconnect_mainloop(self.raw.as_ptr(), reconnect_timeout, reconnect_interval)
        }
    }
}

impl Drop for Session<'_> {
    fn drop(&mut self) {
        self.commands.disarm();
        // SAFETY: The session is live and freed once; its command channel is no longer written to,
        // and the callbacks it calls are freed only after it.
        unsafe { ffi::openconnect_vpninfo_free(self.raw.as_ptr()) };
    }
}

/// A form the gateway sent, while the handler fills it in.
pub struct Form<'f>(&'f mut OcAuthForm);

impl Form<'_> {
    /// The name of the form, such as `_login`.
    #[must_use]
    pub fn auth_id(&self) -> Option<String> {
        // SAFETY: openconnect's form strings are null or NUL-terminated while the form is filled in.
        unsafe { text(self.0.auth_id) }
    }

    #[must_use]
    pub fn banner(&self) -> Option<String> {
        // SAFETY: As in `auth_id`.
        unsafe { text(self.0.banner) }
    }

    #[must_use]
    pub fn message(&self) -> Option<String> {
        // SAFETY: As in `auth_id`.
        unsafe { text(self.0.message) }
    }

    #[must_use]
    pub fn error(&self) -> Option<String> {
        // SAFETY: As in `auth_id`.
        unsafe { text(self.0.error) }
    }

    /// The form's fields, in their order.
    pub fn fields(&mut self) -> Vec<Field<'_>> {
        let mut fields = Vec::new();
        let mut next = self.0.opts;
        while let Some(mut opt) = NonNull::new(next) {
            // SAFETY: The fields form a null-terminated list, each one distinct, that openconnect
            // leaves to the handler while it fills the form in.
            let opt = unsafe { opt.as_mut() };
            next = opt.next;
            fields.push(Field(opt));
        }
        fields
    }
}

/// What a field of a form takes.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum FieldKind {
    Text,
    Password,
    /// A hidden field, a list to choose from, or another kind.
    Other,
}

/// One field of a form.
pub struct Field<'f>(&'f mut OcFormOpt);

impl Field<'_> {
    #[must_use]
    pub fn kind(&self) -> FieldKind {
        match self.0.kind {
            ffi::OC_FORM_OPT_TEXT => FieldKind::Text,
            ffi::OC_FORM_OPT_PASSWORD => FieldKind::Password,
            _ => FieldKind::Other,
        }
    }

    #[must_use]
    pub fn name(&self) -> Option<String> {
        // SAFETY: As in `Form::auth_id`.
        unsafe { text(self.0.name) }
    }

    /// Whether openconnect fills the field in itself.
    #[must_use]
    pub fn ignored(&self) -> bool {
        self.0.flags & ffi::OC_FORM_OPT_IGNORE != 0
    }

    /// Sets the field's value. Returns whether openconnect took it.
    pub fn set(&mut self, value: &str) -> bool {
        let Ok(value) = CString::new(value) else {
            return false;
        };
        // SAFETY: The field is live while the form is filled in and the value NUL-terminated;
        // openconnect copies it.
        unsafe { ffi::openconnect_set_option_value(self.0, value.as_ptr()) == 0 }
    }
}

/// What openconnect's callbacks reach through their `privdata`.
struct Callbacks<'h> {
    handler: &'h dyn Handler,
    vpninfo: AtomicPtr<OpenConnectInfo>,
    /// The tunnel device the session was given, closed once the session is freed.
    #[cfg(target_os = "macos")]
    tun: OnceLock<OwnedFd>,
}

#[cfg(unix)]
fn send_command(pipe: CmdSocket, command: u8) {
    // SAFETY: Commands writes only while the session is live, and the session stops it before
    // openconnect_vpninfo_free closes the pipe; ManuallyDrop leaves the pipe open.
    let pipe = ManuallyDrop::new(unsafe { File::from_raw_fd(pipe) });
    let _ = (&*pipe).write(&[command]);
}

#[cfg(windows)]
fn send_command(pipe: CmdSocket, command: u8) {
    // SAFETY: Commands writes only while the session is live, and the session stops it before
    // openconnect_vpninfo_free closes the socket; the byte is live for the call.
    unsafe { windows_sys::Win32::Networking::WinSock::send(pipe, &raw const command, 1, 0) };
}

#[cfg(windows)]
fn keep_wintun_loaded() -> io::Result<()> {
    use windows_sys::Win32::System::LibraryLoader::{
        LOAD_LIBRARY_SEARCH_APPLICATION_DIR, LoadLibraryExW,
    };

    let name = widestring::U16CString::from_str("wintun.dll").expect("the name has no NUL");
    // SAFETY: The name is NUL-terminated and live for the call, which only reads it; the reserved
    // file handle is null.
    let module = unsafe {
        LoadLibraryExW(
            name.as_ptr(),
            ptr::null_mut(),
            LOAD_LIBRARY_SEARCH_APPLICATION_DIR,
        )
    };
    if module.is_null() {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

#[cfg(target_os = "macos")]
fn open_utun() -> io::Result<(OwnedFd, String)> {
    let fd = socket(
        AddressFamily::System,
        SockType::Datagram,
        SockFlag::empty(),
        SockProtocol::KextControl,
    )?;
    let id = SysControlAddr::from_name(fd.as_raw_fd(), UTUN_CONTROL_NAME, 0)?.id();
    for unit in 0..255 {
        if connect(fd.as_raw_fd(), &SysControlAddr::new(id, unit + 1)).is_ok() {
            return Ok((fd, format!("utun{unit}")));
        }
    }
    Err(io::Error::last_os_error())
}

/// Opens the session's tunnel device and gives it to openconnect.
#[cfg(target_os = "macos")]
fn open_device(callbacks: &Callbacks<'_>, vpninfo: *mut OpenConnectInfo) -> Result<String, String> {
    let (fd, name) = open_utun().map_err(|error| format!("utun cannot be opened: {error}"))?;
    let raw = fd.as_raw_fd();
    callbacks
        .tun
        .set(fd)
        .expect("openconnect sets up a session's tunnel once");
    // SAFETY: The session is live; the callbacks keep the device open until after
    // openconnect_vpninfo_free, and openconnect closes a tunnel device only for a vpnc-script,
    // which the session never sets.
    if unsafe { ffi::openconnect_setup_tun_fd(vpninfo, raw) } == 0 {
        Ok(name)
    } else {
        Err(format!("openconnect did not take {name}"))
    }
}

/// Has openconnect open the session's tunnel device.
#[cfg(windows)]
fn open_device(_: &Callbacks<'_>, vpninfo: *mut OpenConnectInfo) -> Result<String, String> {
    // SAFETY: The session is live; without a script or a name openconnect picks its own.
    if unsafe { ffi::openconnect_setup_tun_device(vpninfo, ptr::null(), ptr::null()) } != 0 {
        return Err("openconnect cannot set up the tunnel device".to_owned());
    }
    // SAFETY: The session is live; the name is null or NUL-terminated.
    unsafe { text(ffi::openconnect_get_ifname(vpninfo)) }
        .ok_or_else(|| "openconnect gave the tunnel device no name".to_owned())
}

/// The tunnel settings openconnect holds for the session.
///
/// # Safety
///
/// `vpninfo` must be a live session inside its `setup_tun` callback, while the settings stay as they
/// are.
unsafe fn ip_info(vpninfo: *mut OpenConnectInfo) -> IpInfo {
    let mut info: *const OcIpInfo = ptr::null();
    // SAFETY: The session is live; openconnect points `info` at its own settings.
    unsafe {
        ffi::openconnect_get_ip_info(vpninfo, &raw mut info, ptr::null_mut(), ptr::null_mut())
    };
    // SAFETY: The settings and their strings and lists stay as they are until the callback returns;
    // each string is null or NUL-terminated and each list null-terminated.
    unsafe {
        let info = &*info;
        IpInfo {
            address: text(info.addr),
            netmask: text(info.netmask),
            address6: text(info.addr6),
            netmask6: text(info.netmask6),
            dns: info.dns.iter().filter_map(|&server| text(server)).collect(),
            nbns: info
                .nbns
                .iter()
                .filter_map(|&server| text(server))
                .collect(),
            domain: text(info.domain),
            mtu: info.mtu,
            split_dns: routes(info.split_dns),
            split_includes: routes(info.split_includes),
            split_excludes: routes(info.split_excludes),
            gateway: text(info.gateway_addr),
        }
    }
}

/// # Safety
///
/// `pointer` must be null or a NUL-terminated string.
unsafe fn text(pointer: *const c_char) -> Option<String> {
    // SAFETY: The caller passes null or a NUL-terminated string.
    (!pointer.is_null()).then(|| {
        unsafe { CStr::from_ptr(pointer) }
            .to_string_lossy()
            .into_owned()
    })
}

/// # Safety
///
/// `entry` must be null or the start of a null-terminated list whose routes are NUL-terminated.
unsafe fn routes(mut entry: *const OcSplitInclude) -> Vec<String> {
    let mut routes = Vec::new();
    // SAFETY: The caller passes a null-terminated list of entries with NUL-terminated routes.
    while let Some(this) = unsafe { entry.as_ref() } {
        routes.extend(unsafe { text(this.route) });
        entry = this.next;
    }
    routes
}

/// # Safety
///
/// `privdata` must be the one `Session::new` gave openconnect, for a session that is live. The
/// callbacks may be reached from another session's thread, which they allow, as they are `Sync`.
unsafe fn callbacks<'a>(privdata: *mut c_void) -> &'a Callbacks<'a> {
    // SAFETY: The caller passes the privdata of a live session, whose callbacks outlive it.
    unsafe { &*privdata.cast::<Callbacks<'a>>() }
}

unsafe extern "C" fn validate_peer_cert(privdata: *mut c_void, _reason: *const c_char) -> c_int {
    // SAFETY: Called by openconnect with its privdata.
    let callbacks = unsafe { callbacks(privdata) };
    // SAFETY: The session is live during the callback; the hash is null or NUL-terminated.
    let hash = unsafe {
        text(ffi::openconnect_get_peer_cert_hash(
            callbacks.vpninfo.load(Ordering::SeqCst),
        ))
    };
    if hash.is_some_and(|hash| callbacks.handler.certificate(&hash)) {
        0
    } else {
        -ffi::EINVAL
    }
}

unsafe extern "C" fn process_auth_form(privdata: *mut c_void, form: *mut OcAuthForm) -> c_int {
    // SAFETY: Called by openconnect with its privdata.
    let callbacks = unsafe { callbacks(privdata) };
    // SAFETY: The form is live and the callback's own until it returns.
    let mut form = Form(unsafe { &mut *form });
    match callbacks.handler.auth_form(&mut form) {
        FormResult::Filled => ffi::OC_FORM_RESULT_OK,
        FormResult::Cancelled => ffi::OC_FORM_RESULT_CANCELLED,
        FormResult::Failed => ffi::OC_FORM_RESULT_ERR,
    }
}

unsafe extern "C" fn line(privdata: *mut c_void, level: c_int, text: *const c_char) {
    // SAFETY: Called by the shim with the privdata of a session openconnect holds: the session
    // that runs on this thread, or on Windows the session that last opened a Wintun adapter, from
    // another session's thread.
    let callbacks = unsafe { callbacks(privdata) };
    let level = if level == ffi::PRG_ERR {
        Level::Error
    } else {
        Level::Info
    };
    // SAFETY: The shim passes null or a NUL-terminated string.
    if let Some(text) = unsafe { self::text(text) } {
        for line in text.lines() {
            callbacks.handler.line(level, line);
        }
    }
}

unsafe extern "C" fn setup_tun(privdata: *mut c_void) {
    // SAFETY: Called by openconnect with its privdata.
    let callbacks = unsafe { callbacks(privdata) };
    let vpninfo = callbacks.vpninfo.load(Ordering::SeqCst);
    // SAFETY: openconnect calls the handler with the session live and its settings set.
    let settings = unsafe { ip_info(vpninfo) };
    let device = open_device(callbacks, vpninfo);
    callbacks.handler.tunnel(device, &settings);
}

#[cfg(test)]
mod tests;
