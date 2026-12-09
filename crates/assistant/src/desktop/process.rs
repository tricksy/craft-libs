//! Desktop child process for the assistant. The UI queues writes and receives complete records.

use std::collections::BTreeMap;
use std::ffi::{OsStr, OsString};
use std::fs::File;
use std::io::{self, BufRead as _, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitStatus, Stdio};
use std::sync::mpsc::{self, Receiver, Sender};
use std::thread;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tempfile::{NamedTempFile, TempDir};

use super::plugin;
use super::protocol::{self, Model};
use super::{App, LaunchPolicy};
use crate::Translate;

const POLL_INTERVAL: Duration = Duration::from_millis(200);
const PIPE_DRAIN_TIMEOUT: Duration = Duration::from_secs(1);
const VISUAL_DESIGN_DEFAULTS: &str = include_str!("../../plugin/visual-design-defaults.md");

#[derive(Debug)]
pub enum StartError {
    MissingClaude,
    MissingBridge,
    TokenFile,
    WorkingDirectory,
    Launch(io::Error),
}

pub(super) struct Redactions(Vec<String>, Translate);

impl Redactions {
    pub(super) fn new(translate: Translate) -> Self {
        Self(Vec::new(), translate)
    }

    fn from_token_file(path: &Path, translate: Translate) -> Result<Self, StartError> {
        let token = std::fs::read_to_string(path).map_err(|_| StartError::TokenFile)?;
        let mut redactions = Self::new(translate);
        let token = token.trim();
        redactions.add(token);
        redactions.add(&token.to_ascii_lowercase());
        redactions.add(&path.to_string_lossy());
        if let Ok(path) = path.canonicalize() {
            redactions.add(&path.to_string_lossy());
        }
        Ok(redactions)
    }

    fn add(&mut self, value: &str) {
        if value.is_empty() || self.0.iter().any(|old| old == value) {
            return;
        }
        self.0.push(value.to_owned());
        if let Ok(encoded) = serde_json::to_string(value)
            && let Some(escaped) = encoded.strip_prefix('"').and_then(|s| s.strip_suffix('"'))
            && escaped != value
        {
            self.0.push(escaped.to_owned());
        }
    }

    pub(super) fn redact(&self, text: &mut String) {
        for secret in &self.0 {
            if text.contains(secret) {
                *text = text.replace(secret, (self.1)("[redacted]"));
            }
        }
    }

    pub(super) fn permits_session_id(&self, id: &str) -> bool {
        !self.0.iter().any(|secret| id.contains(secret))
    }
}

pub(super) enum Output {
    Stdout(String),
    Stderr(String),
    ReaderClosed,
    /// A line could not be written. `submission` is true when that line was the person's message, so it never
    /// reached Claude; a failed permission answer, interrupt or clean-up line says nothing about any message.
    WriteFailed {
        error: io::Error,
        submission: bool,
    },
}

struct Input {
    line: String,
    submission: bool,
}

pub(super) struct Process {
    pub port: u16,
    pub model: Model,
    pub has_design_skills: bool,
    child: Child,
    stdin: Sender<Input>,
    output: Receiver<Output>,
    reader_count: usize,
    exited: Option<(ExitStatus, Instant)>,
    _private_mcp_config: Option<NamedTempFile>,
    _plugins: Vec<TempDir>,
}

pub(super) struct Launch<'a> {
    pub port: u16,
    pub token_file: &'a Path,
    pub directory: Option<&'a Path>,
    pub resume: Option<&'a str>,
    pub model: Model,
}

