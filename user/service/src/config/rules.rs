use std::net::Ipv4Addr;
use std::ops::RangeInclusive;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use fvm_common_base::protocol::{Ipv4Network, RuleList};
use fvm_common_base::validation::{check_list, host_problem, is_pin, text_problem};
use fvm_user_protocol::ui::{
    ConnectionSettings, ContentError, ContentErrorKind, ExceptionRules, ExistingSettingsFailure,
    FileError, LoadedExistingSettings, Minutes, OpenAtLogin, OsError, OtpMethod, OtpSettings,
    Position, RowProblem, RowProblemKind, SaveFailureReason, Schedule, SettingChange, Settings,
    SettingsError, SettingsWarning, SettingsWarningKind, TimeOfDay, ValueKind, ValueProblem,
    VpnSettings, Weekday,
};
use saphyr_parser::ScalarStyle;

use super::file::{FileContent, PathFacts};
use super::migration::ExistingClientSettings;
use super::storage::OldLocation;
use super::syntax::{self, Kind, Node, Tree, disallowed_in_value, scalar_text};

/// The `schema_version` this build reads and writes.
pub(super) const SCHEMA_VERSION: i64 = 1;
/// The port of a server field without one, and of a file without `vpn.port`.
pub(super) const DEFAULT_PORT: u16 = 443;
pub(super) const PORTS: RangeInclusive<i64> = 1..=65_535;
pub(super) const SESSION_MAX_MINUTES: RangeInclusive<i64> = 10..=1440;
/// Also less than the session's maximum minutes.
pub(super) const MARGIN_MINUTES: RangeInclusive<i64> = 1..=60;
pub(super) const AWAY_MINUTES: RangeInclusive<i64> = 1..=1440;
/// The most gateway certificates the settings keep, newest first.
pub(super) const MAX_CERTIFICATE_PINS: usize = 4;
/// The spellings config.yaml writes, in the order the settings keep them.
pub(super) const OTP_METHODS: [(&str, OtpMethod); 2] = [
    ("imap", OtpMethod::Imap),
    ("gmail_api", OtpMethod::GmailApi),
];
/// The spellings config.yaml writes, in the order the settings keep them.
pub(super) const WEEKDAYS: [(&str, Weekday); 7] = [
    ("mon", Weekday::Mon),
    ("tue", Weekday::Tue),
    ("wed", Weekday::Wed),
    ("thu", Weekday::Thu),
    ("fri", Weekday::Fri),
    ("sat", Weekday::Sat),
    ("sun", Weekday::Sun),
];
/// How long after the last notice of a change config.yaml is checked.
const QUIET: Duration = Duration::from_millis(100);
/// How long after the first notice of a change config.yaml is checked at the latest.
const LONGEST_WAIT: Duration = Duration::from_secs(2);

/// The settings config.yaml holds, every value within its rules.
#[derive(Clone, PartialEq, Eq)]
#[cfg_attr(test, derive(Debug))]
pub(super) struct FileSettings {
    pub vpn: FileVpn,
    pub otp: FileOtp,
    pub connection: FileConnection,
    pub exception_rules: FileExceptionRules,
}

#[derive(Clone, PartialEq, Eq)]
#[cfg_attr(test, derive(Debug))]
pub(super) struct FileVpn {
    /// The gateway's host name or IPv4 address; empty when not set.
    pub host: String,
    pub port: u16,
    /// Empty when not set.
    pub username: String,
    pub dtls: bool,
    /// At most `MAX_CERTIFICATE_PINS`, newest first, each once.
    pub trusted_cert_pins: Vec<String>,
}

#[derive(Clone, PartialEq, Eq)]
#[cfg_attr(test, derive(Debug))]
pub(super) struct FileOtp {
    /// Empty when not set.
    pub gmail_address: String,
    pub method: OtpMethod,
}

#[derive(Clone, PartialEq, Eq)]
#[cfg_attr(test, derive(Debug))]
pub(super) struct FileConnection {
    pub auto_connect_on_launch: bool,
    pub session_max_minutes: i64,
    pub proactive_reconnect: bool,
    /// Less than `session_max_minutes`.
    pub proactive_margin_minutes: i64,
    pub schedule: FileSchedule,
}

#[derive(Clone, PartialEq, Eq)]
#[cfg_attr(test, derive(Debug))]
pub(super) struct FileSchedule {
    pub enabled: bool,
    /// Monday first, without repeats.
    pub days: Vec<Weekday>,
    /// Earlier than `end`.
    pub start: TimeOfDay,
    pub end: TimeOfDay,
    pub away_minutes: i64,
}

/// The exception rules: no list holds a row twice, and every list passes the common check.
#[derive(Clone, PartialEq, Eq)]
#[cfg_attr(test, derive(Debug))]
pub(super) struct FileExceptionRules {
    pub networks: Vec<Ipv4Network>,
    /// None of them is the IPv4 address `vpn.host` is written as.
    pub targets: Vec<Ipv4Network>,
}

/// The settings of a file without a key: none of the account values set, the schedule off on
/// Monday to Friday from 09:00 to 18:00, and no exception rules.
impl Default for FileSettings {
    fn default() -> Self {
        Self {
            vpn: FileVpn {
                host: String::new(),
                port: DEFAULT_PORT,
                username: String::new(),
                dtls: false,
                trusted_cert_pins: Vec::new(),
            },
            otp: FileOtp {
                gmail_address: String::new(),
                method: OtpMethod::GmailApi,
            },
            connection: FileConnection {
                auto_connect_on_launch: true,
                session_max_minutes: 180,
                proactive_reconnect: true,
                proactive_margin_minutes: 5,
                schedule: FileSchedule {
                    enabled: false,
                    days: vec![
                        Weekday::Mon,
                        Weekday::Tue,
                        Weekday::Wed,
                        Weekday::Thu,
                        Weekday::Fri,
                    ],
                    start: TimeOfDay { hour: 9, minute: 0 },
                    end: TimeOfDay {
                        hour: 18,
                        minute: 0,
                    },
                    away_minutes: 120,
                },
            },
            exception_rules: FileExceptionRules {
                networks: Vec::new(),
                targets: Vec::new(),
            },
        }
    }
}

/// What config.yaml was found to hold.
#[cfg_attr(test, derive(Debug, PartialEq, Eq))]
pub(super) enum Reading {
    /// There is no file: the default settings.
    Absent,
    /// The file passes: its settings, and what was ignored or noticed in it, in file order.
    Good {
        settings: FileSettings,
        warnings: Vec<SettingsWarning>,
    },
    /// The file cannot be read, or its content breaks a rule. The warnings are those about the
    /// file itself.
    Bad {
        error: SettingsError,
        warnings: Vec<SettingsWarning>,
    },
}

