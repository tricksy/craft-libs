//! First-run checks and actions for the desktop assistant.

use std::io::Read as _;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitStatus, Stdio};
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::time::{Duration, Instant};

use craft_ui::buttons::Button;
use craft_ui::contract::{Props as _, Show as _};

use crate::Translate;

use super::process::{find_claude, find_cli};

const CHECK_TIMEOUT: Duration = Duration::from_secs(8);
const CLAUDE_INSTALL_GUIDE: &str = "https://code.claude.com/docs/en/setup#install-claude-code";
const CODEX_INSTALL_GUIDE: &str = "https://developers.openai.com/codex/cli";

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Auth {
    #[default]
    Unchecked,
    Checking,
    Missing,
    SignedOut,
    SignedIn,
    Unknown,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Integration {
    #[default]
    Unavailable,
    Enabled,
    Disabled,
    LauncherOff,
    UnavailableBecause(&'static str),
}

pub enum Action {
    Preferences,
    EnableIntegration,
    Login,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PreferencesAction {
    Recheck,
    EnableIntegration,
    IntegrationSettings,
}

#[derive(Clone, Copy)]
pub struct PreferencesSetup {
    pub claude: Auth,
    pub codex: Auth,
    pub checking: bool,
    pub integration: Integration,
    checks_codex: bool,
}

impl PreferencesSetup {
    pub fn show(self, ui: &mut egui::Ui, translate: Translate) -> Option<PreferencesAction> {
        ui.label(egui::RichText::new(translate("Assistant Setup")).strong());
        ui.label(translate("Claude Code is required for chat and editing."));
        ui.label(auth_status(self.claude, translate));
        match self.claude {
            Auth::Missing => {
                ui.hyperlink_to(translate("Open Claude Code Installation Instructions"), CLAUDE_INSTALL_GUIDE);
            }
            Auth::SignedOut => {
                ui.label(translate("Open a terminal and run claude auth login."));
            }
            _ => {}
        }

        if self.checks_codex {
            ui.add_space(ui.spacing().item_spacing.y);
            ui.label(translate("Codex CLI is required for AI image generation."));
            ui.label(codex_status(self.codex, translate));
            match self.codex {
                Auth::Missing => {
                    ui.hyperlink_to(translate("Open Codex CLI Installation Instructions"), CODEX_INSTALL_GUIDE);
                }
                Auth::SignedOut => {
                    ui.label(translate("Open a terminal and run codex login."));
                }
                _ => {}
            }
        }

        ui.add_space(ui.spacing().item_spacing.y);
        if matches!(self.claude, Auth::Missing | Auth::SignedOut) || (self.checks_codex && matches!(self.codex, Auth::Missing | Auth::SignedOut)) {
            ui.label(translate("After installing or signing in, check the status again."));
        }
        let recheck = Button::new(translate("Check CLI Status")).enabled(!self.checking).show(ui).clicked();

        let mut integration_settings = false;
        if self.integration != Integration::Enabled {
            ui.add_space(ui.spacing().item_spacing.y);
            ui.label(match self.integration {
                Integration::Disabled => translate("AI integration is off."),
                Integration::LauncherOff => translate("Turn on AI agents for this app in ArtCraft Launcher."),
                _ => translate("AI integration could not connect. Open AI Integration Settings to check the connection."),
            });
            if self.integration == Integration::Disabled && Button::new(translate("Turn On AI Integration")).show(ui).clicked() {
                return Some(PreferencesAction::EnableIntegration);
            }
            integration_settings = Button::new(translate("Open AI Integration Settings")).show(ui).clicked();
        }
        if integration_settings { Some(PreferencesAction::IntegrationSettings) } else { recheck.then_some(PreferencesAction::Recheck) }
    }
}

enum Completion {
    Auth(Auth),
    LoginStarted(bool),
}

#[derive(Default)]
pub(super) struct Setup {
    pub(super) auth: Auth,
    pub(super) integration: Integration,
    pub(super) action: Option<Action>,
    pub(super) codex: Auth,
    checks_codex: bool,
    codex_pending: Option<Receiver<Auth>>,
    pub(super) focused: bool,
    login_failed: bool,
    pending: Option<Receiver<Completion>>,
}

impl Setup {
    pub(super) fn new(checks_codex: bool) -> Self {
        Self { checks_codex, ..Self::default() }
    }

    pub(super) fn poll(&mut self, ctx: &egui::Context, preferences_visible: bool, translate: Translate) -> [Option<&'static str>; 2] {
        let focus = ctx.input(|i| i.focused);
        let regained = focus && !self.focused;
        self.focused = focus;
        let previous = self.auth;
        if let Some(result) = self.pending.as_ref().map(Receiver::try_recv) {
            match result {
                Ok(Completion::Auth(auth)) => {
                    self.auth = auth;
                    self.pending = None;
                }
                Ok(Completion::LoginStarted(ok)) => {
                    self.login_failed = !ok;
                    self.pending = None;
                    self.refresh(ctx);
                }
                Err(TryRecvError::Disconnected) => {
                    self.auth = Auth::Unknown;
                    self.pending = None;
                }
                Err(TryRecvError::Empty) => {}
            }
        }
        if regained && self.auth != Auth::Unchecked && self.pending.is_none() && previous == self.auth {
            self.refresh(ctx);
        }
        let codex_update = self.poll_codex(ctx, regained && preferences_visible, translate);
        [(previous != self.auth).then(|| auth_status(self.auth, translate)), codex_update]
    }

    fn poll_codex(&mut self, ctx: &egui::Context, regained: bool, translate: Translate) -> Option<&'static str> {
        let completed = match self.codex_pending.as_ref().map(Receiver::try_recv) {
            Some(Ok(auth)) => Some(auth),
            Some(Err(TryRecvError::Disconnected)) => Some(Auth::Unknown),
            _ => None,
        };
        if let Some(auth) = completed {
            self.codex_pending = None;
            let changed = self.codex != auth;
            self.codex = auth;
            return changed.then(|| codex_status(auth, translate));
        }
        if regained && self.codex != Auth::Unchecked {
            self.refresh_codex(ctx);
        }
        None
    }

    fn refresh(&mut self, ctx: &egui::Context) {
        if self.pending.is_none() {
            if self.auth != Auth::SignedIn {
                self.auth = Auth::Checking;
            }
            self.pending = background(ctx, || Completion::Auth(check_auth(find_claude())));
            if self.pending.is_none() {
                self.auth = Auth::Unknown;
            }
        }
    }

    fn refresh_codex(&mut self, ctx: &egui::Context) {
        if self.checks_codex && self.codex_pending.is_none() {
            self.codex_pending = background(ctx, || check_codex(find_cli("codex")));
            self.codex = if self.codex_pending.is_some() { Auth::Checking } else { Auth::Unknown };
        }
    }

    pub(super) fn start_preferences(&mut self, ctx: &egui::Context) {
        self.start(ctx);
        if self.codex == Auth::Unchecked {
            self.refresh_codex(ctx);
        }
    }

    pub(super) fn refresh_preferences(&mut self, ctx: &egui::Context) {
        self.refresh(ctx);
        self.refresh_codex(ctx);
    }

    pub(super) fn preferences(&self, integration: Integration) -> PreferencesSetup {
        PreferencesSetup {
            claude: self.auth,
            codex: self.codex,
            checking: self.pending.is_some() || self.codex_pending.is_some(),
            integration,
            checks_codex: self.checks_codex,
        }
    }

    pub(super) fn start(&mut self, ctx: &egui::Context) {
        if self.auth == Auth::Unchecked {
            self.refresh(ctx);
        }
    }

    pub(super) fn login(&mut self, ctx: &egui::Context) {
        if self.pending.is_none() {
            self.login_failed = false;
            self.pending = background(ctx, || Completion::LoginStarted(open_login()));
            self.login_failed = self.pending.is_none();
        }
    }

    pub(super) fn ready(&self) -> bool {
        self.auth == Auth::SignedIn
    }

    pub(super) fn show(&mut self, ui: &mut egui::Ui, translate: Translate) {
        ui.label(egui::RichText::new(translate("Assistant Setup")).strong());
        self.show_claude(ui, translate);
        self.show_integration(ui, translate);
    }

    fn show_claude(&mut self, ui: &mut egui::Ui, translate: Translate) {
        if matches!(self.auth, Auth::SignedIn | Auth::SignedOut | Auth::Unknown) {
            ui.label(translate("Claude Code is installed."));
        }
        ui.label(auth_status(self.auth, translate));
        match self.auth {
            Auth::Missing => {
                ui.hyperlink_to(translate("Open Installation Instructions"), CLAUDE_INSTALL_GUIDE);
            }
            Auth::SignedOut => self.show_login(ui, translate),
            _ => {}
        }
        if self.auth != Auth::SignedIn && Button::new(translate("Check Again")).enabled(self.pending.is_none()).show(ui).clicked() {
            self.refresh(ui.ctx());
        }
    }

    fn show_integration(&mut self, ui: &mut egui::Ui, translate: Translate) {
        match self.integration {
            Integration::Enabled => {
                ui.label(translate("AI integration is on."));
            }
            Integration::Disabled => {
                ui.label(translate("AI integration is off."));
                if Button::new(translate("Turn On AI Integration")).show(ui).clicked() {
                    self.action = Some(Action::EnableIntegration);
                }
            }
            Integration::LauncherOff => {
                ui.label(translate("Turn on AI agents for this app in ArtCraft Launcher."));
            }
            Integration::UnavailableBecause(reason) => {
                ui.label(translate(reason));
            }
            Integration::Unavailable => {
                ui.label(translate("AI integration could not connect. Open AI Integration Settings to check the connection."));
                if Button::new(translate("Open AI Integration Settings")).show(ui).clicked() {
                    self.action = Some(Action::Preferences);
                }
            }
        }
    }

    fn show_login(&mut self, ui: &mut egui::Ui, translate: Translate) {
        if cfg!(target_os = "macos") && Button::new(translate("Start Sign-In in Terminal")).enabled(self.pending.is_none()).show(ui).clicked() {
            self.action = Some(Action::Login);
        }
        if self.login_failed || !cfg!(target_os = "macos") {
            ui.label(translate("Open a terminal and run claude auth login."));
        }
    }
}

fn background<T: Send + 'static>(ctx: &egui::Context, task: impl FnOnce() -> T + Send + 'static) -> Option<Receiver<T>> {
    let (send, receive) = mpsc::channel();
    let wake = ctx.clone();
    std::thread::Builder::new()
        .name("assistant-setup".into())
        .spawn(move || {
            let _ = send.send(task());
            wake.request_repaint();
        })
        .ok()
        .map(|_| receive)
}

fn auth_status(auth: Auth, translate: Translate) -> &'static str {
    match auth {
        Auth::Unchecked | Auth::Checking => translate("Checking Claude Code…"),
        Auth::Missing => translate("Claude Code is not installed."),
        Auth::SignedIn => translate("Signed in to Claude Code."),
        Auth::SignedOut => translate("Sign in to Claude Code to continue."),
        Auth::Unknown => translate("Could not check the Claude Code sign-in."),
    }
}

