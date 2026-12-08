mod app_state;
mod file;
mod login_item;
mod migration;
mod rules;
mod storage;
mod syntax;
mod template;
mod watch;

use std::path::Path;
use std::sync::Mutex;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::time::Instant;

use fvm_common_base::protocol::{
    AppRequest, AppResponse, ExceptionRulesReadRequest, ExceptionRulesWriteRequest, LogLevel,
    RequestKind, RuleRefusal,
};
use fvm_user_log::LogManager;
use fvm_user_protocol::service::{AppStateValue, ServiceClient, ServiceMessage};
use fvm_user_protocol::ui::{
    ConfigAction, ExistingSettingsFailure, ExistingSettingsOutcome, FileError, OpenAtLogin,
    SaveFailureReason, SettingChange, SettingKind, SettingSaveFailure, Settings, SettingsError,
    SettingsProblem, SettingsWarning,
};
use notify::RecommendedWatcher;

use self::app_state::AppStateFile;
use self::login_item::LoginItem;
use self::migration::{ExistingClientSettings, Migration};
use self::rules::{Burst, FileSettings, Reading, Update, WatchTargets};
use self::storage::{OldLocation, Storage};

/// One piece of work for the config manager.
pub enum ConfigWork {
    /// What the user did about the settings.
    User(ConfigAction),
    /// Keep a value of the app state for the next run.
    SaveAppState(AppStateValue),
    /// The OS told of a change that may have changed config.yaml.
    FileChanged,
    /// The Helper is connected.
    HelperConnected,
    /// The Helper's answer to a request this manager made.
    HelperReplied(AppResponse),
    /// A request of this kind that this manager made and the Helper did not answer.
    HelperUnanswered(RequestKind),
    Stop,
}

/// The app's settings in config.yaml, and the app state it keeps from one run to the next.
pub struct ConfigManager {
    service: ServiceClient,
    queue: Sender<ConfigWork>,
    work: Mutex<Receiver<ConfigWork>>,
    state: Mutex<State>,
}

/// What the manager keeps from one piece of work to the next.
struct State {
    /// What config.yaml held when it was last read without an error; the defaults until then.
    settings: FileSettings,
    /// What was wrong in config.yaml when it was last read.
    error: Option<SettingsError>,
    /// What was ignored or noticed in config.yaml when it was last read, in file order.
    warnings: Vec<SettingsWarning>,
    /// Whether the OS opens the app at login, as last read.
    open_at_login: OpenAtLogin,
    /// The entry of the exception rules the Helper refused, until it takes the rules.
    refused_rule: Option<RuleRefusal>,
    reported_settings: Option<Settings>,
    reported_problem: Option<SettingsProblem>,
    /// The notices of a change that wait for config.yaml to be checked.
    burst: Option<Burst>,
    /// What is watched, and the OS watch on it, while config.yaml is watched.
    watch: Option<(WatchTargets, RecommendedWatcher)>,
    /// What `app_state.json` is to hold, with the values not written yet.
    app_state_file: AppStateFile,
}

impl State {
    /// Takes `reading` as what config.yaml holds now: no file gives the default settings, and a
    /// file with an error keeps the settings in use. Returns whether the exception rules changed.
    fn apply(&mut self, reading: Reading) -> bool {
        let before = self.settings.clone();
        match reading {
            Reading::Absent => {
                self.settings = FileSettings::default();
                self.error = None;
                self.warnings = Vec::new();
            }
            Reading::Good { settings, warnings } => {
                self.settings = settings;
                self.error = None;
                self.warnings = warnings;
            }
            Reading::Bad { error, warnings } => {
                self.error = Some(error);
                self.warnings = warnings;
            }
        }
        before.exception_rules != self.settings.exception_rules
    }
}