/// What a change does to config.yaml.
#[cfg_attr(test, derive(Debug, PartialEq, Eq))]
pub(super) enum Update {
    /// The settings stay as the file holds them: nothing is written.
    Unchanged(FileSettings),
    /// The settings to write.
    Write(FileSettings),
}

/// The notices of a change the OS told of, while they wait for config.yaml to be checked.
#[derive(Clone, Copy)]
#[cfg_attr(test, derive(Debug, PartialEq, Eq))]
pub(super) struct Burst {
    pub first: Instant,
    pub latest: Instant,
}

/// What is watched for changes of config.yaml.
#[derive(Clone, PartialEq, Eq)]
#[cfg_attr(test, derive(Debug))]
pub(super) struct WatchTargets {
    /// The folders to watch, each without its subfolders.
    pub folders: Vec<PathBuf>,
    /// The paths whose notices matter: config.yaml, or its folder while that is missing, and the
    /// file a config.yaml that is a symbolic link leads to.
    pub paths: Vec<PathBuf>,
}

/// Judges what the file read found: no file gives the default settings; the content is read by the
/// strict rules into settings, or into the first rule it breaks with its place; a file whose
/// permissions are loose adds a warning.
pub(super) fn read(found: Result<Option<FileContent>, FileError>) -> Reading {
    let content = match found {
        Ok(None) => return Reading::Absent,
        Ok(Some(content)) => content,
        Err(error) => {
            return Reading::Bad {
                error: SettingsError::File(error),
                warnings: Vec::new(),
            };
        }
    };
    let file_warnings: Vec<SettingsWarning> = content
        .loose_mode
        .map(|mode| SettingsWarning {
            position: None,
            kind: SettingsWarningKind::LoosePermissions { mode },
        })
        .into_iter()
        .collect();
    match syntax::parse(&content.bytes).and_then(|tree| read_tree(&tree)) {
        Ok((settings, warnings)) => Reading::Good {
            settings,
            warnings: [file_warnings, warnings].concat(),
        },
        Err(error) => Reading::Bad {
            error: SettingsError::Content(error),
            warnings: file_warnings,
        },
    }
}

/// Puts `change` into the settings of `reading`, the file as it is now.
///
/// A change of opening at login, and a value the same as the file's, leave the settings unchanged.
/// A new server host or port clears the trusted certificates.
///
/// # Errors
///
/// Returns why the change cannot be saved: the file has an error, a newer app wrote it, the value
/// breaks a rule, or rows of a list do (every such row).
pub(super) fn save(reading: &Reading, change: &SettingChange) -> Result<Update, SaveFailureReason> {
    let base = base(reading)?;
    let mut settings = base.clone();
    apply(&mut settings, change)?;
    Ok(update(base, settings))
}

/// Puts the values `found` in an existing VPN client's settings into the settings of `reading`,
/// by the rules for saving. Values the client does not hold keep the current ones. For another
/// server the trusted certificates are cleared and the client's put in; for the same server the
/// client's go in front, and the newest `MAX_CERTIFICATE_PINS` are kept.
///
/// # Errors
///
/// Returns that the client's settings hold no server address, or why the values cannot be saved.
pub(super) fn import(
    reading: &Reading,
    found: &ExistingClientSettings,
) -> Result<Update, ExistingSettingsFailure> {
    let Some(host) = &found.host else {
        return Err(ExistingSettingsFailure::NoServerAddress);
    };
    let base = base(reading).map_err(ExistingSettingsFailure::Save)?;
    let value_failure = |problem| ExistingSettingsFailure::Save(SaveFailureReason::Value(problem));
    let mut settings = base.clone();
    put_server(&mut settings, host, found.port).map_err(value_failure)?;
    if let Some(username) = &found.username {
        settings.vpn.username = account_text(username).map_err(value_failure)?;
    }
    settings.vpn.trusted_cert_pins =
        merged_pins(&found.certificate_pins, &settings.vpn.trusted_cert_pins);
    Ok(update(base, settings))
}

/// What loading `found` put in `settings`, the settings after the load.
pub(super) fn loaded_existing(
    found: &ExistingClientSettings,
    settings: &FileSettings,
) -> LoadedExistingSettings {
    LoadedExistingSettings {
        source: found.source.clone(),
        host: settings.vpn.host.clone(),
        port: settings.vpn.port,
        username: settings.vpn.username.clone(),
        password_found: found.password.is_some(),
        certificate_count: settings.vpn.trusted_cert_pins.len(),
        ignored_keys: found.ignored_keys.clone(),
    }
}

/// Why a change was not saved when config.yaml could not be written: the OS's error, or a file
/// that turned into something that is not a regular file meanwhile.
pub(super) fn write_failure(error: FileError) -> SaveFailureReason {
    match error {
        FileError::Os(error) => SaveFailureReason::Write(error),
        FileError::NotRegularFile | FileError::DanglingSymlink => SaveFailureReason::FileHasError,
    }
}

/// The settings as the UI shows them: the server field without `:443`, a host in the exception
/// rule rows without `/32`, and the minutes with their ranges.
pub(super) fn view(
    settings: &FileSettings,
    open_at_login: OpenAtLogin,
    file_has_error: bool,
) -> Settings {
    let vpn = &settings.vpn;
    let connection = &settings.connection;
    let schedule = &connection.schedule;
    let rules = &settings.exception_rules;
    let rows = |entries: &[Ipv4Network]| -> Vec<String> {
        entries.iter().map(|&entry| entry_text(entry)).collect()
    };
    Settings {
        vpn: VpnSettings {
            host: vpn.host.clone(),
            port: vpn.port,
            server_text: if vpn.port == DEFAULT_PORT {
                vpn.host.clone()
            } else {
                format!("{}:{}", vpn.host, vpn.port)
            },
            username: vpn.username.clone(),
            dtls: vpn.dtls,
            trusted_cert_pins: vpn.trusted_cert_pins.clone(),
        },
        otp: OtpSettings {
            gmail_address: settings.otp.gmail_address.clone(),
            method: settings.otp.method,
        },
        connection: ConnectionSettings {
            auto_connect_on_launch: connection.auto_connect_on_launch,
            session_max_minutes: minutes_view(connection.session_max_minutes, SESSION_MAX_MINUTES),
            proactive_reconnect: connection.proactive_reconnect,
            proactive_margin_minutes: minutes_view(
                connection.proactive_margin_minutes,
                MARGIN_MINUTES,
            ),
            schedule: Schedule {
                enabled: schedule.enabled,
                days: schedule.days.clone(),
                start: schedule.start,
                end: schedule.end,
                away_minutes: minutes_view(schedule.away_minutes, AWAY_MINUTES),
            },
        },
        exception_rules: ExceptionRules {
            networks: rules.networks.clone(),
            targets: rules.targets.clone(),
            network_rows: rows(&rules.networks),
            target_rows: rows(&rules.targets),
        },
        open_at_login,
        file_has_error,
    }
}