fn codex_status(auth: Auth, translate: Translate) -> &'static str {
    match auth {
        Auth::Unchecked | Auth::Checking => translate("Checking Codex CLI…"),
        Auth::Missing => translate("Codex CLI is not installed."),
        Auth::SignedIn => translate("Signed in to Codex CLI."),
        Auth::SignedOut => translate("Sign in to Codex CLI to generate images."),
        Auth::Unknown => translate("Could not check the Codex CLI sign-in."),
    }
}

fn check_auth(executable: Option<PathBuf>) -> Auth {
    let Some(executable) = executable else { return Auth::Missing };
    let Ok(mut child) =
        Command::new(executable).args(["auth", "status", "--json"]).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn()
    else {
        return Auth::Unknown;
    };
    if wait_with_deadline(&mut child).is_none() {
        return Auth::Unknown;
    }
    let Some(stdout) = child.stdout.take() else { return Auth::Unknown };
    // The CLI prints account details alongside this boolean. Discard the buffer after parsing.
    let mut raw = Vec::new();
    if stdout.take(16 * 1024).read_to_end(&mut raw).is_err() {
        return Auth::Unknown;
    }
    let status = serde_json::from_slice::<serde_json::Value>(&raw).ok();
    match status.as_ref().and_then(|json| json.get("loggedIn")).and_then(serde_json::Value::as_bool) {
        Some(true) => Auth::SignedIn,
        Some(false) => Auth::SignedOut,
        None => Auth::Unknown,
    }
}