impl ConfigManager {
    /// Creates the manager with the client it tells the main service through.
    #[must_use]
    pub fn new(service: ServiceClient) -> Self {
        let (queue, work) = mpsc::channel();
        Self {
            service,
            queue,
            work: Mutex::new(work),
            state: Mutex::new(State {
                settings: FileSettings::default(),
                error: None,
                warnings: Vec::new(),
                open_at_login: OpenAtLogin::Unavailable,
                refused_rule: None,
                reported_settings: None,
                reported_problem: None,
                burst: None,
                watch: None,
                app_state_file: AppStateFile::default(),
            }),
        }
    }

    /// Makes what the manager needs before it can run: moves config.yaml from its old location,
    /// starts watching config.yaml, reads and reports the settings, loads the settings of the VPN
    /// client already set up on the device when there is no config.yaml, reads and reports the app
    /// state, and registers the installed copy of the app to open at login once.
    ///
    /// # Panics
    ///
    /// Panics if the system does not say where the user's settings and data are kept.
    pub fn init(&self) {
        let config_path = Self::config_path();
        let old_location = Self::old_config_path().map_or(OldLocation::Nothing, |old| {
            storage::move_from_old_location(&old, &config_path)
        });
        if let OldLocation::MoveFailed { old, error } = &old_location {
            LogManager::record_app(
                None,
                LogLevel::Error,
                &format!(
                    "{} cannot be moved to {}: {error}",
                    old.display(),
                    config_path.display()
                ),
            );
        }
        self.watch(rules::watch_targets(
            &config_path,
            &file::path_facts(&config_path),
        ));
        let open_at_login =
            rules::open_at_login(Self::is_installed_copy(), Self::open_at_login_state());
        let reading = rules::read(file::read(&config_path));
        let imports = rules::imports_at_start(&reading, &old_location);
        {
            let mut state = self.state.lock().expect("no thread panicked with it");
            state.open_at_login = open_at_login;
            state.apply(reading);
        }
        self.report();
        if imports {
            self.load_existing();
        }
        let app_state_path = Self::app_state_path();
        let app_state_file = app_state::read(&app_state_path);
        self.service
            .push(ServiceMessage::AppStateLoaded(app_state_file.state.clone()));
        let registers =
            rules::registers_at_start(open_at_login, app_state_file.login_item_registered);
        self.state
            .lock()
            .expect("no thread panicked with it")
            .app_state_file = app_state_file;
        if registers {
            let attempt = Self::turn_on_open_at_login();
            let now = Self::open_at_login_state();
            let mut state = self.state.lock().expect("no thread panicked with it");
            state.open_at_login = now;
            match rules::open_at_login_outcome(true, now, attempt) {
                Ok(()) => {
                    state.app_state_file.login_item_registered = true;
                    if let Err(error) = app_state::write(&app_state_path, &state.app_state_file) {
                        LogManager::record_app(
                            None,
                            LogLevel::Error,
                            &write_failure_line(&app_state_path, &error),
                        );
                    }
                }
                Err(error) => {
                    let mut line = "the app could not be registered to open at login".to_owned();
                    if !error.text.is_empty() {
                        line = format!("{line}: {}", error.text);
                    }
                    if let Some(code) = error.code {
                        line = format!("{line} (error {code})");
                    }
                    LogManager::record_app(None, LogLevel::Error, &line);
                }
            }
            drop(state);
            self.report();
        }
    }

    /// Puts one piece of work into the manager's queue.
    ///
    /// # Panics
    ///
    /// Panics if the other end of the queue is gone, which the manager holds.
    pub fn push(&self, work: ConfigWork) {
        self.queue
            .send(work)
            .expect("the manager holds the other end of its queue");
    }

    /// Takes the manager's work one at a time, and checks config.yaml once the changes the OS told
    /// of settled, until it is told to stop.
    pub fn run(&self) {
        loop {
            match self.next_work() {
                Some(ConfigWork::User(ConfigAction::Change(change))) => self.save(&change),
                Some(ConfigWork::User(ConfigAction::LoadExisting)) => self.load_existing(),
                Some(ConfigWork::User(ConfigAction::Reload)) => self.reload(),
                Some(ConfigWork::SaveAppState(value)) => self.save_app_state(value),
                Some(ConfigWork::FileChanged) => self.note_file_change(),
                Some(ConfigWork::HelperConnected) => self.send_exception_rules(),
                Some(ConfigWork::HelperReplied(response)) => self.take_reply(&response),
                Some(ConfigWork::HelperUnanswered(_)) => {}
                Some(ConfigWork::Stop) => break,
                None => self.load(),
            }
        }
    }