/// The text of an exception rule entry, the same in config.yaml and in the rows the UI shows: a
/// host without `/32`, such as `10.1.2.3`, and a network with its prefix, such as `10.1.0.0/16`.
pub(super) fn entry_text(entry: Ipv4Network) -> String {
    if entry.prefix_length() == 32 {
        entry.address().to_string()
    } else {
        format!("{}/{}", entry.address(), entry.prefix_length())
    }
}

/// Whether the settings of an existing VPN client are loaded at start: there is no config.yaml,
/// and none stays at the old location.
pub(super) fn imports_at_start(reading: &Reading, old_location: &OldLocation) -> bool {
    matches!(reading, Reading::Absent) && !matches!(old_location, OldLocation::MoveFailed { .. })
}

/// Whether the OS opens the app at login, as the UI shows it: unavailable for a copy that is not
/// the installed one, otherwise the OS's `state`.
pub(super) fn open_at_login(installed_copy: bool, state: OpenAtLogin) -> OpenAtLogin {
    if installed_copy {
        state
    } else {
        OpenAtLogin::Unavailable
    }
}

/// Whether the app is registered to open at login at start: the installed copy that was never
/// registered.
pub(super) fn registers_at_start(open_at_login: OpenAtLogin, registered: bool) -> bool {
    open_at_login != OpenAtLogin::Unavailable && !registered
}

/// Whether turning opening at login on or off, as `wanted`, succeeded, by the OS's `state` read
/// after the `attempt`.
///
/// # Errors
///
/// Returns the attempt's OS error when the state is not the one wanted.
pub(super) fn open_at_login_outcome(
    wanted: bool,
    state: OpenAtLogin,
    attempt: Result<(), OsError>,
) -> Result<(), OsError> {
    let reached = match state {
        OpenAtLogin::On { .. } => wanted,
        OpenAtLogin::Off => !wanted,
        OpenAtLogin::Unavailable => false,
    };
    if reached {
        return Ok(());
    }
    attempt.and(Err(OsError {
        code: None,
        text: String::new(),
    }))
}

/// The notices waiting for the check after one more notice at `now`.
pub(super) fn note_notice(burst: Option<Burst>, now: Instant) -> Burst {
    Burst {
        first: burst.map_or(now, |burst| burst.first),
        latest: now,
    }
}

/// When config.yaml is checked: `QUIET` after the last notice, but no later than `LONGEST_WAIT`
/// after the first.
pub(super) fn check_time(burst: Burst) -> Instant {
    (burst.latest + QUIET).min(burst.first + LONGEST_WAIT)
}

/// What is watched for config.yaml at `config_path`, by `facts` about the file system: its
/// folder, or the folder's parent while the folder is missing, never higher; and the folder of the
/// file a config.yaml that is a symbolic link leads to. Nothing is watched when neither the folder
/// nor its parent is there.
pub(super) fn watch_targets(config_path: &Path, facts: &PathFacts) -> WatchTargets {
    let mut targets = WatchTargets {
        folders: Vec::new(),
        paths: Vec::new(),
    };
    if let Some(folder) = &facts.folder {
        let name = config_path
            .file_name()
            .expect("config.yaml's path ends in its name");
        targets.folders.push(folder.clone());
        targets.paths.push(folder.join(name));
        if let Some(file) = &facts.file {
            if !targets.paths.contains(file) {
                targets.paths.push(file.clone());
            }
            if let Some(file_folder) = file.parent()
                && !targets.folders.iter().any(|watched| watched == file_folder)
            {
                targets.folders.push(file_folder.to_path_buf());
            }
        }
    } else if let Some(parent) = &facts.parent {
        let name = config_path
            .parent()
            .and_then(Path::file_name)
            .expect("config.yaml's folder has a name");
        targets.folders.push(parent.clone());
        targets.paths.push(parent.join(name));
    }
    targets
}

/// Whether a notice about `paths`, as the OS's watch gave them, may mean that config.yaml
/// changed: one of them is one of the paths of `targets`.
pub(super) fn notice_matters(paths: &[PathBuf], targets: &WatchTargets) -> bool {
    paths.iter().any(|path| targets.paths.contains(path))
}

/// The settings a change starts from: the defaults when there is no file.
///
/// # Errors
///
/// Returns that the file has an error, or was written by a newer app.
fn base(reading: &Reading) -> Result<FileSettings, SaveFailureReason> {
    match reading {
        Reading::Absent => Ok(FileSettings::default()),
        Reading::Good { settings, .. } => Ok(settings.clone()),
        Reading::Bad {
            error:
                SettingsError::Content(ContentError {
                    kind: ContentErrorKind::NewerSchemaVersion { .. },
                    ..
                }),
            ..
        } => Err(SaveFailureReason::NewerSchemaVersion),
        Reading::Bad { .. } => Err(SaveFailureReason::FileHasError),
    }
}

fn update(base: FileSettings, settings: FileSettings) -> Update {
    if settings == base {
        Update::Unchanged(base)
    } else {
        Update::Write(settings)
    }
}

