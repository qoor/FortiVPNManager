use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, Sender};

use fvm_common_base::protocol::{Credential, LogLevel, SessionId, SessionSettings};
use fvm_system_log::LogManager;
use fvm_system_openconnect::{
    self as openconnect, Commands, FieldKind, Form, FormResult, Handler, IpInfo, Level,
    RECONNECT_INTERVAL_MIN,
};

use super::{SessionEvent, TunnelFailure, VpnWork, tunnel};

/// How long openconnect tries DTLS, in seconds.
const DTLS_ATTEMPT_PERIOD: i32 = 60;
/// How long openconnect tries to reconnect after the tunnel drops, in seconds.
const RECONNECT_TIMEOUT: i32 = 0;
/// The name of the gateway's login form.
const LOGIN_FORM: &str = "_login";

/// Runs one session on the calling thread until it ends: the login, the tunnel and the main loop.
/// What it sees goes into `queue`; the OTP comes through `otp`, where none ends the wait for it.
/// The session's tunnel device is closed before its end is reported.
pub(super) fn run(
    session: SessionId,
    settings: &SessionSettings,
    commands: &Commands,
    otp: Receiver<Option<String>>,
    queue: &Sender<VpnWork>,
) {
    LogManager::record_helper(
        Some(session),
        LogLevel::Info,
        &format!("OpenConnect {}", openconnect::version()),
    );
    let link = Link {
        session,
        settings,
        otp: Mutex::new(otp),
        queue,
        forms: Mutex::default(),
        gateway_connected: AtomicBool::new(false),
    };
    let code = connect(&link, commands);
    link.report(SessionEvent::Ended(code));
}

fn connect(link: &Link<'_>, commands: &Commands) -> i32 {
    let session = match openconnect::Session::new(link, commands) {
        Ok(session) => session,
        Err(code) => return code,
    };
    let settings = link.settings;
    let url = format!(
        "https://{}:{}/{}",
        settings.host,
        settings.port,
        settings.realm.as_deref().unwrap_or_default()
    );
    let code = session.parse_url(&url);
    if code != 0 {
        return code;
    }
    let code = session.obtain_cookie();
    if code != 0 {
        return code;
    }
    link.report(SessionEvent::Authenticated);
    let code = session.make_cstp_connection();
    if code != 0 {
        return code;
    }
    if !settings.dtls || session.setup_dtls(DTLS_ATTEMPT_PERIOD) != 0 {
        session.disable_dtls();
    }
    session.mainloop(RECONNECT_TIMEOUT, RECONNECT_INTERVAL_MIN)
}

/// What a session's thread holds while openconnect runs the session.
struct Link<'a> {
    session: SessionId,
    settings: &'a SessionSettings,
    otp: Mutex<Receiver<Option<String>>>,
    queue: &'a Sender<VpnWork>,
    /// The kinds of form the gateway sent so far.
    forms: Mutex<Vec<Credential>>,
    gateway_connected: AtomicBool,
}

impl Link<'_> {
    /// The manager may be gone when the Helper stops, after it left a session running.
    fn report(&self, event: SessionEvent) {
        let _ = self.queue.send(VpnWork::Session(self.session, event));
    }

    fn helper_line(&self, level: LogLevel, text: &str) {
        LogManager::record_helper(Some(self.session), level, text);
    }

    fn vpn_lines(&self, level: LogLevel, text: &str) {
        for line in text.lines() {
            LogManager::record_vpn(self.session, level, line);
        }
    }
}

impl Handler for Link<'_> {
    fn certificate(&self, hash: &str) -> bool {
        if !self
            .settings
            .certificates
            .iter()
            .any(|trusted| trusted == hash)
        {
            self.report(SessionEvent::CertificateRejected(hash.to_owned()));
            return false;
        }
        if !self.gateway_connected.swap(true, Ordering::SeqCst) {
            self.report(SessionEvent::GatewayConnected);
        }
        true
    }

    fn auth_form(&self, form: &mut Form<'_>) -> FormResult {
        for (level, text) in [
            (LogLevel::Info, form.banner()),
            (LogLevel::Info, form.message()),
            (LogLevel::Error, form.error()),
        ] {
            if let Some(text) = text {
                self.vpn_lines(level, &text);
            }
        }
        let credential = form_credential(form.auth_id().as_deref());
        let mut forms = self.forms.lock().expect("no thread panicked with it");
        if forms.contains(&credential) {
            drop(forms);
            self.report(SessionEvent::CredentialsAskedAgain(credential));
            return FormResult::Cancelled;
        }
        forms.push(credential);
        drop(forms);
        let otp;
        let secret = match credential {
            Credential::Password => self.settings.password.as_str(),
            Credential::Otp => {
                self.report(SessionEvent::OtpPrompted);
                let Ok(Some(code)) = self.otp.lock().expect("no thread panicked with it").recv()
                else {
                    return FormResult::Cancelled;
                };
                self.helper_line(LogLevel::Info, "the OTP is given to the gateway");
                otp = code;
                otp.as_str()
            }
        };
        for mut field in form.fields() {
            let value = match field_value(field.kind(), field.name().as_deref(), field.ignored()) {
                FieldValue::Unchanged => continue,
                FieldValue::Username => self.settings.username.as_str(),
                FieldValue::Secret => secret,
            };
            if !field.set(value) {
                return FormResult::Failed;
            }
        }
        FormResult::Filled
    }

    fn line(&self, level: Level, text: &str) {
        let level = match level {
            Level::Info => LogLevel::Info,
            Level::Error => LogLevel::Error,
        };
        LogManager::record_vpn(self.session, level, text);
    }

    fn tunnel(&self, device: Result<String, String>, settings: &IpInfo) {
        let device = match device {
            Ok(device) => device,
            Err(reason) => {
                self.helper_line(
                    LogLevel::Error,
                    &format!("the tunnel device cannot be opened: {reason}"),
                );
                self.report(SessionEvent::TunnelSettingsReady(Err(
                    TunnelFailure::Device,
                )));
                return;
            }
        };
        let (setup, left_out) = tunnel::setup(self.session, device, settings);
        for line in &left_out {
            self.helper_line(LogLevel::Info, line);
        }
        self.report(SessionEvent::TunnelSettingsReady(
            setup.map_err(TunnelFailure::Settings),
        ));
    }
}

/// What a form asks for: the gateway's login form asks for the password, and its other forms for
/// the OTP.
fn form_credential(auth_id: Option<&str>) -> Credential {
    if auth_id == Some(LOGIN_FORM) {
        Credential::Password
    } else {
        Credential::Otp
    }
}

#[derive(PartialEq, Debug)]
enum FieldValue {
    Unchanged,
    Username,
    /// The password or the OTP, as the form asks.
    Secret,
}

/// What goes into a field: the username into a text field named for it, the password or the OTP
/// into a password field, and nothing into the others or into one openconnect fills in itself.
fn field_value(kind: FieldKind, name: Option<&str>, ignored: bool) -> FieldValue {
    if ignored {
        return FieldValue::Unchanged;
    }
    let named = |prefix: &str| {
        name.and_then(|name| name.get(..prefix.len()))
            .is_some_and(|start| start.eq_ignore_ascii_case(prefix))
    };
    match kind {
        FieldKind::Text if named("user") || named("uname") => FieldValue::Username,
        FieldKind::Password => FieldValue::Secret,
        _ => FieldValue::Unchanged,
    }
}

#[cfg(test)]
mod tests;