fn check_codex(executable: Option<PathBuf>) -> Auth {
    let Some(executable) = executable else { return Auth::Missing };
    let Ok(mut child) = Command::new(executable).args(["login", "status"]).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::piped()).spawn()
    else {
        return Auth::Unknown;
    };
    let Some(status) = wait_with_deadline(&mut child) else { return Auth::Unknown };
    if status.success() {
        return Auth::SignedIn;
    }
    let Some(stderr) = child.stderr.take() else { return Auth::Unknown };
    let mut raw = Vec::new();
    // The CLI prints "Not logged in" on stderr. Other failures can also exit with code 1.
    if stderr.take(16 * 1024).read_to_end(&mut raw).is_ok() && raw.split(|byte| *byte == b'\n').any(|line| line.trim_ascii() == b"Not logged in") {
        Auth::SignedOut
    } else {
        Auth::Unknown
    }
}

fn wait_with_deadline(child: &mut Child) -> Option<ExitStatus> {
    let until = Instant::now() + CHECK_TIMEOUT;
    loop {
        match child.try_wait() {
            Ok(Some(status)) => return Some(status),
            Ok(None) if Instant::now() < until => std::thread::sleep(Duration::from_millis(40)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return None;
            }
        }
    }
}

fn open_login() -> bool {
    cfg!(target_os = "macos") && find_claude().is_some_and(|path| terminal_login(&path))
}