/// Puts the value of `change` into `settings`, keeping every other value.
///
/// # Errors
///
/// Returns the first rule the value breaks, or every row of a list that breaks one.
fn apply(settings: &mut FileSettings, change: &SettingChange) -> Result<(), SaveFailureReason> {
    let connection = &mut settings.connection;
    match change {
        SettingChange::Server(text) => {
            let (host, port) = server_field(text).map_err(SaveFailureReason::Value)?;
            put_server(settings, host, port).map_err(SaveFailureReason::Value)?;
        }
        SettingChange::Username(text) => {
            settings.vpn.username = account_text(text).map_err(SaveFailureReason::Value)?;
        }
        SettingChange::GmailAddress(text) => {
            settings.otp.gmail_address = account_text(text).map_err(SaveFailureReason::Value)?;
        }
        SettingChange::OtpMethod(method) => settings.otp.method = *method,
        SettingChange::AutoConnectOnLaunch(on) => connection.auto_connect_on_launch = *on,
        SettingChange::SessionMaxMinutes(session) => {
            let session = within(*session, SESSION_MAX_MINUTES)?;
            let margin = connection.proactive_margin_minutes;
            if margin >= session {
                return Err(SaveFailureReason::Value(
                    ValueProblem::MarginNotLessThanSession { margin, session },
                ));
            }
            connection.session_max_minutes = session;
        }
        SettingChange::ProactiveReconnect(on) => connection.proactive_reconnect = *on,
        SettingChange::ProactiveMarginMinutes(margin) => {
            let margin = within(*margin, MARGIN_MINUTES)?;
            let session = connection.session_max_minutes;
            if margin >= session {
                return Err(SaveFailureReason::Value(
                    ValueProblem::MarginNotLessThanSession { margin, session },
                ));
            }
            connection.proactive_margin_minutes = margin;
        }
        SettingChange::Schedule(on) => connection.schedule.enabled = *on,
        SettingChange::ScheduleDay { day, selected } => {
            let schedule = &mut connection.schedule;
            schedule.days = WEEKDAYS
                .iter()
                .map(|&(_, weekday)| weekday)
                .filter(|weekday| {
                    if weekday == day {
                        *selected
                    } else {
                        schedule.days.contains(weekday)
                    }
                })
                .collect();
        }
        SettingChange::ScheduleHours { start, end } => {
            if [start, end]
                .iter()
                .any(|time| time.hour > 23 || time.minute > 59)
            {
                return Err(SaveFailureReason::Value(ValueProblem::InvalidTime));
            }
            if minutes(*start) >= minutes(*end) {
                return Err(SaveFailureReason::Value(ValueProblem::EndNotAfterStart {
                    start: *start,
                    end: *end,
                }));
            }
            connection.schedule.start = *start;
            connection.schedule.end = *end;
        }
        SettingChange::AwayMinutes(away) => {
            connection.schedule.away_minutes = within(*away, AWAY_MINUTES)?;
        }
        SettingChange::ExceptionNetworks(rows) => {
            settings.exception_rules.networks =
                rule_rows(rows, RuleList::Networks, None).map_err(SaveFailureReason::Rows)?;
        }
        SettingChange::ExceptionTargets(rows) => {
            let server = server_target(&settings.vpn.host);
            settings.exception_rules.targets =
                rule_rows(rows, RuleList::Targets, server).map_err(SaveFailureReason::Rows)?;
        }
        SettingChange::OpenAtLogin(_) => {}
    }
    Ok(())
}

/// The host and port of the server field: `host` or `host:port`, split at the last `:`. Text
/// holding `/` is the host as a whole.
///
/// # Errors
///
/// Returns that the port is not a number in `PORTS`.
fn server_field(text: &str) -> Result<(&str, u16), ValueProblem> {
    match text.rsplit_once(':') {
        Some((host, port)) if !text.contains('/') => {
            let port = port
                .parse::<i64>()
                .ok()
                .filter(|port| PORTS.contains(port))
                .and_then(|port| u16::try_from(port).ok())
                .ok_or(ValueProblem::InvalidPort)?;
            Ok((host, port))
        }
        _ => Ok((text, DEFAULT_PORT)),
    }
}

/// Puts the server's `host` and `port` into `settings`, clearing the trusted certificates when
/// either is new. An empty host is not set and not checked.
///
/// # Errors
///
/// Returns that the host is not a host name or IPv4 address, or that its IPv4 address is an
/// exception target.
fn put_server(settings: &mut FileSettings, host: &str, port: u16) -> Result<(), ValueProblem> {
    if !host.is_empty() {
        if let Some(problem) = host_problem(host) {
            return Err(ValueProblem::Host(problem));
        }
        if server_target(host)
            .is_some_and(|server| settings.exception_rules.targets.contains(&server))
        {
            return Err(ValueProblem::ServerIsExceptionTarget);
        }
    }
    let vpn = &mut settings.vpn;
    if vpn.host != host || vpn.port != port {
        vpn.trusted_cert_pins.clear();
    }
    host.clone_into(&mut vpn.host);
    vpn.port = port;
    Ok(())
}

/// The exception target a server written as an IPv4 address would be; none for a host name.
fn server_target(host: &str) -> Option<Ipv4Network> {
    host.parse::<Ipv4Addr>()
        .ok()
        .and_then(|address| Ipv4Network::new(address, 32))
}

/// A username or Gmail address as written; empty when not set.
///
/// # Errors
///
/// Returns that the text holds a control character, or a character config.yaml does not take in
/// a value.
fn account_text(text: &str) -> Result<String, ValueProblem> {
    if text.is_empty() {
        return Ok(String::new());
    }
    if let Some(problem) = text_problem(text) {
        return Err(ValueProblem::Text(problem));
    }
    if let Some(character) = disallowed_in_value(text) {
        return Err(ValueProblem::InvalidCharacter {
            scalar: u32::from(character),
        });
    }
    Ok(text.to_owned())
}

fn within(value: i64, range: RangeInclusive<i64>) -> Result<i64, SaveFailureReason> {
    if range.contains(&value) {
        Ok(value)
    } else {
        Err(SaveFailureReason::Value(ValueProblem::OutOfRange {
            minimum: *range.start(),
            maximum: *range.end(),
        }))
    }
}

/// The entries of the rows of an exception rule list, in row order.
///
/// # Errors
///
/// Returns every row that breaks a rule, in row order: a row that is not an entry, the VPN
/// `server`'s address, a row the same as an earlier one, and then what the common check refuses
/// in the other rows.
fn rule_rows(
    rows: &[String],
    list: RuleList,
    server: Option<Ipv4Network>,
) -> Result<Vec<Ipv4Network>, Vec<RowProblem>> {
    let mut problems = Vec::new();
    let mut entries: Vec<Ipv4Network> = Vec::new();
    let mut entry_rows: Vec<usize> = Vec::new();
    for (index, row) in rows.iter().enumerate() {
        let kind = match parse_entry(row) {
            None => RowProblemKind::Malformed,
            Some(entry) if Some(entry) == server => RowProblemKind::VpnServerAddress,
            Some(entry) if entries.contains(&entry) => RowProblemKind::Duplicate,
            Some(entry) => {
                entries.push(entry);
                entry_rows.push(index);
                continue;
            }
        };
        problems.push(RowProblem { index, kind });
    }
    problems.extend(
        check_list(list, &entries)
            .into_iter()
            .map(|refusal| RowProblem {
                index: entry_rows[refusal.index],
                kind: RowProblemKind::Rule(refusal.problem),
            }),
    );
    problems.sort_by_key(|problem| problem.index);
    if problems.is_empty() {
        Ok(entries)
    } else {
        Err(problems)
    }
}

/// An entry written `a.b.c.d`, which is `a.b.c.d/32`, or `a.b.c.d/n`: the address as
/// `Ipv4Addr` reads it, the prefix one or two digits without a leading zero, at most 32.
fn parse_entry(text: &str) -> Option<Ipv4Network> {
    let (address, prefix) = match text.split_once('/') {
        Some((address, prefix)) => (address, Some(prefix)),
        None => (text, None),
    };
    let address = address.parse::<Ipv4Addr>().ok()?;
    let prefix_length = match prefix {
        None => 32,
        Some(prefix) => {
            let plain = (1..=2).contains(&prefix.len())
                && prefix.bytes().all(|byte| byte.is_ascii_digit())
                && (prefix.len() == 1 || !prefix.starts_with('0'));
            if !plain {
                return None;
            }
            prefix.parse().ok()?
        }
    };
    Ipv4Network::new(address, prefix_length)
}