    /// Waits for the next work. While a change the OS told of waits for its check, the wait ends
    /// at the check time; None when that time comes first, and the change no longer waits.
    fn next_work(&self) -> Option<ConfigWork> {
        let burst = self.state.lock().expect("no thread panicked with it").burst;
        let work = self.work.lock().expect("no thread panicked with it");
        let Some(burst) = burst else {
            return Some(
                work.recv()
                    .expect("the manager holds the other end of its queue"),
            );
        };
        match work.recv_timeout(rules::check_time(burst).saturating_duration_since(Instant::now()))
        {
            Ok(work) => Some(work),
            Err(RecvTimeoutError::Timeout) => {
                self.state.lock().expect("no thread panicked with it").burst = None;
                None
            }
            Err(RecvTimeoutError::Disconnected) => {
                panic!("the manager holds the other end of its queue")
            }
        }
    }

    /// Watches anew when what is to be watched changed, reads config.yaml again, reports what
    /// changed, and sends the exception rules to the Helper when they changed.
    fn load(&self) {
        let path = Self::config_path();
        let targets = rules::watch_targets(&path, &file::path_facts(&path));
        let watched = self
            .state
            .lock()
            .expect("no thread panicked with it")
            .watch
            .as_ref()
            .map(|(watched, _)| watched.clone());
        if watched.as_ref() != Some(&targets) {
            self.watch(targets);
        }
        let reading = rules::read(file::read(&path));
        let rules_changed = self
            .state
            .lock()
            .expect("no thread panicked with it")
            .apply(reading);
        self.report();
        if rules_changed {
            self.write_exception_rules();
        }
    }

    /// Watches anew, as the UI asked, so that a watch that could not be started is tried again,
    /// and reads config.yaml and the open-at-login state again. Reports what changed, and sends the
    /// exception rules to the Helper when they changed.
    fn reload(&self) {
        let path = Self::config_path();
        self.watch(rules::watch_targets(&path, &file::path_facts(&path)));
        let reading = rules::read(file::read(&path));
        let open_at_login =
            rules::open_at_login(Self::is_installed_copy(), Self::open_at_login_state());
        let rules_changed = {
            let mut state = self.state.lock().expect("no thread panicked with it");
            state.open_at_login = open_at_login;
            state.apply(reading)
        };
        self.report();
        if rules_changed {
            self.write_exception_rules();
        }
    }

    /// Writes the changed setting to config.yaml, read as it is now so that a change made by hand
    /// meanwhile is kept, and reports the settings. A value the same as the file's changes
    /// nothing. A change of opening at login goes to the OS instead. A change that cannot be saved
    /// is reported with its reason.
    fn save(&self, change: &SettingChange) {
        if let SettingChange::OpenAtLogin(on) = change {
            self.change_open_at_login(*on);
            return;
        }
        let path = Self::config_path();
        let written = match rules::save(&rules::read(file::read(&path)), change) {
            Ok(Update::Unchanged(_)) => return,
            Ok(Update::Write(settings)) => {
                file::write_atomically(&path, template::render(&settings).as_bytes())
                    .map(|()| settings)
                    .map_err(rules::write_failure)
            }
            Err(reason) => Err(reason),
        };
        match written {
            Ok(settings) => {
                let rules_changed = self
                    .state
                    .lock()
                    .expect("no thread panicked with it")
                    .apply(Reading::Good {
                        settings,
                        warnings: Vec::new(),
                    });
                self.report();
                if rules_changed {
                    self.write_exception_rules();
                }
            }
            Err(reason) => {
                self.service
                    .push(ServiceMessage::SettingSaveFailed(SettingSaveFailure {
                        setting: change.kind(),
                        reason,
                    }));
            }
        }
    }