fn terminal_login(path: &Path) -> bool {
    const SCRIPT: &str = r#"
on run argv
    set invocation to (quoted form of (item 1 of argv)) & " auth login"
    tell application id "com.apple.Terminal"
        do script invocation
        activate
    end tell
end run
"#;
    // Keep the executable path in its own argument. AppleScript quotes it for the terminal shell.
    Command::new("/usr/bin/osascript")
        .args(["-e", SCRIPT, "--"])
        .arg(path)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|status| status.success())
}

#[cfg(feature = "test-support")]
pub fn test_codex_status(executable: Option<PathBuf>) -> Auth {
    check_codex(executable)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preferences_without_codex_never_schedule_a_codex_check() {
        let ctx = egui::Context::default();
        let mut setup = Setup::new(false);
        let (_auth, pending) = mpsc::channel();
        setup.pending = Some(pending);

        setup.start_preferences(&ctx);
        setup.refresh_preferences(&ctx);
        assert_eq!(setup.codex, Auth::Unchecked);
        assert!(setup.codex_pending.is_none());
        assert!(!setup.preferences(Integration::Enabled).checks_codex);

        setup.codex = Auth::SignedOut;
        assert_eq!(setup.poll_codex(&ctx, true, |key| key), None);
        assert_eq!(setup.codex, Auth::SignedOut);
        assert!(setup.codex_pending.is_none());
    }
}