/// `found` in front of `current`, without repeats, the newest `MAX_CERTIFICATE_PINS`.
fn merged_pins(found: &[String], current: &[String]) -> Vec<String> {
    let mut merged: Vec<String> = Vec::with_capacity(MAX_CERTIFICATE_PINS);
    for pin in found.iter().chain(current) {
        if merged.len() == MAX_CERTIFICATE_PINS {
            break;
        }
        if !merged.contains(pin) {
            merged.push(pin.clone());
        }
    }
    merged
}

fn minutes_view(value: i64, range: RangeInclusive<i64>) -> Minutes {
    Minutes {
        value,
        minimum: *range.start(),
        maximum: *range.end(),
    }
}

fn minutes(time: TimeOfDay) -> u32 {
    u32::from(time.hour) * 60 + u32::from(time.minute)
}

/// Without repeats, Monday first.
fn normalized_days(days: &[Weekday]) -> Vec<Weekday> {
    WEEKDAYS
        .iter()
        .map(|&(_, day)| day)
        .filter(|day| days.contains(day))
        .collect()
}

type Pairs = [(usize, usize)];
/// The place in the file's list and the position of each entry of an exception rule list kept.
type EntryPlaces = Vec<(usize, Position)>;

/// Reads the document by the strict rules, in this order: the root, the schema version (a newer
/// app's file may break this version's rules), the structure (anchors, aliases, merge keys, tags,
/// complex keys) anywhere in the file, then the fields in file order, then the rules across
/// fields. An empty or null document holds the defaults.
///
/// # Errors
///
/// Returns the first rule the document breaks, with its place.
fn read_tree(tree: &Tree<'_>) -> Result<(FileSettings, Vec<SettingsWarning>), ContentError> {
    let Some(root) = tree.root().filter(|root| !is_null(root)) else {
        return Ok((FileSettings::default(), Vec::new()));
    };
    let Kind::Mapping(pairs) = &root.kind else {
        let kind = if root.anchored {
            ContentErrorKind::AnchorOrAlias
        } else {
            ContentErrorKind::RootNotMapping
        };
        return Err(problem(kind, root));
    };
    let version = pairs
        .iter()
        .find(|&&(key, _)| scalar_text(tree.node(key)) == Some("schema_version"));
    if let Some(&(_, version)) = version {
        check_schema_version(tree.node(version))?;
    }
    check_structure(tree, root)?;
    let mut fields = Fields {
        tree,
        warnings: Vec::new(),
        margin_position: None,
        start_position: None,
        end_position: None,
        target_places: Vec::new(),
    };
    let settings = fields.root(pairs)?;
    Ok((settings, fields.warnings))
}

fn check_schema_version(node: &Node<'_>) -> Result<(), ContentError> {
    const PATH: &str = "schema_version";
    if node.anchored {
        return Err(problem(ContentErrorKind::AnchorOrAlias, node));
    }
    if !matches!(node.kind, Kind::Scalar { .. }) {
        return Err(type_mismatch(PATH, ValueKind::Integer, node));
    }
    if node.tag.is_some() {
        return Ok(());
    }
    let Some(raw) = integer_text(node, PATH)? else {
        return Ok(());
    };
    match raw.parse::<i64>() {
        Ok(version) if version > SCHEMA_VERSION => Err(problem(
            ContentErrorKind::NewerSchemaVersion { version },
            node,
        )),
        Ok(SCHEMA_VERSION) => Ok(()),
        _ => Err(out_of_range(
            PATH,
            raw,
            SCHEMA_VERSION..=SCHEMA_VERSION,
            node,
        )),
    }
}