    /// Has the OS open the app at login, or stop opening it, and reads its state again. A state
    /// other than the one asked for is reported as a change not saved. Nothing is done for a copy
    /// of the app that is not the installed one.
    fn change_open_at_login(&self, on: bool) {
        if self
            .state
            .lock()
            .expect("no thread panicked with it")
            .open_at_login
            == OpenAtLogin::Unavailable
        {
            return;
        }
        let attempt = if on {
            Self::turn_on_open_at_login()
        } else {
            Self::turn_off_open_at_login()
        };
        let now = Self::open_at_login_state();
        self.state
            .lock()
            .expect("no thread panicked with it")
            .open_at_login = now;
        if let Err(error) = rules::open_at_login_outcome(on, now, attempt) {
            self.service
                .push(ServiceMessage::SettingSaveFailed(SettingSaveFailure {
                    setting: SettingKind::OpenAtLogin,
                    reason: SaveFailureReason::OpenAtLogin(error),
                }));
        }
        self.report();
    }

    /// Loads the settings of the VPN client already set up on the device, and reports the
    /// settings, then the VPN password when one was found, then what was loaded or why nothing
    /// was.
    fn load_existing(&self) {
        let outcome = match Self::existing_settings() {
            Err(error) => {
                ExistingSettingsOutcome::NotLoaded(ExistingSettingsFailure::Unreadable(error))
            }
            Ok(None) => ExistingSettingsOutcome::NotLoaded(ExistingSettingsFailure::NoSource),
            Ok(Some(found)) => match self.import(&found) {
                Ok(settings) => {
                    if let Some(password) = &found.password {
                        self.service
                            .push(ServiceMessage::VpnPasswordRead(password.clone()));
                    }
                    ExistingSettingsOutcome::Loaded(rules::loaded_existing(&found, &settings))
                }
                Err(failure) => ExistingSettingsOutcome::NotLoaded(failure),
            },
        };
        self.service
            .push(ServiceMessage::ExistingSettingsLoaded(outcome));
    }

    /// Puts the values `found` in config.yaml by the rules for saving, writes it when they change
    /// it, and reports the settings. Returns the settings after the load.
    fn import(
        &self,
        found: &ExistingClientSettings,
    ) -> Result<FileSettings, ExistingSettingsFailure> {
        let path = Self::config_path();
        let settings = match rules::import(&rules::read(file::read(&path)), found)? {
            Update::Unchanged(settings) => return Ok(settings),
            Update::Write(settings) => settings,
        };
        file::write_atomically(&path, template::render(&settings).as_bytes())
            .map_err(|error| ExistingSettingsFailure::Save(rules::write_failure(error)))?;
        let rules_changed = self
            .state
            .lock()
            .expect("no thread panicked with it")
            .apply(Reading::Good {
                settings: settings.clone(),
                warnings: Vec::new(),
            });
        self.report();
        if rules_changed {
            self.write_exception_rules();
        }
        Ok(settings)
    }

    /// Keeps the value with the others and writes the whole of `app_state.json`. A write that
    /// fails is recorded as an error; the value goes with the next write.
    fn save_app_state(&self, value: AppStateValue) {
        let path = Self::app_state_path();
        let mut state = self.state.lock().expect("no thread panicked with it");
        app_state::apply(&mut state.app_state_file, value);
        if let Err(error) = app_state::write(&path, &state.app_state_file) {
            LogManager::record_app(None, LogLevel::Error, &write_failure_line(&path, &error));
        }
    }

    /// Has config.yaml checked once the changes the OS tells of settled.
    fn note_file_change(&self) {
        let mut state = self.state.lock().expect("no thread panicked with it");
        state.burst = Some(rules::note_notice(state.burst, Instant::now()));
    }