pub(super) type Spawn<A> = fn(Launch<'_>, &<A as App>::Knowledge, &egui::Context) -> Result<(Process, Redactions), StartError>;

impl Process {
    pub(super) fn start<A: App>(launch: Launch<'_>, knowledge: &A::Knowledge, ctx: &egui::Context) -> Result<(Self, Redactions), StartError> {
        let claude = find_claude().ok_or(StartError::MissingClaude)?;
        let exe = std::env::current_exe().map_err(StartError::Launch)?;
        let cli = sibling_cli(&exe, A::LAUNCH.cli_name)?;
        let absolute_token_file = std::path::absolute(launch.token_file).map_err(|_| StartError::TokenFile)?;
        let mut redactions = Redactions::from_token_file(&absolute_token_file, A::TEXT.translate)?;
        let directory = launch.directory.ok_or(StartError::WorkingDirectory)?;
        std::fs::create_dir_all(directory).map_err(|_| StartError::WorkingDirectory)?;
        let app_plugins = A::plugin_folders(&exe);
        cli.to_str().ok_or(StartError::MissingBridge)?;
        absolute_token_file.to_str().ok_or(StartError::TokenFile)?;
        let (plugins, folders) = plugin::prepare(A::embedded_plugins(), app_plugins).map_err(StartError::Launch)?;
        let servers = A::extra_servers(&cli, folders.get(1).map(PathBuf::as_path), knowledge)?;
        let config = mcp_config(&cli, &absolute_token_file, launch.port, A::LAUNCH.server_name, servers, &mut redactions)?;

        let mut command = Command::new(claude);
        command.args(arguments(&launch, &A::LAUNCH, &A::allowed_tools(knowledge), &folders, config.argument())).current_dir(directory);
        let mut process = Self::spawn(command, launch.port, launch.model, plugins, A::LAUNCH.removed_environment, ctx).map_err(StartError::Launch)?;
        if let McpConfig::Private(file) = config {
            process._private_mcp_config = Some(file);
        }
        Ok((process, redactions))
    }

    pub(super) fn classify(directory: Option<&Path>, text: &str, policy: &LaunchPolicy, ctx: &egui::Context) -> Result<Self, StartError> {
        let claude = find_claude().ok_or(StartError::MissingClaude)?;
        let directory = directory.ok_or(StartError::WorkingDirectory)?;
        std::fs::create_dir_all(directory).map_err(|_| StartError::WorkingDirectory)?;
        let mut command = Command::new(claude);
        command
            .args([
                "-p",
                "--model",
                Model::Haiku.alias(),
                "--tools",
                "",
                "--disallowedTools",
                "mcp__*",
                "--strict-mcp-config",
                "--mcp-config",
                r#"{"mcpServers":{}}"#,
                "--setting-sources",
                "",
                "--disable-slash-commands",
                "--no-session-persistence",
                "--max-turns",
                "1",
                "--system-prompt",
                policy.classifier_prompt,
                "--input-format",
                "stream-json",
                "--output-format",
                "stream-json",
                "--verbose",
            ])
            .env("CLAUDE_CODE_SKIP_PROMPT_HISTORY", "1")
            .current_dir(directory);
        let process = Self::spawn(command, 0, Model::Haiku, Vec::new(), policy.removed_environment, ctx).map_err(StartError::Launch)?;
        if !process.send(&protocol::user(text)) {
            return Err(StartError::Launch(missing_pipe()));
        }
        Ok(process)
    }

    pub(super) fn spawn(
        mut command: Command,
        port: u16,
        model: Model,
        plugins: Vec<TempDir>,
        removed_environment: &[&str],
        ctx: &egui::Context,
    ) -> io::Result<Self> {
        for name in removed_environment {
            command.env_remove(name);
        }
        let child = command.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn()?;

        let (stdin, input) = mpsc::channel();
        let (send, output) = mpsc::channel();
        let mut process = Self {
            port,
            model,
            has_design_skills: !plugins.is_empty(),
            child,
            stdin,
            output,
            reader_count: 2,
            exited: None,
            _private_mcp_config: None,
            _plugins: plugins,
        };
        process.connect_pipes(input, &send, ctx)?;
        Ok(process)
    }

    fn connect_pipes(&mut self, input: Receiver<Input>, output: &Sender<Output>, ctx: &egui::Context) -> io::Result<()> {
        let stdin = self.child.stdin.take().ok_or_else(missing_pipe)?;
        let stdout = self.child.stdout.take().ok_or_else(missing_pipe)?;
        let stderr = self.child.stderr.take().ok_or_else(missing_pipe)?;
        spawn_reader(stdout, Output::Stdout, output.clone(), ctx.clone())?;
        spawn_reader(stderr, Output::Stderr, output.clone(), ctx.clone())?;
        let (output, ctx) = (output.clone(), ctx.clone());
        thread::Builder::new().name("assistant-stdin".into()).spawn(move || write_lines(stdin, input, &output, &ctx))?;
        Ok(())
    }

    /// A child that echoes every message back, standing in for Claude Code in tests.
    #[cfg(all(test, unix))]
    pub(super) fn echo(ctx: &egui::Context) -> io::Result<Self> {
        Self::spawn(Command::new("cat"), 0, Model::Sonnet, Vec::new(), &[], ctx)
    }

    pub(super) fn send(&self, message: &Value) -> bool {
        self.stdin.send(Input { line: message.to_string(), submission: false }).is_ok()
    }

    pub(super) fn submit(&self, text: &str) -> bool {
        self.stdin.send(Input { line: protocol::user(text).to_string(), submission: true }).is_ok()
    }

    #[cfg(all(test, unix))]
    pub(super) fn echoed(&self) -> Value {
        match self.output.recv_timeout(Duration::from_secs(5)).expect("child output") {
            Output::Stdout(line) => serde_json::from_str(&line).expect("echoed JSON"),
            _ => panic!("expected a line echoed by the child"),
        }
    }

    pub(super) fn drain(&mut self, mut handle: impl FnMut(Output)) {
        for output in self.output.try_iter() {
            match output {
                Output::ReaderClosed => self.reader_count -= 1,
                Output::WriteFailed { .. } => {
                    // Stdin is unusable. Finish collecting the child's status and stderr.
                    let _ = self.child.kill();
                    handle(output);
                }
                _ => handle(output),
            }
        }
    }

    #[cfg(feature = "test-support")]
    pub(super) fn test_terminate(&mut self) -> io::Result<()> {
        self.child.kill()?;
        self.child.wait().map(|_| ())
    }

    pub(super) fn connection_id(&self) -> Option<u32> {
        self.exited.is_none().then(|| self.child.id())
    }

    fn observe_exit(&mut self) -> io::Result<()> {
        if self.exited.is_none() {
            self.exited = self.child.try_wait()?.map(|status| (status, Instant::now()));
        }
        Ok(())
    }

    pub(super) fn refresh_connection_id(&mut self) -> Option<u32> {
        self.observe_exit().ok()?;
        self.connection_id()
    }

    pub(super) fn exit(&mut self, ctx: &egui::Context) -> io::Result<Option<ExitStatus>> {
        self.observe_exit()?;
        if let Some((status, since)) = self.exited
            && (self.reader_count == 0 || since.elapsed() >= PIPE_DRAIN_TIMEOUT)
        {
            return Ok(Some(status));
        }
        // A subprocess can inherit a pipe. Poll the process itself in case it dies without EOF.
        ctx.request_repaint_after(POLL_INTERVAL);
        Ok(None)
    }
}

impl Drop for Process {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn missing_pipe() -> io::Error {
    io::Error::other("child pipe unavailable")
}

fn spawn_reader(reader: impl io::Read + Send + 'static, output: fn(String) -> Output, sender: Sender<Output>, ctx: egui::Context) -> io::Result<()> {
    thread::Builder::new().name("assistant-output".into()).spawn(move || {
        let mut reader = BufReader::new(reader);
        let mut line = Vec::new();
        while let Ok(1..) = reader.read_until(b'\n', &mut line) {
            if let Ok(text) = std::str::from_utf8(&line)
                && !notify(&sender, output(text.trim_end_matches(['\r', '\n']).to_owned()), &ctx)
            {
                return;
            }
            line.clear();
        }
        notify(&sender, Output::ReaderClosed, &ctx);
    })?;
    Ok(())
}

fn write_lines(mut stdin: impl Write, input: Receiver<Input>, output: &Sender<Output>, ctx: &egui::Context) {
    for Input { line, submission } in input {
        if let Err(err) = writeln!(stdin, "{line}").and_then(|()| stdin.flush()) {
            notify(output, Output::WriteFailed { error: err, submission }, ctx);
            break;
        }
    }
}

fn notify(sender: &Sender<Output>, output: Output, ctx: &egui::Context) -> bool {
    if sender.send(output).is_err() {
        return false;
    }
    ctx.request_repaint_of(egui::ViewportId::ROOT);
    true
}

#[derive(Deserialize)]
struct ClaudeConfig {
    #[serde(default, rename = "mcpServers")]
    servers: BTreeMap<String, Value>,
}

#[derive(Deserialize, Serialize)]
struct StdioServer {
    #[serde(default, rename = "type", skip_serializing_if = "Option::is_none")]
    transport: Option<String>,
    command: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    args: Vec<String>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    env: BTreeMap<String, String>,
}

pub fn configured_stdio_server(name: &str, config_dir: Option<&Path>, home: Option<&Path>) -> Option<McpServer> {
    let files = match config_dir.filter(|dir| !dir.as_os_str().is_empty()) {
        Some(dir) => [dir.join(".claude.json"), dir.join("settings.json")],
        None => {
            let home = home?;
            [home.join(".claude.json"), home.join(".claude").join("settings.json")]
        }
    };
    let entry = files.into_iter().find_map(|file| {
        let file = File::open(file).ok()?;
        let mut config: ClaudeConfig = serde_json::from_reader(BufReader::new(file)).ok()?;
        config.servers.remove(name).filter(|entry| !entry.is_null())
    })?;
    let server: StdioServer = serde_json::from_value(entry).ok()?;
    if server.command.trim().is_empty() || !matches!(server.transport.as_deref(), None | Some("stdio")) {
        return None;
    }
    let redactions = server.args.iter().chain(server.env.values()).cloned().collect();
    Some(McpServer { name: name.to_owned(), entry: serde_json::to_value(server).ok()?, private: true, redactions })
}

enum McpConfig {
    Inline(String),
    Private(NamedTempFile),
}

impl McpConfig {
    fn argument(&self) -> &OsStr {
        match self {
            Self::Inline(json) => OsStr::new(json),
            Self::Private(file) => file.path().as_os_str(),
        }
    }
}

/// An additional app-supplied MCP server. Sensitive entries go in a private file.
pub struct McpServer {
    pub name: String,
    pub entry: Value,
    pub private: bool,
    pub redactions: Vec<String>,
}

fn mcp_config(
    cli: &Path,
    token_file: &Path,
    port: u16,
    name: &str,
    servers: Vec<McpServer>,
    redactions: &mut Redactions,
) -> Result<McpConfig, StartError> {
    let cli = cli.to_str().ok_or(StartError::MissingBridge)?;
    let token_file = token_file.to_str().ok_or(StartError::TokenFile)?;
    let mut config = json!({
        "mcpServers": {
            name: {
                "command": cli,
                "args": ["mcp", "--bridge", port.to_string(), "--control-token-file", token_file],
                "env": {"CRAFT_ASSISTANT_BRIDGE": "1"}
            }
        }
    });
    let private = servers.iter().any(|server| server.private);
    let mut deferred = Vec::new();
    for server in servers {
        config["mcpServers"][server.name] = server.entry;
        if server.private {
            deferred.extend(server.redactions);
        } else {
            for value in server.redactions {
                redactions.add(&value);
            }
        }
    }
    if !private {
        return Ok(McpConfig::Inline(config.to_string()));
    }
    let mut file = tempfile::Builder::new().prefix("studio-mcp-").suffix(".json").tempfile().map_err(StartError::Launch)?;
    serde_json::to_writer(file.as_file_mut(), &config).map_err(|err| StartError::Launch(err.into()))?;
    redactions.add(&file.path().to_string_lossy());
    for value in deferred {
        redactions.add(&value);
    }
    Ok(McpConfig::Private(file))
}

fn arguments(launch: &Launch<'_>, policy: &LaunchPolicy, allowed: &str, plugins: &[PathBuf], config: &OsStr) -> Vec<OsString> {
    let mut args: Vec<OsString> = [
        "-p",
        "--model",
        launch.model.alias(),
        "--input-format",
        "stream-json",
        "--output-format",
        "stream-json",
        "--verbose",
        "--permission-prompt-tool",
        "stdio",
        "--permission-mode",
        "default",
        "--setting-sources",
        "",
        "--strict-mcp-config",
        "--mcp-config",
    ]
    .into_iter()
    .map(OsString::from)
    .collect();
    args.push(config.to_owned());
    let system_prompt = format!("{}\n\n{VISUAL_DESIGN_DEFAULTS}", policy.system_prompt);
    args.extend(
        ["--settings", policy.control_settings, "--allowedTools", allowed, "--append-system-prompt", &system_prompt].into_iter().map(OsString::from),
    );
    for plugin in plugins {
        args.extend([OsString::from("--plugin-dir"), plugin.as_os_str().to_owned()]);
    }
    if let Some(session) = launch.resume.filter(|session| !session.is_empty()) {
        args.extend([OsString::from("--resume"), OsString::from(session)]);
    }
    args
}

/// Find the app's packaged CLI beside its desktop executable.
pub fn sibling_cli(exe: &Path, name: &str) -> Result<PathBuf, StartError> {
    let cli = exe.with_file_name(executable_name(name));
    if !is_executable(&cli) {
        return Err(StartError::MissingBridge);
    }
    Ok(cli)
}

/// One separate, short-lived Claude Code job. The app supplies its arguments and capabilities.
pub struct ClaudeJob(Process);

#[derive(Clone, Copy)]
pub enum JobEvent {
    Result { success: bool },
    WriteFailed,
}

impl ClaudeJob {
    pub fn start(command: Command, removed_environment: &[&str], input: &str, ctx: &egui::Context) -> Result<Self, StartError> {
        let process = Process::spawn(command, 0, Model::Haiku, Vec::new(), removed_environment, ctx).map_err(StartError::Launch)?;
        if !process.send(&protocol::user(input)) {
            return Err(StartError::Launch(missing_pipe()));
        }
        Ok(Self(process))
    }

    pub fn drain(&mut self, mut handle: impl FnMut(JobEvent)) {
        self.0.drain(|output| match output {
            Output::Stdout(line) => {
                for event in protocol::parse(&line) {
                    if let protocol::Event::Result { error, .. } = event {
                        handle(JobEvent::Result { success: error.is_none() });
                    }
                }
            }
            Output::WriteFailed { .. } => handle(JobEvent::WriteFailed),
            Output::Stderr(_) | Output::ReaderClosed => {}
        });
    }

    pub fn exit(&mut self, ctx: &egui::Context) -> io::Result<Option<ExitStatus>> {
        self.0.exit(ctx)
    }
}

/// Launch arguments for tests. Embedded plugins and any private MCP config live as long as this value.
#[cfg(any(test, feature = "test-support"))]
pub struct TestLaunch {
    args: Vec<OsString>,
    _config: McpConfig,
    _plugins: Vec<TempDir>,
}

#[cfg(any(test, feature = "test-support"))]
impl std::ops::Deref for TestLaunch {
    type Target = [OsString];

    fn deref(&self) -> &[OsString] {
        &self.args
    }
}

#[cfg(any(test, feature = "test-support"))]
pub fn test_launch_arguments<A: App>(
    port: u16,
    token_file: &Path,
    cli: &Path,
    executable: &Path,
    knowledge: &A::Knowledge,
) -> Result<TestLaunch, StartError> {
    let launch = Launch { port, token_file, directory: None, resume: None, model: Model::Sonnet };
    let app_plugins = A::plugin_folders(executable);
    let (plugins, folders) = plugin::prepare(A::embedded_plugins(), app_plugins).map_err(StartError::Launch)?;
    let servers = A::extra_servers(cli, folders.get(1).map(PathBuf::as_path), knowledge)?;
    let mut redactions = Redactions::new(A::TEXT.translate);
    let config = mcp_config(cli, token_file, port, A::LAUNCH.server_name, servers, &mut redactions)?;
    let args = arguments(&launch, &A::LAUNCH, &A::allowed_tools(knowledge), &folders, config.argument());
    Ok(TestLaunch { args, _config: config, _plugins: plugins })
}

fn executable_name(base: &str) -> OsString {
    let mut name = OsString::from(base);
    name.push(std::env::consts::EXE_SUFFIX);
    name
}

pub fn find_claude() -> Option<PathBuf> {
    find_cli("claude")
}

pub(super) fn find_cli(base: &str) -> Option<PathBuf> {
    let name = executable_name(base);
    let path = std::env::var_os("PATH");
    let home = std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" });
    path.as_deref()
        .into_iter()
        .flat_map(std::env::split_paths)
        .chain(home.map(|home| PathBuf::from(home).join(".local").join("bin")))
        .chain([PathBuf::from("/opt/homebrew/bin"), PathBuf::from("/usr/local/bin")])
        .map(|dir| dir.join(&name))
        .filter_map(|path| std::path::absolute(path).ok())
        .find(|path| is_executable(path))
}

fn is_executable(path: &Path) -> bool {
    let Ok(metadata) = path.metadata() else { return false };
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        metadata.is_file() && metadata.permissions().mode() & 0o111 != 0
    }
    #[cfg(not(unix))]
    metadata.is_file()
}

#[cfg(test)]
mod tests {
    use super::super::fixtures::{Fixture, FixtureApp};
    use super::*;

    #[test]
    fn launch_args_use_the_live_bridge_and_only_resume_a_saved_session() -> Result<(), &'static str> {
        let cli = Path::new("/editor/with spaces/photocraft-cli");
        let token_file = Path::new("/settings/agent-control.token");
        for resume in [None, Some("prior-conversation")] {
            let launch = Launch { port: 49324, token_file, directory: None, resume, model: Model::Opus };
            let config = mcp_config(cli, token_file, launch.port, "ai-cursor-studio", Vec::new(), &mut Redactions::new(|s| s))
                .map_err(|_| "could not build config")?;
            let args = arguments(&launch, &<Fixture as App>::LAUNCH, "Skill,Agent,Task", &[], config.argument());
            let value_of = |flag: &str| args.windows(2).find(|pair| pair[0] == flag).and_then(|pair| pair[1].to_str());
            assert_eq!(value_of("--resume"), resume);
            assert_eq!(value_of("--model"), Some("opus"));
            let prompt = value_of("--append-system-prompt").ok_or("no appended system prompt")?;
            assert!(prompt.starts_with(<Fixture as App>::LAUNCH.system_prompt));
            assert_eq!(prompt.matches(VISUAL_DESIGN_DEFAULTS).count(), 1);
            assert_eq!(args.iter().filter(|arg| *arg == "--append-system-prompt").count(), 1);
            let config: Value = serde_json::from_str(value_of("--mcp-config").ok_or("no MCP config")?).map_err(|_| "invalid MCP config")?;
            let server = &config["mcpServers"]["ai-cursor-studio"];
            assert_eq!(server["command"].as_str(), cli.to_str());
            assert_eq!(server["args"][2], "49324");
            assert_eq!(server["args"][4].as_str(), token_file.to_str());
            assert_eq!(server["env"]["CRAFT_ASSISTANT_BRIDGE"], "1");
            assert!(!args.iter().any(|arg| arg.to_string_lossy().contains("example-token-content")));
        }
        Ok(())
    }

    #[test]
    fn global_ccc_stdio_entry_is_the_only_import_and_uses_a_private_config_file() -> Result<(), Box<dyn std::error::Error>> {
        let home = tempfile::tempdir()?;
        let alternate = tempfile::tempdir()?;
        let config_file = alternate.path().join(".claude.json");
        std::fs::write(home.path().join(".claude.json"), r#"{"mcpServers":{"ccc_db":{"command":"use-home"}}}"#)?;
        let server = json!({"type":"stdio", "command":"example", "args":["argument-placeholder"], "env":{"TOKEN":"secret-placeholder"}});
        let profile = json!({
            "env": {"SHOULD_NOT_COPY": "global-placeholder"},
            "mcpServers":{"ccc_db":server, "other-service":{"command":"no"}},
            "projects":{"some-project":{"mcpServers":{"ccc_db":{"command":"project"}}}}
        });
        std::fs::write(&config_file, profile.to_string())?;

        let global = configured_stdio_server("ccc_db", None, Some(home.path())).ok_or("missing home profile")?;
        assert_eq!(global.entry["command"], "use-home");
        let ccc = configured_stdio_server("ccc_db", Some(alternate.path()), Some(home.path())).ok_or("missing alternate profile")?;
        assert_eq!(ccc.entry["command"], "example");
        let token_file = Path::new("/editor/control.token");
        let launch = Launch { port: 49324, token_file, directory: None, resume: None, model: Model::Opus };
        let mut redactions = Redactions::new(|s| s);
        let config = mcp_config(Path::new("/editor/photocraft-cli"), token_file, launch.port, "ai-cursor-studio", vec![ccc], &mut redactions)
            .map_err(|_| "could not build config")?;
        let McpConfig::Private(file) = &config else { return Err("sensitive config must be private".into()) };
        let path = file.path().to_owned();
        let args = arguments(&launch, &<Fixture as App>::LAUNCH, "Skill,Agent,Task", &[], config.argument());
        assert_eq!(args.windows(2).find(|pair| pair[0] == "--mcp-config").map(|pair| pair[1].as_os_str()), Some(path.as_os_str()));
        assert!(!args.iter().any(|arg| arg.to_string_lossy().contains("placeholder")));
        let contents: Value = serde_json::from_reader(std::fs::File::open(&path)?)?;
        assert_eq!(contents["mcpServers"]["ccc_db"], server);
        assert_eq!(contents["mcpServers"]["ai-cursor-studio"]["args"][2], "49324");
        assert_eq!(contents["mcpServers"].as_object().map(|servers| servers.len()), Some(2));
        assert!(contents.get("env").is_none());
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            assert_eq!(std::fs::metadata(&path)?.permissions().mode() & 0o077, 0);
        }
        let mut diagnostic = "argument-placeholder secret-placeholder".to_owned();
        redactions.redact(&mut diagnostic);
        assert!(!diagnostic.contains("placeholder"));
        drop(config);
        assert!(!path.exists());

        std::fs::write(config_file, r#"{"mcpServers":{"ccc_db":{"type":"http","command":"no","url":"https://example.test"}}}"#)?;
        assert!(configured_stdio_server("ccc_db", Some(alternate.path()), Some(home.path())).is_none());
        Ok(())
    }

    #[test]
    fn transcript_redacts_paths_in_text_and_json() {
        let mut guard = Redactions::new(|s| s);
        guard.add(r#"C:\example\bridge.token"#);
        guard.add("example-token-content");
        let mut rendered = r#"C:\\example\\bridge.token: example-token-content"#.to_owned();
        guard.redact(&mut rendered);
        assert!(!rendered.contains("bridge.token"));
        assert!(!rendered.contains("example-token-content"));
    }

    #[test]
    fn launch_args_put_the_shared_plugin_before_any_app_plugin() -> io::Result<()> {
        let token_file = Path::new("/settings/agent-control.token");
        let app_plugin = PathBuf::from("/editor/Studio App/Resources/assistant-plugin");
        let launch = Launch { port: 49324, token_file, directory: None, resume: None, model: Model::Sonnet };
        for apps in [vec![app_plugin.clone()], Vec::new()] {
            let (dirs, folders) = plugin::prepare(&[], apps.clone())?;
            let args = arguments(&launch, &<Fixture as App>::LAUNCH, "Skill,Agent,Task", &folders, OsStr::new(r#"{"mcpServers":{}}"#));
            let plugins: Vec<_> = args.windows(2).filter(|pair| pair[0] == "--plugin-dir").map(|pair| Path::new(&pair[1])).collect();
            assert_eq!(plugins.first().copied(), Some(dirs[0].path()));
            assert_eq!(plugins[1..], apps);
            assert!(args.windows(2).any(|pair| pair[0] == "--allowedTools" && pair[1] == "Skill,Agent,Task"));
        }
        Ok(())
    }

    #[test]
    fn launch_materializes_app_plugins_in_order_before_configuring_extra_servers() -> io::Result<()> {
        let root = tempfile::tempdir()?;
        let filesystem = root.path().join("filesystem-plugin");
        std::fs::create_dir(&filesystem)?;
        let launch = test_launch_arguments::<FixtureApp<false, true>>(
            49324,
            &root.path().join("control.token"),
            &root.path().join("fixture-cli"),
            &root.path().join("fixture"),
            &Default::default(),
        )
        .expect("launch arguments");

        let paths: Vec<_> = launch.windows(2).filter(|pair| pair[0] == "--plugin-dir").map(|pair| PathBuf::from(&pair[1])).collect();
        let [shared, first, second, external] = paths.as_slice() else { panic!("expected four plugin folders") };
        assert!(shared.join("skills/design-check/SKILL.md").is_file());
        assert_eq!(std::fs::read_to_string(first.join("skill.md"))?, "first embedded plugin");
        assert_eq!(std::fs::read_to_string(second.join("skill.md"))?, "second embedded plugin");
        assert_eq!(external, &filesystem);
        let config = launch.windows(2).find(|pair| pair[0] == "--mcp-config").expect("MCP config");
        let config: Value = serde_json::from_str(config[1].to_str().expect("JSON argument"))?;
        assert_eq!(config["mcpServers"]["fixture-extra"]["args"][0].as_str(), first.to_str());

        drop(launch);
        assert!(!shared.exists() && !first.exists() && !second.exists());
        assert!(filesystem.is_dir());
        Ok(())
    }

    #[cfg(unix)]
    #[test]
    fn shared_plugin_is_available_to_the_child_and_removed_on_process_drop() -> io::Result<()> {
        use std::os::unix::fs::PermissionsExt as _;

        let (dirs, folders) = plugin::prepare(&[], Vec::new())?;
        let path = &folders[0];
        assert_eq!(path.metadata()?.permissions().mode() & 0o077, 0);
        let mut command = Command::new("cat");
        command.arg(path.join(".claude-plugin/plugin.json"));
        let process = Process::spawn(command, 49324, Model::Sonnet, dirs, &[], &egui::Context::default())?;
        let Output::Stdout(first_line) = process.output.recv_timeout(Duration::from_secs(5)).expect("child output") else {
            panic!("expected plugin manifest from child");
        };
        assert_eq!(first_line, "{");
        assert!(path.join("skills/design-interview/SKILL.md").is_file());
        assert!(path.join("agents/design-planner.md").is_file());
        drop(process);
        assert!(!path.exists());
        Ok(())
    }
}