/// Checks the structure in file order, without recursion. Keys may carry a tag; keys are read by
/// their text.
fn check_structure(tree: &Tree<'_>, root: &Node<'_>) -> Result<(), ContentError> {
    let mut pending: Vec<(&Node<'_>, bool)> = vec![(root, false)];
    while let Some((node, is_key)) = pending.pop() {
        if node.anchored {
            return Err(problem(ContentErrorKind::AnchorOrAlias, node));
        }
        if is_key {
            match &node.kind {
                Kind::Scalar { text, style } if *style == ScalarStyle::Plain && text == "<<" => {
                    return Err(problem(ContentErrorKind::MergeKey, node));
                }
                Kind::Scalar { .. } => {}
                Kind::Sequence(_) | Kind::Mapping(_) | Kind::Alias => {
                    return Err(problem(ContentErrorKind::ComplexKey, node));
                }
            }
            continue;
        }
        if let Some(tag) = &node.tag {
            return Err(problem(
                ContentErrorKind::ExplicitTag { tag: tag.clone() },
                node,
            ));
        }
        match &node.kind {
            Kind::Mapping(pairs) => {
                for &(key, value) in pairs.iter().rev() {
                    pending.push((tree.node(value), false));
                    pending.push((tree.node(key), true));
                }
            }
            Kind::Sequence(items) => {
                pending.extend(items.iter().rev().map(|&item| (tree.node(item), false)));
            }
            Kind::Scalar { .. } | Kind::Alias => {}
        }
    }
    Ok(())
}

/// Reads the fields of a document that passed the structure check: keys are scalars, and there
/// are no anchors, aliases or tags.
struct Fields<'t, 'a> {
    tree: &'t Tree<'a>,
    warnings: Vec<SettingsWarning>,
    margin_position: Option<Position>,
    start_position: Option<Position>,
    end_position: Option<Position>,
    target_places: EntryPlaces,
}

impl<'t> Fields<'t, '_> {
    fn root(&mut self, pairs: &Pairs) -> Result<FileSettings, ContentError> {
        let mut settings = FileSettings::default();
        for &(key, value) in pairs {
            let value = self.tree.node(value);
            match self.key(key) {
                "schema_version" => {}
                "vpn" => self.vpn(value, &mut settings.vpn)?,
                "otp" => self.otp(value, &mut settings.otp)?,
                "connection" => self.connection(value, &mut settings.connection)?,
                "routes" => self.routes(value, &mut settings.exception_rules)?,
                _ => self.unknown_key(None, key),
            }
        }
        let connection = &settings.connection;
        let margin = connection.proactive_margin_minutes;
        let session = connection.session_max_minutes;
        if margin >= session {
            return Err(ContentError {
                position: self.margin_position.expect(
                    "a margin not less than a session of at least 10 minutes is the file's",
                ),
                kind: ContentErrorKind::MarginNotLessThanSession { margin, session },
            });
        }
        let schedule = &connection.schedule;
        if minutes(schedule.start) >= minutes(schedule.end) {
            return Err(ContentError {
                position: self
                    .end_position
                    .or(self.start_position)
                    .expect("a start not before the end has a time of the file's"),
                kind: ContentErrorKind::ScheduleEndNotAfterStart {
                    start: schedule.start,
                    end: schedule.end,
                },
            });
        }
        let server = server_target(&settings.vpn.host);
        if let Some(kept) = settings
            .exception_rules
            .targets
            .iter()
            .position(|&target| Some(target) == server)
        {
            let (index, position) = self.target_places[kept];
            return Err(ContentError {
                position,
                kind: ContentErrorKind::ExceptionRow {
                    list: RuleList::Targets,
                    problem: RowProblem {
                        index,
                        kind: RowProblemKind::VpnServerAddress,
                    },
                },
            });
        }
        Ok(settings)
    }

    fn vpn(&mut self, node: &Node<'_>, vpn: &mut FileVpn) -> Result<(), ContentError> {
        let Some(pairs) = section(node, "vpn")? else {
            return Ok(());
        };
        for &(key, value) in pairs {
            let value = self.tree.node(value);
            match self.key(key) {
                "host" => set(&mut vpn.host, host(value)?),
                "port" => set(
                    &mut vpn.port,
                    integer(value, "vpn.port", PORTS)?
                        .map(|port| u16::try_from(port).expect("a port in PORTS fits in u16")),
                ),
                "username" => set(
                    &mut vpn.username,
                    string(value, "vpn.username")?.map(str::to_owned),
                ),
                "dtls" => set(&mut vpn.dtls, boolean(value, "vpn.dtls")?),
                "trusted_cert_pins" => vpn.trusted_cert_pins = self.pins(value)?,
                _ => self.unknown_key(Some("vpn"), key),
            }
        }
        Ok(())
    }

    fn otp(&mut self, node: &Node<'_>, otp: &mut FileOtp) -> Result<(), ContentError> {
        let Some(pairs) = section(node, "otp")? else {
            return Ok(());
        };
        for &(key, value) in pairs {
            let value = self.tree.node(value);
            match self.key(key) {
                "gmail_address" => set(
                    &mut otp.gmail_address,
                    string(value, "otp.gmail_address")?.map(str::to_owned),
                ),
                "method" => set(&mut otp.method, choice(value, "otp.method", &OTP_METHODS)?),
                _ => self.unknown_key(Some("otp"), key),
            }
        }
        Ok(())
    }

    fn connection(
        &mut self,
        node: &Node<'_>,
        connection: &mut FileConnection,
    ) -> Result<(), ContentError> {
        let Some(pairs) = section(node, "connection")? else {
            return Ok(());
        };
        for &(key, value) in pairs {
            let value = self.tree.node(value);
            match self.key(key) {
                "auto_connect_on_launch" => set(
                    &mut connection.auto_connect_on_launch,
                    boolean(value, "connection.auto_connect_on_launch")?,
                ),
                "session_max_minutes" => set(
                    &mut connection.session_max_minutes,
                    integer(value, "connection.session_max_minutes", SESSION_MAX_MINUTES)?,
                ),
                "proactive_reconnect" => self.proactive_reconnect(value, connection)?,
                "schedule" => self.schedule(value, &mut connection.schedule)?,
                _ => self.unknown_key(Some("connection"), key),
            }
        }
        Ok(())
    }

    fn proactive_reconnect(
        &mut self,
        node: &Node<'_>,
        connection: &mut FileConnection,
    ) -> Result<(), ContentError> {
        const PATH: &str = "connection.proactive_reconnect";
        let Some(pairs) = section(node, PATH)? else {
            return Ok(());
        };
        for &(key, value) in pairs {
            let value = self.tree.node(value);
            match self.key(key) {
                "enabled" => set(
                    &mut connection.proactive_reconnect,
                    boolean(value, "connection.proactive_reconnect.enabled")?,
                ),
                "margin_minutes" => {
                    let path = "connection.proactive_reconnect.margin_minutes";
                    if let Some(minutes) = integer(value, path, MARGIN_MINUTES)? {
                        connection.proactive_margin_minutes = minutes;
                        self.margin_position = Some(value.position);
                    }
                }
                _ => self.unknown_key(Some(PATH), key),
            }
        }
        Ok(())
    }

    fn schedule(
        &mut self,
        node: &Node<'_>,
        schedule: &mut FileSchedule,
    ) -> Result<(), ContentError> {
        const PATH: &str = "connection.schedule";
        let Some(pairs) = section(node, PATH)? else {
            return Ok(());
        };
        for &(key, value) in pairs {
            let value = self.tree.node(value);
            match self.key(key) {
                "enabled" => set(
                    &mut schedule.enabled,
                    boolean(value, "connection.schedule.enabled")?,
                ),
                "days" => set(&mut schedule.days, self.days(value)?),
                "start" => {
                    if let Some(time) = time(value, "connection.schedule.start")? {
                        schedule.start = time;
                        self.start_position = Some(value.position);
                    }
                }
                "end" => {
                    if let Some(time) = time(value, "connection.schedule.end")? {
                        schedule.end = time;
                        self.end_position = Some(value.position);
                    }
                }
                "away_minutes" => set(
                    &mut schedule.away_minutes,
                    integer(value, "connection.schedule.away_minutes", AWAY_MINUTES)?,
                ),
                _ => self.unknown_key(Some(PATH), key),
            }
        }
        Ok(())
    }

    fn routes(
        &mut self,
        node: &Node<'_>,
        rules: &mut FileExceptionRules,
    ) -> Result<(), ContentError> {
        let Some(pairs) = section(node, "routes")? else {
            return Ok(());
        };
        for &(key, value) in pairs {
            let value = self.tree.node(value);
            match self.key(key) {
                "networks" => rules.networks = self.rule_list(value, RuleList::Networks)?.0,
                "bypass_vpn" => {
                    (rules.targets, self.target_places) =
                        self.rule_list(value, RuleList::Targets)?;
                }
                _ => self.unknown_key(Some("routes"), key),
            }
        }
        Ok(())
    }

    /// Pins that are not `pin-sha256:` and the base64 of a SHA-256 hash, repeats and pins past
    /// the limit are dropped with a warning rather than failing the file: the app manages the
    /// list and learns a pin again.
    fn pins(&mut self, node: &Node<'_>) -> Result<Vec<String>, ContentError> {
        let Some(items) = sequence(node, "vpn.trusted_cert_pins")? else {
            return Ok(Vec::new());
        };
        let mut pins: Vec<String> = Vec::new();
        for (index, &item) in items.iter().enumerate() {
            let item = self.tree.node(item);
            let kind = match scalar_text(item).filter(|text| is_pin(text)) {
                Some(pin) if pins.iter().any(|kept| kept == pin) => {
                    SettingsWarningKind::DuplicateCertificatePin { index }
                }
                Some(_) if pins.len() == MAX_CERTIFICATE_PINS => {
                    self.warn(
                        SettingsWarningKind::TooManyCertificatePins {
                            limit: MAX_CERTIFICATE_PINS,
                        },
                        item,
                    );
                    break;
                }
                Some(pin) => {
                    pins.push(pin.to_owned());
                    continue;
                }
                None => SettingsWarningKind::InvalidCertificatePin { index },
            };
            self.warn(kind, item);
        }
        Ok(pins)
    }

    /// The entries of an exception rule list, each with its place in the file's list and its
    /// position. A row the same as an earlier one is dropped with a warning.
    ///
    /// # Errors
    ///
    /// Returns a row that is not an entry, or the first entry the common check refuses.
    fn rule_list(
        &mut self,
        node: &Node<'_>,
        list: RuleList,
    ) -> Result<(Vec<Ipv4Network>, EntryPlaces), ContentError> {
        let path = match list {
            RuleList::Networks => "routes.networks",
            RuleList::Targets => "routes.bypass_vpn",
        };
        let Some(items) = sequence(node, path)? else {
            return Ok((Vec::new(), Vec::new()));
        };
        let row_problem = |index, kind, position| ContentError {
            position,
            kind: ContentErrorKind::ExceptionRow {
                list,
                problem: RowProblem { index, kind },
            },
        };
        let mut entries: Vec<Ipv4Network> = Vec::new();
        let mut places = Vec::new();
        for (index, &item) in items.iter().enumerate() {
            let item = self.tree.node(item);
            let raw = string(item, path)?.unwrap_or_default();
            let Some(entry) = parse_entry(raw) else {
                return Err(row_problem(index, RowProblemKind::Malformed, item.position));
            };
            if entries.contains(&entry) {
                self.warn(
                    SettingsWarningKind::DuplicateExceptionRow { list, index },
                    item,
                );
                continue;
            }
            entries.push(entry);
            places.push((index, item.position));
        }
        if let Some(refusal) = check_list(list, &entries).into_iter().next() {
            let (index, position) = places[refusal.index];
            return Err(row_problem(
                index,
                RowProblemKind::Rule(refusal.problem),
                position,
            ));
        }
        Ok((entries, places))
    }

    /// Repeats are dropped and the order normalized.
    fn days(&self, node: &Node<'_>) -> Result<Option<Vec<Weekday>>, ContentError> {
        const PATH: &str = "connection.schedule.days";
        if is_null(node) {
            return Ok(None);
        }
        let Kind::Sequence(items) = &node.kind else {
            return Err(type_mismatch(PATH, ValueKind::Sequence, node));
        };
        let mut days = Vec::new();
        for &item in items {
            let item = self.tree.node(item);
            match choice(item, PATH, &WEEKDAYS)? {
                Some(day) => days.push(day),
                None => return Err(invalid_choice(PATH, "", &WEEKDAYS, item)),
            }
        }
        Ok(Some(normalized_days(&days)))
    }

    fn key(&self, key: usize) -> &'t str {
        scalar_text(self.tree.node(key)).expect("keys are scalars after the structure check")
    }

    fn unknown_key(&mut self, parent: Option<&str>, key: usize) {
        let name = self.key(key);
        let path = match parent {
            Some(parent) => format!("{parent}.{name}"),
            None => name.to_owned(),
        };
        self.warn(
            SettingsWarningKind::UnknownKey { path },
            self.tree.node(key),
        );
    }

    fn warn(&mut self, kind: SettingsWarningKind, node: &Node<'_>) {
        self.warnings.push(SettingsWarning {
            position: Some(node.position),
            kind,
        });
    }
}

