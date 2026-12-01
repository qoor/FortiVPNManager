use std::ffi::{c_char, c_int, c_uint, c_void};

#[cfg(unix)]
pub(crate) type CmdSocket = c_int;
#[cfg(windows)]
pub(crate) type CmdSocket = usize;
#[cfg(unix)]
pub(crate) const CMD_PIPE_ERR: CmdSocket = -1;
#[cfg(windows)]
pub(crate) const CMD_PIPE_ERR: CmdSocket = usize::MAX;

pub(crate) const PRG_ERR: c_int = 0;
pub(crate) const PRG_INFO: c_int = 1;
pub(crate) const OC_FORM_OPT_TEXT: c_int = 1;
pub(crate) const OC_FORM_OPT_PASSWORD: c_int = 2;
pub(crate) const OC_FORM_OPT_IGNORE: c_uint = 0x0001;
pub(crate) const OC_FORM_RESULT_ERR: c_int = -1;
pub(crate) const OC_FORM_RESULT_OK: c_int = 0;
pub(crate) const OC_FORM_RESULT_CANCELLED: c_int = 1;
pub(crate) const OC_CMD_CANCEL: u8 = b'x';
pub(crate) const OC_CMD_DETACH: u8 = b'd';
pub(crate) const EIO: c_int = 5;
pub(crate) const EINVAL: c_int = 22;

#[repr(C)]
pub(crate) struct OpenConnectInfo {
    _opaque: [u8; 0],
}

#[repr(C)]
pub(crate) struct OcFormOpt {
    pub(crate) next: *mut OcFormOpt,
    pub(crate) kind: c_int,
    pub(crate) name: *mut c_char,
    _label: *mut c_char,
    _value: *mut c_char,
    pub(crate) flags: c_uint,
    _reserved: *mut c_void,
}

#[repr(C)]
pub(crate) struct OcAuthForm {
    pub(crate) banner: *mut c_char,
    pub(crate) message: *mut c_char,
    pub(crate) error: *mut c_char,
    pub(crate) auth_id: *mut c_char,
    _method: *mut c_char,
    _action: *mut c_char,
    pub(crate) opts: *mut OcFormOpt,
    _authgroup_opt: *mut c_void,
    _authgroup_selection: c_int,
}

#[repr(C)]
pub(crate) struct OcSplitInclude {
    pub(crate) route: *const c_char,
    pub(crate) next: *const OcSplitInclude,
}

#[repr(C)]
pub(crate) struct OcIpInfo {
    pub(crate) addr: *const c_char,
    pub(crate) netmask: *const c_char,
    pub(crate) addr6: *const c_char,
    pub(crate) netmask6: *const c_char,
    pub(crate) dns: [*const c_char; 3],
    pub(crate) nbns: [*const c_char; 3],
    pub(crate) domain: *const c_char,
    _proxy_pac: *const c_char,
    pub(crate) mtu: c_int,
    pub(crate) split_dns: *const OcSplitInclude,
    pub(crate) split_includes: *const OcSplitInclude,
    pub(crate) split_excludes: *const OcSplitInclude,
    pub(crate) gateway_addr: *const c_char,
}

pub(crate) type ValidatePeerCert = unsafe extern "C" fn(*mut c_void, *const c_char) -> c_int;
pub(crate) type ProcessAuthForm = unsafe extern "C" fn(*mut c_void, *mut OcAuthForm) -> c_int;
pub(crate) type Progress = unsafe extern "C" fn(*mut c_void, c_int, *const c_char, ...);
pub(crate) type Notify = unsafe extern "C" fn(*mut c_void);
pub(crate) type Line = unsafe extern "C" fn(*mut c_void, c_int, *const c_char);

#[cfg_attr(windows, link(name = "libopenconnect-5", kind = "raw-dylib"))]
unsafe extern "C" {
    pub(crate) fn openconnect_init_ssl() -> c_int;
    pub(crate) fn openconnect_get_version() -> *const c_char;
    pub(crate) fn openconnect_vpninfo_new(
        useragent: *const c_char,
        validate_peer_cert: Option<ValidatePeerCert>,
        write_new_config: *const c_void,
        process_auth_form: Option<ProcessAuthForm>,
        progress: Option<Progress>,
        privdata: *mut c_void,
    ) -> *mut OpenConnectInfo;
    pub(crate) fn openconnect_vpninfo_free(vpninfo: *mut OpenConnectInfo);
    pub(crate) fn openconnect_set_loglevel(vpninfo: *mut OpenConnectInfo, level: c_int);
    pub(crate) fn openconnect_set_protocol(
        vpninfo: *mut OpenConnectInfo,
        protocol: *const c_char,
    ) -> c_int;
    pub(crate) fn openconnect_set_system_trust(vpninfo: *mut OpenConnectInfo, val: c_uint);
    pub(crate) fn openconnect_parse_url(vpninfo: *mut OpenConnectInfo, url: *const c_char)
    -> c_int;
    pub(crate) fn openconnect_setup_cmd_pipe(vpninfo: *mut OpenConnectInfo) -> CmdSocket;
    pub(crate) fn openconnect_obtain_cookie(vpninfo: *mut OpenConnectInfo) -> c_int;
    pub(crate) fn openconnect_get_peer_cert_hash(vpninfo: *mut OpenConnectInfo) -> *const c_char;
    pub(crate) fn openconnect_set_option_value(opt: *mut OcFormOpt, value: *const c_char) -> c_int;
    pub(crate) fn openconnect_make_cstp_connection(vpninfo: *mut OpenConnectInfo) -> c_int;
    pub(crate) fn openconnect_setup_dtls(
        vpninfo: *mut OpenConnectInfo,
        attempt_period: c_int,
    ) -> c_int;
    pub(crate) fn openconnect_disable_dtls(vpninfo: *mut OpenConnectInfo) -> c_int;
    pub(crate) fn openconnect_set_setup_tun_handler(
        vpninfo: *mut OpenConnectInfo,
        handler: Option<Notify>,
    );
    #[cfg(target_os = "macos")]
    pub(crate) fn openconnect_setup_tun_fd(vpninfo: *mut OpenConnectInfo, tun_fd: c_int) -> c_int;
    #[cfg(windows)]
    pub(crate) fn openconnect_setup_tun_device(
        vpninfo: *mut OpenConnectInfo,
        vpnc_script: *const c_char,
        ifname: *const c_char,
    ) -> c_int;
    #[cfg(windows)]
    pub(crate) fn openconnect_get_ifname(vpninfo: *mut OpenConnectInfo) -> *const c_char;
    pub(crate) fn openconnect_get_ip_info(
        vpninfo: *mut OpenConnectInfo,
        info: *mut *const OcIpInfo,
        cstp_options: *mut *const c_void,
        dtls_options: *mut *const c_void,
    ) -> c_int;
    pub(crate) fn openconnect_mainloop(
        vpninfo: *mut OpenConnectInfo,
        reconnect_timeout: c_int,
        reconnect_interval: c_int,
    ) -> c_int;
}

unsafe extern "C" {
    pub(crate) fn fvm_oc_progress(privdata: *mut c_void, level: c_int, fmt: *const c_char, ...);
    pub(crate) fn fvm_oc_set_line(line: Line);
}