    /// Sends the exception rules of the settings in use to the Helper that connected, and asks it
    /// for the state of the exception routes.
    fn send_exception_rules(&self) {
        self.write_exception_rules();
        self.service.push(ServiceMessage::HelperRequested(
            AppRequest::ReadExceptionRules(ExceptionRulesReadRequest {}),
        ));
    }

    /// Sends the exception rules of the settings in use to the Helper, whether or not it is
    /// connected: they are sent again when it connects.
    fn write_exception_rules(&self) {
        let rules = self
            .state
            .lock()
            .expect("no thread panicked with it")
            .settings
            .exception_rules
            .clone();
        self.service.push(ServiceMessage::HelperRequested(
            AppRequest::WriteExceptionRules(ExceptionRulesWriteRequest {
                networks: rules.networks,
                targets: rules.targets,
            }),
        ));
    }

    /// Takes in the Helper's answer about the exception rules: an entry it refused is reported as a
    /// problem in the settings, and an answer without one clears it; the state of the exception
    /// routes is handed on, while the rules in that answer are not used, as config.yaml holds them.
    fn take_reply(&self, response: &AppResponse) {
        match response {
            AppResponse::WriteExceptionRules(answer) => {
                self.state
                    .lock()
                    .expect("no thread panicked with it")
                    .refused_rule = answer.refusal;
                self.report();
            }
            AppResponse::ReadExceptionRules(answer) => {
                self.service
                    .push(ServiceMessage::HelperExceptionRouteStateChanged(
                        answer.state.clone(),
                    ));
            }
            AppResponse::Connect(_)
            | AppResponse::Refresh(_)
            | AppResponse::Disconnect(_)
            | AppResponse::SubmitOtp(_)
            | AppResponse::ListSessions(_)
            | AppResponse::PrepareUpdate(_)
            | AppResponse::InstallUpdate(_)
            | AppResponse::ReadPreparedUpdate(_)
            | AppResponse::DiscardPreparedUpdate(_)
            | AppResponse::Quit(_) => {
                panic!("only answers about the exception rules come to the config manager")
            }
        }
    }

    /// Watches `targets` for changes of config.yaml, in place of what was watched. A watch that
    /// cannot be started is recorded as an error, and nothing is watched until the UI asks for
    /// the settings to be read again.
    fn watch(&self, targets: WatchTargets) {
        let watch = match watch::start(&targets, self.queue.clone()) {
            Ok(watcher) => Some((targets, watcher)),
            Err(error) => {
                LogManager::record_app(
                    None,
                    LogLevel::Error,
                    &format!("config.yaml cannot be watched for changes: {error}"),
                );
                None
            }
        };
        self.state.lock().expect("no thread panicked with it").watch = watch;
    }

    /// Reports the settings and what is wrong in config.yaml, each when it differs from what was
    /// last reported.
    fn report(&self) {
        let mut state = self.state.lock().expect("no thread panicked with it");
        let settings = rules::view(&state.settings, state.open_at_login, state.error.is_some());
        if state.reported_settings.as_ref() != Some(&settings) {
            self.service
                .push(ServiceMessage::SettingsChanged(Box::new(settings.clone())));
            state.reported_settings = Some(settings);
        }
        let problem = SettingsProblem {
            error: state.error.clone(),
            warnings: state.warnings.clone(),
            refused_rule: state.refused_rule,
        };
        if state.reported_problem.as_ref() != Some(&problem) {
            self.service
                .push(ServiceMessage::SettingsProblemFound(problem.clone()));
            state.reported_problem = Some(problem);
        }
    }
}

/// The words of the log line for a file at `path` the manager could not write.
fn write_failure_line(path: &Path, error: &FileError) -> String {
    let reason = match error {
        FileError::Os(error) => error.text.clone(),
        FileError::NotRegularFile => "it is not a regular file".to_owned(),
        FileError::DanglingSymlink => "it is a symbolic link to nothing".to_owned(),
    };
    format!("{} cannot be written: {reason}", path.display())
}