/// Keeps the default for a null value.
fn set<T>(field: &mut T, value: Option<T>) {
    if let Some(value) = value {
        *field = value;
    }
}

/// A plain `~`, `null`, `Null`, `NULL` or nothing.
fn is_null(node: &Node<'_>) -> bool {
    matches!(
        &node.kind,
        Kind::Scalar { text, style: ScalarStyle::Plain }
            if node.tag.is_none() && matches!(&**text, "" | "~" | "null" | "Null" | "NULL")
    )
}

/// `None` for a null section, which keeps the defaults.
fn section<'n>(node: &'n Node<'_>, path: &str) -> Result<Option<&'n Pairs>, ContentError> {
    if is_null(node) {
        return Ok(None);
    }
    match &node.kind {
        Kind::Mapping(pairs) => Ok(Some(pairs)),
        Kind::Scalar { .. } | Kind::Sequence(_) | Kind::Alias => {
            Err(type_mismatch(path, ValueKind::Mapping, node))
        }
    }
}

/// `None` for a null list, which is empty.
fn sequence<'n>(node: &'n Node<'_>, path: &str) -> Result<Option<&'n [usize]>, ContentError> {
    if is_null(node) {
        return Ok(None);
    }
    match &node.kind {
        Kind::Sequence(items) => Ok(Some(items)),
        Kind::Scalar { .. } | Kind::Mapping(_) | Kind::Alias => {
            Err(type_mismatch(path, ValueKind::Sequence, node))
        }
    }
}

/// The text as written, in any style: a plain `0123` stays text.
fn string<'n>(node: &'n Node<'_>, path: &str) -> Result<Option<&'n str>, ContentError> {
    let Some(text) = scalar_text(node) else {
        return Err(type_mismatch(path, ValueKind::String, node));
    };
    if is_null(node) {
        return Ok(None);
    }
    if let Some(character) = disallowed_in_value(text) {
        return Err(problem(
            ContentErrorKind::InvalidCharacter {
                path: path.to_owned(),
                scalar: u32::from(character),
            },
            node,
        ));
    }
    Ok(Some(text))
}

/// `vpn.host` as written; an empty one is not set.
///
/// # Errors
///
/// Returns a host that is not a host name or an IPv4 address of at most 253 bytes, as `string`
/// does for its text.
fn host(node: &Node<'_>) -> Result<Option<String>, ContentError> {
    const PATH: &str = "vpn.host";
    let Some(host) = string(node, PATH)? else {
        return Ok(None);
    };
    if !host.is_empty()
        && let Some(kind) = host_problem(host)
    {
        return Err(problem(
            ContentErrorKind::InvalidHost {
                path: PATH.to_owned(),
                problem: kind,
            },
            node,
        ));
    }
    Ok(Some(host.to_owned()))
}

fn integer(
    node: &Node<'_>,
    path: &str,
    range: RangeInclusive<i64>,
) -> Result<Option<i64>, ContentError> {
    let Some(raw) = integer_text(node, path)? else {
        return Ok(None);
    };
    match raw.parse::<i64>() {
        Ok(value) if range.contains(&value) => Ok(Some(value)),
        _ => Err(out_of_range(path, raw, range, node)),
    }
}

/// An unquoted `0` or a decimal without a leading zero, the only spelling YAML 1.1 and 1.2 read
/// the same: `0443`, `2:30`, `0x1BB` and `1_0` are errors. A number in quotes has its own error.
fn integer_text<'n>(node: &'n Node<'_>, path: &str) -> Result<Option<&'n str>, ContentError> {
    let Kind::Scalar { text, style } = &node.kind else {
        return Err(type_mismatch(path, ValueKind::Integer, node));
    };
    match style {
        ScalarStyle::Plain => {
            if is_null(node) {
                return Ok(None);
            }
            let canonical = !text.is_empty()
                && text.bytes().all(|byte| byte.is_ascii_digit())
                && (text.len() == 1 || !text.starts_with('0'));
            if !canonical {
                return Err(problem(
                    ContentErrorKind::InvalidInteger {
                        path: path.to_owned(),
                        raw: text.to_string(),
                    },
                    node,
                ));
            }
            Ok(Some(text))
        }
        ScalarStyle::SingleQuoted | ScalarStyle::DoubleQuoted if looks_numeric(text) => {
            Err(problem(
                ContentErrorKind::QuotedNumber {
                    path: path.to_owned(),
                    raw: text.to_string(),
                },
                node,
            ))
        }
        _ => Err(type_mismatch(path, ValueKind::Integer, node)),
    }
}

/// Only the YAML 1.2 spellings: `yes`, `on` and the like are errors. A boolean in quotes has its
/// own error.
fn boolean(node: &Node<'_>, path: &str) -> Result<Option<bool>, ContentError> {
    let Kind::Scalar { text, style } = &node.kind else {
        return Err(type_mismatch(path, ValueKind::Boolean, node));
    };
    match style {
        ScalarStyle::Plain => match &**text {
            _ if is_null(node) => Ok(None),
            "true" | "True" | "TRUE" => Ok(Some(true)),
            "false" | "False" | "FALSE" => Ok(Some(false)),
            _ => Err(problem(
                ContentErrorKind::InvalidBoolean {
                    path: path.to_owned(),
                    raw: text.to_string(),
                },
                node,
            )),
        },
        ScalarStyle::SingleQuoted | ScalarStyle::DoubleQuoted => {
            let word = trim_spaces(text).to_lowercase();
            if ["true", "false", "yes", "no", "on", "off", "y", "n"].contains(&word.as_str()) {
                Err(problem(
                    ContentErrorKind::QuotedBoolean {
                        path: path.to_owned(),
                        raw: text.to_string(),
                    },
                    node,
                ))
            } else {
                Err(type_mismatch(path, ValueKind::Boolean, node))
            }
        }
        _ => Err(type_mismatch(path, ValueKind::Boolean, node)),
    }
}

/// One of the spellings in `choices`, quoted or not, matched exactly.
fn choice<T: Copy>(
    node: &Node<'_>,
    path: &str,
    choices: &[(&str, T)],
) -> Result<Option<T>, ContentError> {
    let Some(raw) = string(node, path)? else {
        return Ok(None);
    };
    match choices.iter().find(|&&(spelling, _)| spelling == raw) {
        Some(&(_, value)) => Ok(Some(value)),
        None => Err(invalid_choice(path, raw, choices, node)),
    }
}

/// `H:mm` or `HH:mm` from 00:00 to 23:59, quoted or not: a plain `18:00` is read as text, never as
/// a YAML 1.1 base-60 number.
fn time(node: &Node<'_>, path: &str) -> Result<Option<TimeOfDay>, ContentError> {
    let Some(raw) = string(node, path)? else {
        return Ok(None);
    };
    let parsed = raw.split_once(':').and_then(|(hour, minute)| {
        let digits = |text: &str| text.bytes().all(|byte| byte.is_ascii_digit());
        if !matches!(hour.len(), 1 | 2) || minute.len() != 2 || !digits(hour) || !digits(minute) {
            return None;
        }
        let (hour, minute): (u8, u8) = (hour.parse().ok()?, minute.parse().ok()?);
        (hour < 24 && minute < 60).then_some(TimeOfDay { hour, minute })
    });
    match parsed {
        Some(time) => Ok(Some(time)),
        None => Err(problem(
            ContentErrorKind::InvalidTime {
                path: path.to_owned(),
                raw: raw.to_owned(),
            },
            node,
        )),
    }
}

/// Quoted text the user probably meant as a number, such as `"443"`, `'0x1BB'` or `"-5"`.
fn looks_numeric(text: &str) -> bool {
    let text = trim_spaces(text);
    text.starts_with(|c: char| c.is_ascii_digit() || matches!(c, '+' | '-' | '.'))
        && text.bytes().any(|byte| byte.is_ascii_digit())
}

/// Trims tabs and space separators (Unicode category Zs).
fn trim_spaces(text: &str) -> &str {
    text.trim_matches(|c: char| {
        matches!(
            c,
            '\t' | ' ' | '\u{A0}' | '\u{1680}' | '\u{2000}'
                ..='\u{200A}' | '\u{202F}' | '\u{205F}' | '\u{3000}'
        )
    })
}

fn problem(kind: ContentErrorKind, node: &Node<'_>) -> ContentError {
    ContentError {
        position: node.position,
        kind,
    }
}

fn type_mismatch(path: &str, expected: ValueKind, node: &Node<'_>) -> ContentError {
    problem(
        ContentErrorKind::TypeMismatch {
            path: path.to_owned(),
            expected,
        },
        node,
    )
}

fn out_of_range(
    path: &str,
    raw: &str,
    range: RangeInclusive<i64>,
    node: &Node<'_>,
) -> ContentError {
    problem(
        ContentErrorKind::OutOfRange {
            path: path.to_owned(),
            raw: raw.to_owned(),
            minimum: *range.start(),
            maximum: *range.end(),
        },
        node,
    )
}

fn invalid_choice<T>(
    path: &str,
    raw: &str,
    choices: &[(&str, T)],
    node: &Node<'_>,
) -> ContentError {
    problem(
        ContentErrorKind::InvalidChoice {
            path: path.to_owned(),
            raw: raw.to_owned(),
            allowed: choices
                .iter()
                .map(|&(spelling, _)| spelling.to_owned())
                .collect(),
        },
        node,
    )
}

#[cfg(test)]
mod tests;
