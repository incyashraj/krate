//! The AI provider seam: which coding agents `--agent` can drive.
//!
//! Krate is not tied to one AI. A provider answers four questions -- what it is
//! called, how to check it is installed, how to invoke it headlessly, and how to
//! read its output -- and Krate owns everything else. The prompt, the timeout,
//! the guard against an agent that answered in chat without writing code, and
//! the `check-app` verdict are Krate's authoring policy, identical for every
//! provider, so they cannot drift apart as providers are added.
//!
//! Adding a provider is a new implementation plus one line in [`PROVIDERS`].
//!
//! The design and the verified invocation for each provider we plan to support
//! are in `Plan/ai-providers-2026-08.md`.

use std::process::{Command as ProcessCommand, ExitStatus, Stdio};
use std::time::{Duration, Instant};

/// One AI coding agent Krate knows how to drive.
pub trait AgentProvider: Send + Sync {
    /// The value accepted after `--agent`, e.g. `claude`. Lowercase and stable:
    /// this is a user-facing name that appears in commands people save.
    fn name(&self) -> &'static str;

    /// One line describing the provider, for `--help` and for the listing shown
    /// when someone names a provider that does not exist.
    fn description(&self) -> &'static str;

    /// The executable Krate spawns. Looked up on PATH to decide whether this
    /// provider is available on this machine.
    fn program(&self) -> &'static str;

    /// What to tell someone whose machine does not have this CLI installed.
    fn install_hint(&self) -> &'static str;

    /// The npm package that installs this CLI, when there is one.
    ///
    /// `install_hint` is prose for a person reading a terminal. This is the
    /// same fact in a form a program can act on, so Krate Studio can run the
    /// install itself instead of printing a command and expecting someone to
    /// find a terminal, leave the app, and come back. `None` means the tool
    /// cannot be installed unattended and the hint is the only answer.
    fn install_package(&self) -> Option<&'static str> {
        None
    }

    /// The arguments for one headless authoring run of `prompt`.
    fn author_args(&self, prompt: &str) -> Vec<String>;

    /// The arguments for changing an app somebody else wrote (IC-1038): the
    /// tool may read and write `app_dir`, read `sdk`, and run exactly
    /// `checks`. `None` when the tool has no way to be held to that, and then
    /// it is not used for such an app.
    fn limited_args(
        &self,
        _prompt: &str,
        _app_dir: &str,
        _sdk: &str,
        _checks: &[String],
    ) -> Option<Vec<String>> {
        None
    }

    /// The session id this provider recorded in a finished transcript, if it
    /// exposes one. `None` means the provider cannot resume and every run
    /// cold-starts, which is what every provider did before this existed.
    fn session_id_in_transcript(&self, _transcript: &str) -> Option<String> {
        None
    }

    /// Plan arguments whose OUTPUT carries a recoverable session id, for the
    /// plan-then-build merge: the build resumes the session that planned, so
    /// the request and the agreed plan are already in its context. `None`
    /// keeps the plain plan form and the build cold-starts as before.
    fn plan_args_with_session(&self, _prompt: &str) -> Option<Vec<String>> {
        None
    }

    /// Resume an earlier session AND deliver a large prompt on stdin -- the
    /// combination the plan-then-build merge needs, because the planning
    /// session was toolless and has never seen the inlined essentials.
    fn author_args_stdin_resuming(&self, _session_id: &str) -> Option<Vec<String>> {
        None
    }

    /// The arguments for an authoring run whose prompt arrives on STDIN.
    ///
    /// A prompt carrying the inlined essentials is tens of kilobytes --
    /// beyond the Windows 32K command line. Providers that can read the
    /// prompt from stdin return the argument list for that mode; `None`
    /// keeps the argv form, and large prompts then only ride on platforms
    /// whose argv can carry them.
    fn author_args_stdin(&self) -> Option<Vec<String>> {
        None
    }

    /// The arguments to RESUME an earlier session with a follow-up prompt.
    ///
    /// This is the hot-session lever: a repair round or a revise that resumes
    /// the session which wrote the app skips the whole cold start -- the
    /// agent already holds the pack, the example, and its own code in
    /// context. Measured cold, reading alone was 4 to 11 minutes of every
    /// build. `None` falls back to a cold run.
    fn author_args_resuming(&self, _prompt: &str, _session_id: &str) -> Option<Vec<String>> {
        None
    }

    /// Make a session created in ANOTHER working directory resumable from
    /// `app_dir`, before the resume is attempted. Claude scopes its session
    /// store per directory, so a planning session (made in a temp dir) or a
    /// revise's session (made in the previous build's workspace) is invisible
    /// to `--resume` from the new workspace -- "No conversation found with
    /// session ID", live. Best effort: when it cannot help, the resume fails
    /// and the caller falls back to a fresh run, so nothing here may error.
    fn adopt_session(&self, _session_id: &str, _app_dir: &str) {}

    /// Arguments for a short text-only call: a prompt in, prose out, no
    /// tools, no file edits. Used by `krate plan`, which must answer in
    /// seconds. The default reuses the authoring arguments -- every
    /// provider can serve a text answer through them, just slower --
    /// and providers with a lighter one-shot mode override it.
    fn plan_args(&self, prompt: &str) -> Vec<String> {
        self.author_args(prompt)
    }

    /// A cheap round trip that proves the tool works, not merely that it is on
    /// PATH. Defaults to asking it to echo one word: short enough to be quick,
    /// real enough that an expired sign-in fails it the way it would fail a
    /// genuine authoring run.
    fn probe_args(&self) -> Vec<String> {
        self.author_args("Reply with the single word: ok")
    }

    /// Does this provider keep the person's REAL home when it runs?
    ///
    /// Claude on macOS does: its credential is in the login keychain, which
    /// the Security framework resolves from the real user session whatever
    /// $HOME says, and copying it forks a token that rotates (K-206). Every
    /// other provider is file-based and is confined the ordinary way
    /// (K-179).
    ///
    /// This lives on the provider because the PROBE and the BUILD must
    /// agree. The rule was written in main.rs where authoring runs, and the
    /// probe knew nothing about it -- so each answered about a different
    /// machine. Grok, signed in under the real home and signed out under
    /// the confined one, was probed in the confined home... and reported
    /// ready, because it prints its refusal and exits 0 (K-825).
    fn keeps_real_home(&self) -> bool {
        false
    }

    /// How a person signs in to this tool, read from the tool installed here.
    ///
    /// Sign-in commands move between versions -- Claude Code 2.1 answers
    /// `claude login` with its main help, because the command is `claude
    /// auth login` now -- so each provider reads its own `--help` rather than
    /// remembering a command. Callers go through [`sign_in_for`], which asks
    /// once per process.
    fn sign_in(&self) -> SignIn {
        let path = which_on_path(self.program());
        SignIn::new(&[self.program(), "login"], path, SignInKind::Terminal, None)
    }

    /// Provider-specific spawn setup.
    ///
    /// The default closes stdin, which every provider needs: a headless agent
    /// that inherits the parent's stdin can block forever waiting for input
    /// that never arrives.
    fn configure(&self, command: &mut ProcessCommand) {
        command.stdin(Stdio::null());
    }

    /// Turn one line of the agent's streamed output into a plain-English
    /// progress line, or `None` for lines a person watching does not care
    /// about.
    ///
    /// Best-effort by design: an output shape we do not recognize prints
    /// nothing, and the raw line still reaches the transcript.
    fn progress_line(&self, line: &str) -> Option<String>;

    /// The RAW tool call in a streamed line, as `(tool, target)`, for the
    /// pipeline trace -- not the polished progress sentence.
    ///
    /// `progress_line` only fires for calls that map to a user-facing step, so
    /// it misses the agent's own exploration: on the study's first run, claude
    /// read the pack and the whole example repo with `Bash`/`cat`/`sed`, and
    /// none of it showed up because those are not progress steps. The study
    /// needs the full sequence -- every read, every command -- to answer "what
    /// did it read, and where did it go outside its workspace". This returns the
    /// tool name and its primary argument (a file path or a command) for exactly
    /// that. Default finds nothing; each provider overrides for its own shape.
    fn raw_tool_call(&self, _line: &str) -> Option<(String, String)> {
        None
    }

    /// Whether this provider streams what it is doing while it works.
    ///
    /// Claude Code emits an event per tool call, so a progress display can
    /// follow along. Grok writes one JSON object when the whole run finishes,
    /// so there is genuinely nothing to show in between -- and somebody
    /// watching a still screen for ten minutes concludes it has hung and kills
    /// it. Providers that cannot stream say so, and the front door warns.
    fn reports_progress(&self) -> bool {
        true
    }

    /// Whether the run failed. Exit status is the truth for most providers; one
    /// that reports failure inside its final event can override this.
    fn failed(&self, status: &ExitStatus) -> bool {
        !status.success()
    }

    /// A broken-environment signature in the tool's own output, for a tool that
    /// exits 0 while having actually failed. Returns (reason, remedy) if found.
    ///
    /// Codex logs its Windows sandbox helper failure to stderr and then exits
    /// 0, so status and empty-output checks both pass while every real build
    /// fails. The default finds nothing; codex overrides.
    fn output_failure(&self, _stdout: &str, _stderr: &str) -> Option<(String, Option<String>)> {
        None
    }
}

/// Every provider Krate can drive, in the order they are listed to a person.
///
/// This is the whole registry. A new provider is appended here and nowhere
/// else: `--agent` accepts it, the error listing mentions it, and the
/// installed-check covers it, all from this one line.
pub const PROVIDERS: &[&dyn AgentProvider] = &[
    &ClaudeProvider,
    &CodexProvider,
    &GeminiProvider,
    &CopilotProvider,
    &GrokProvider,
];

/// Look up a provider by the name given to `--agent`.
///
/// Returns a listing error rather than a bare "invalid value", because the
/// useful reply to a name we do not know is the set of names we do know.
pub fn resolve(name: &str) -> Result<&'static dyn AgentProvider, String> {
    let wanted = name.trim().to_ascii_lowercase();
    if let Some(provider) = PROVIDERS.iter().find(|p| p.name() == wanted) {
        return Ok(*provider);
    }
    let mut message = format!("unknown AI provider \"{name}\".\n\nAvailable providers:\n");
    for provider in PROVIDERS {
        message.push_str(&format!(
            "  {:<8} {}\n",
            provider.name(),
            provider.description()
        ));
    }
    message.push_str(
        "\nOr use --author-cmd <command> to drive any other tool: it is handed \
         KRATE_APP_DIR, KRATE_APP_NAME, and KRATE_REQUEST.",
    );
    Err(message)
}

/// Whether this provider's CLI is installed on this machine.
///
/// One shared implementation on purpose: "is this program on PATH" has exactly
/// one right answer, and a provider allowed to define its own could only get it
/// wrong.
/// The first provider whose CLI is on this machine, in PROVIDERS order --
/// the same preference `krate ai` displays. For callers that need "whichever
/// AI the person has" without asking.
pub fn first_installed() -> Option<&'static dyn AgentProvider> {
    PROVIDERS.iter().copied().find(|p| is_installed(*p))
}

pub fn is_installed(provider: &dyn AgentProvider) -> bool {
    which_on_path(provider.program()).is_some()
}

/// What a provider can actually do right now, as opposed to whether its binary
/// exists.
///
/// `is_installed` only looks at PATH, and PATH lies. Tested cold on a clean
/// machine, three of four "installed" tools could not write an app: Claude's
/// sign-in had expired, Codex refused outside a git repository, and Copilot
/// exited 1 with empty stdout *and* empty stderr. Offering those in a menu is
/// worse than not offering them, because the person picks one and blames Krate
/// for the failure.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Readiness {
    /// Ran, answered, and can be used right now.
    Working,
    /// Installed, but refused to work, with the reason it gave.
    NotReady {
        /// One line fit to print in a menu.
        summary: String,
        /// The command that most likely fixes it, if there is an obvious one.
        remedy: Option<String>,
        /// What the tool actually printed, verbatim and trimmed to a few lines.
        ///
        /// `summary` is our reading of that output, and a reading can be
        /// wrong. Claude Code signed in and working in one terminal, while
        /// Krate said "installed but not signed in", is exactly that case
        /// (K-754): both were true -- the tool genuinely printed "Not logged
        /// in" to Krate -- and with only the summary on screen there was no
        /// way to tell a real refusal from a misread, so the person concluded
        /// Krate was wrong about a tool they could see working.
        ///
        /// The tool's own words settle it in one glance, so they are carried
        /// rather than discarded at classification time.
        said: Option<String>,
    },
    /// Not on PATH at all.
    Missing,
}

impl Readiness {
    pub fn is_working(&self) -> bool {
        matches!(self, Readiness::Working)
    }
}

/// How a person signs in to one AI tool: the exact command, and whether it
/// finishes in the browser by itself or needs someone at a keyboard.
///
/// One value feeds both the printed fix (`remedy`, `krate ai`) and the button
/// a GUI offers (`sign_in` in `krate ai --json`), so the two cannot drift.
/// They did: Studio's Sign in typed the bare tool name into a Terminal while
/// the printed fix said `claude login`, which Claude Code 2.1 does not have.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SignIn {
    /// The command as a person types it, program first (`claude auth login`).
    pub argv: Vec<String>,
    /// Where the program really is, when it is installed. A Finder-launched
    /// app's PATH finds none of these tools, so a launcher runs this.
    pub program_path: Option<std::path::PathBuf>,
    pub kind: SignInKind,
    /// The step inside the tool, for one whose sign-in lives in its own
    /// screen rather than in a command ("type /login").
    pub then: Option<&'static str>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SignInKind {
    /// Opens the browser itself, takes the answer back on a local port, and
    /// exits: nothing to type, so no terminal is needed.
    Browser,
    /// Needs a person at a keyboard (a device code, a menu, a `/login`).
    Terminal,
}

impl SignInKind {
    pub fn as_str(self) -> &'static str {
        match self {
            SignInKind::Browser => "browser",
            SignInKind::Terminal => "terminal",
        }
    }
}

impl SignIn {
    pub fn new(
        argv: &[&str],
        program_path: Option<std::path::PathBuf>,
        kind: SignInKind,
        then: Option<&'static str>,
    ) -> Self {
        SignIn {
            argv: argv.iter().map(|a| a.to_string()).collect(),
            program_path,
            kind,
            then,
        }
    }

    /// The command line a person reads and types.
    pub fn command_line(&self) -> String {
        let line = self.argv.join(" ");
        match self.then {
            Some(step) => format!("{line}, then {step}"),
            None => line,
        }
    }

    /// The argv a launcher runs: the program by its full path when known.
    pub fn launch_argv(&self) -> Vec<String> {
        let mut argv = self.argv.clone();
        if let (Some(path), Some(first)) = (&self.program_path, argv.first_mut()) {
            *first = path.display().to_string();
        }
        argv
    }
}

/// [`AgentProvider::sign_in`], asked once per process per provider: reading
/// it runs the tool's `--help`, and one `krate ai --json` needs it for both
/// the remedy and the button.
pub fn sign_in_for(provider: &dyn AgentProvider) -> SignIn {
    use std::collections::HashMap;
    use std::sync::{Mutex, OnceLock};
    static ASKED: OnceLock<Mutex<HashMap<&'static str, SignIn>>> = OnceLock::new();
    let asked = ASKED.get_or_init(|| Mutex::new(HashMap::new()));
    if let Some(known) = asked
        .lock()
        .ok()
        .and_then(|m| m.get(provider.name()).cloned())
    {
        return known;
    }
    let found = provider.sign_in();
    if let Ok(mut m) = asked.lock() {
        m.insert(provider.name(), found.clone());
    }
    found
}

/// The longest a tool's `--help` may take. A help screen is instant; one
/// that is not must not hold up the AI list.
const HELP_TIMEOUT: Duration = Duration::from_secs(8);

/// The subcommands an installed tool's own `--help` lists under
/// `Commands:`, for `program args... --help`. Empty when the help could
/// not be read at all (not installed, hung, crashed), which callers treat
/// as "assume the current release" rather than "the command is gone".
pub fn help_commands(program: &std::path::Path, args: &[&str]) -> Vec<String> {
    help_commands_within(program, args, HELP_TIMEOUT)
}

fn help_commands_within(
    program: &std::path::Path,
    args: &[&str],
    timeout: Duration,
) -> Vec<String> {
    let mut command = ProcessCommand::new(program);
    with_tool_path(&mut command);
    command
        .args(args)
        .arg("--help")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let Ok(mut child) = command.spawn() else {
        return Vec::new();
    };
    let out_pipe = child.stdout.take();
    let err_pipe = child.stderr.take();
    let out = std::thread::spawn(move || read_all(out_pipe));
    let err = std::thread::spawn(move || read_all(err_pipe));
    let started = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(_)) => break,
            Ok(None) if started.elapsed() < timeout => {
                std::thread::sleep(Duration::from_millis(20))
            }
            _ => {
                // Unread, and the readers are left to finish on their own:
                // a grandchild the tool started can hold the pipes open
                // long after the tool itself is gone.
                let _ = child.kill();
                let _ = child.wait();
                return Vec::new();
            }
        }
    }
    let text = format!(
        "{}\n{}",
        out.join().unwrap_or_default(),
        err.join().unwrap_or_default()
    );
    commands_listed(&text)
}

/// The names under a help text's `Commands:` heading. Commander (Claude,
/// Copilot) and clap (Codex, Grok) both print one, two spaces in; a
/// description wrapped onto the next line sits much deeper and is skipped.
fn commands_listed(help: &str) -> Vec<String> {
    let mut names = Vec::new();
    let mut inside = false;
    for line in help.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let indent = line.len() - line.trim_start().len();
        if indent == 0 {
            inside = trimmed
                .trim_end_matches(':')
                .eq_ignore_ascii_case("commands");
            continue;
        }
        if inside && indent <= 4 {
            if let Some(word) = trimmed.split_whitespace().next() {
                names.push(word.trim_end_matches(',').to_string());
            }
        }
    }
    names
}

/// Claude Code's sign-in, for the `claude` at `path`.
///
/// 2.1 (measured on 2.1.353): `claude auth login` opens the browser, takes
/// the answer back on a local port, prints "Login successful." and exits.
/// `claude login` is not a command there -- it prints the main help. Older
/// releases had no `auth` at all and signed in with `/login` inside the
/// tool, and on those `claude auth --help` prints the main help, whose
/// commands do not include `login`.
pub fn claude_sign_in(path: Option<std::path::PathBuf>) -> SignIn {
    let listed = path
        .as_deref()
        .map(|p| help_commands(p, &["auth"]))
        .unwrap_or_default();
    if listed.is_empty() || listed.iter().any(|c| c == "login") {
        SignIn::new(
            &["claude", "auth", "login"],
            path,
            SignInKind::Browser,
            None,
        )
    } else {
        SignIn::new(&["claude"], path, SignInKind::Terminal, Some("type /login"))
    }
}

/// A tool whose sign-in is `<program> login` when its help lists `login`,
/// and a step inside the tool otherwise.
///
/// `unread_means_login` says what a help that could not be read means: yes
/// for a tool whose current release has `login`, no for one that never had.
fn login_or_inside(
    program: &str,
    path: Option<std::path::PathBuf>,
    kind: SignInKind,
    inside: &'static str,
    unread_means_login: bool,
) -> SignIn {
    let listed = path
        .as_deref()
        .map(|p| help_commands(p, &[]))
        .unwrap_or_default();
    if (listed.is_empty() && unread_means_login) || listed.iter().any(|c| c == "login") {
        SignIn::new(&[program, "login"], path, kind, None)
    } else {
        SignIn::new(&[program], path, SignInKind::Terminal, Some(inside))
    }
}

/// Actually run the provider and see whether it answers.
///
/// Deliberately a real invocation rather than a version check: `--version`
/// passes for a tool whose sign-in has expired, which is the single most common
/// way these fail. The prompt is trivial so the round trip is short, and the
/// whole thing is bounded by `timeout` so a hung tool cannot freeze a menu.
/// Read a child pipe to EOF into a String, so a reader thread can keep it
/// drained. Any read error yields what was gathered so far rather than losing
/// it; a missing pipe is an empty string.
fn read_all(pipe: Option<impl std::io::Read>) -> String {
    let mut buf = Vec::new();
    if let Some(mut pipe) = pipe {
        let _ = std::io::Read::read_to_end(&mut pipe, &mut buf);
    }
    String::from_utf8_lossy(&buf).into_owned()
}

/// The home authoring runs under, when it exists.
///
/// Deliberately returns None when the directory is absent rather than
/// creating it: a probe must observe, never set the machine up. On a first
/// run there is nothing to confine to yet, authoring seeds and creates it,
/// and from then on the two agree.
fn probe_home() -> Option<std::path::PathBuf> {
    let home = std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .filter(|h| !h.is_empty())
        .map(std::path::PathBuf::from)?;
    // KRATE_AGENT_HOME=real: no override of HOME at all, so the probe reads
    // the same home the build will (see agent_home_for in main.rs). Kept in
    // step here deliberately: a probe that answers about a different home
    // than the build uses is the bug this function was written to kill.
    if std::env::var("KRATE_AGENT_HOME").is_ok_and(|v| v.trim().eq_ignore_ascii_case("real")) {
        return None;
    }
    let agent_home = home.join(".krate").join("agent-home");
    agent_home.is_dir().then_some(agent_home)
}

/// Claude's sign-in for one run: its current access token, never a copy of
/// the credential (K-882).
///
/// Claude's OAuth refresh tokens ROTATE. Every earlier attempt to let a
/// confined agent sign in handed it a copy of the whole credential -- a
/// keychain export in the Studio, a keychain export or a link in the engine
/// -- and a copy with a refresh token is a second owner of one rotating
/// token. Whichever copy refreshed first killed the other: builds died in
/// about a second with "OAuth session expired and could not be refreshed",
/// and signing in again changed nothing, because it refreshed the keychain
/// and not the copy. Measured on the founder's Mac, 2026-09-27: the build
/// that failed ran with `CLAUDE_CONFIG_DIR` pointing at a copied
/// `.credentials.json`, while `claude auth status` said signed in.
///
/// So the agent gets only the access token, through the variable Claude
/// reads for exactly this (`CLAUDE_CODE_OAUTH_TOKEN`), and cannot refresh
/// anything. When the token is close to expiring, the person's own `claude`
/// -- real home, its own store -- is asked one trivial question first, which
/// refreshes it in place. One owner, always.
pub fn claude_access_token() -> Option<String> {
    let home = real_home()?;
    let (token, expires_ms) = claude_credential(&home)?;
    if !expires_within(expires_ms, CLAUDE_REFRESH_MARGIN) {
        return Some(token);
    }
    refresh_claude_in_place(&home);
    let (token, expires_ms) = claude_credential(&home)?;
    // Still expired after asking the real tool: the sign-in itself is gone,
    // and the agent's own "not logged in" is the true answer.
    (!expires_within(expires_ms, Duration::ZERO)).then_some(token)
}

/// Apply [`claude_access_token`] to a command that runs `claude`.
pub fn with_claude_sign_in(command: &mut ProcessCommand) {
    // Inside the walls around somebody else's app (IC-1038) the sign-in was
    // looked up outside and handed in; there is nowhere to look here.
    if crate::walls::inside() {
        if let Some(token) = std::env::var_os("CLAUDE_CODE_OAUTH_TOKEN") {
            command.env("CLAUDE_CODE_OAUTH_TOKEN", token);
        }
        return;
    }
    if let Some(token) = claude_access_token() {
        command.env("CLAUDE_CODE_OAUTH_TOKEN", token);
    }
}

/// Each AI's sign-in for one run, without a second copy of it (K-882).
///
/// - Claude: its current access token only ([`with_claude_sign_in`]).
/// - Codex and Grok: their own `CODEX_HOME` / `GROK_HOME`. A ChatGPT sign-in keeps a rotating
///   refresh token in `auth.json`, and Krate used to copy that file into the
///   confined home -- the same two-owner fork that killed Claude sign-ins.
///   Pointed at the person's own directory, Codex refreshes the one file in
///   place. Measured: `codex exec` in an empty HOME with CODEX_HOME set
///   answers "ok". A CODEX_HOME the person set themselves is left alone.
pub fn with_sign_in(provider: &str, command: &mut ProcessCommand) {
    match provider {
        "claude" => with_claude_sign_in(command),
        "codex" if std::env::var_os("CODEX_HOME").is_none() => {
            if let Some(home) = real_home() {
                let dir = home.join(".codex");
                if dir.join("auth.json").is_file() {
                    command.env("CODEX_HOME", dir);
                }
            }
        }
        // Grok the same way: its own GROK_HOME, one auth.json.
        "grok" if std::env::var_os("GROK_HOME").is_none() => {
            if let Some(home) = real_home() {
                let dir = home.join(".grok");
                if dir.is_dir() {
                    command.env("GROK_HOME", dir);
                }
            }
        }
        _ => {}
    }
}

/// Refresh when less than this is left: a long build or a revise loop must
/// not outlive its token halfway through.
const CLAUDE_REFRESH_MARGIN: Duration = Duration::from_secs(45 * 60);

/// The person's own home, even when this process runs in the confined one
/// (the Studio sets `HOME` to it on Linux and Windows).
fn real_home() -> Option<std::path::PathBuf> {
    let home = std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .filter(|h| !h.is_empty())
        .map(std::path::PathBuf::from)?;
    real_home_from(home)
}

fn real_home_from(home: std::path::PathBuf) -> Option<std::path::PathBuf> {
    let confined = std::path::Path::new(".krate").join("agent-home");
    if home.ends_with(&confined) {
        return home.parent()?.parent().map(std::path::Path::to_path_buf);
    }
    Some(home)
}

/// The access token and its expiry (ms since the epoch), from wherever
/// Claude itself keeps them: the keychain on macOS, else the file.
fn claude_credential(home: &std::path::Path) -> Option<(String, u64)> {
    // Typed here: only the macOS block below assigns it, and without the
    // annotation Linux and Windows cannot infer it (CI caught that).
    #[allow(unused_mut)]
    let mut text: Option<String> = None;
    #[cfg(target_os = "macos")]
    {
        if let Ok(out) = ProcessCommand::new("/usr/bin/security")
            .args([
                "find-generic-password",
                "-s",
                "Claude Code-credentials",
                "-w",
            ])
            .stdin(Stdio::null())
            .stderr(Stdio::null())
            .output()
        {
            if out.status.success() {
                text = String::from_utf8(out.stdout).ok();
            }
        }
    }
    if text.as_deref().is_none_or(|t| t.trim().is_empty()) {
        text = std::fs::read_to_string(home.join(".claude").join(".credentials.json")).ok();
    }
    parse_claude_credential(text?.trim())
}

fn parse_claude_credential(text: &str) -> Option<(String, u64)> {
    let value: serde_json::Value = serde_json::from_str(text).ok()?;
    let oauth = value.get("claudeAiOauth")?;
    let token = oauth.get("accessToken")?.as_str()?.to_string();
    let expires = oauth.get("expiresAt").and_then(|e| e.as_u64()).unwrap_or(0);
    (!token.is_empty()).then_some((token, expires))
}

fn expires_within(expires_ms: u64, margin: Duration) -> bool {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0);
    expires_ms <= now.saturating_add(margin.as_millis() as u64)
}

/// Ask the person's own `claude`, in their own home, one trivial question:
/// using the session is what refreshes it, in the one place it lives.
fn refresh_claude_in_place(home: &std::path::Path) {
    let Some(path) = which_on_path("claude") else {
        return;
    };
    let scratch = std::env::temp_dir();
    let mut command = ProcessCommand::new(path);
    with_tool_path(&mut command);
    hide_child_console(&mut command);
    command
        .args([
            "-p",
            "Reply with the single word ok",
            "--output-format",
            "text",
        ])
        .env("HOME", home)
        .env_remove("CLAUDE_CONFIG_DIR")
        .env_remove("CLAUDE_CODE_OAUTH_TOKEN")
        .current_dir(&scratch)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    let Ok(mut child) = command.spawn() else {
        return;
    };
    let started = std::time::Instant::now();
    while started.elapsed() < Duration::from_secs(90) {
        if let Ok(Some(_)) = child.try_wait() {
            return;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    let _ = child.kill();
    let _ = child.wait();
}

pub fn probe(provider: &dyn AgentProvider, timeout: Duration) -> Readiness {
    let Some(path) = which_on_path(provider.program()) else {
        return Readiness::Missing;
    };

    let mut command = ProcessCommand::new(&path);
    with_tool_path(&mut command);
    // Probe under the SAME home authoring will use, or the answer is about a
    // different machine than the one that does the work.
    //
    // Authoring confines HOME to ~/.krate/agent-home (K-179) so the agent
    // cannot reach the person's files. The probe did not, so it read the
    // real home, found the person's sign-in, and reported "working" with a
    // green dot -- while every build under the confined home came back "Not
    // signed in". Measured on one machine with one signed-in Grok:
    //   probe (real HOME)        -> working
    //   authoring (confined HOME)-> "Not signed in. Run: grok login ..."
    // That is the green dot above a failing build the first outside user
    // reported, and it made the chip actively misleading (K-190).
    // The home the BUILD will use, which is not the same for every
    // provider (K-825). Asking about a different home than the one that
    // does the work is the bug this whole function was written to avoid.
    if !provider.keeps_real_home() {
        if let Some(home) = probe_home() {
            command.env("HOME", home);
        }
    }
    // The same sign-in the build will use (K-882), or "ready" means
    // something different here than there.
    with_sign_in(provider.name(), &mut command);
    for arg in provider.probe_args() {
        command.arg(arg);
    }
    command
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());

    let started = Instant::now();
    let mut child = match command.spawn() {
        Ok(child) => child,
        Err(err) => {
            return Readiness::NotReady {
                summary: format!("could not be started ({err})"),
                remedy: None,
                // Nothing ran, so there is nothing it said.
                said: None,
            };
        }
    };

    // Drain both pipes in their own threads for the whole run.
    //
    // The single-threaded poll below reads nothing until the process exits, so
    // a chatty tool that fills its ~64KB stderr pipe blocks on the write and
    // never exits -- try_wait returns "still running" forever and even a
    // timeout kill leaves the wedged children behind. A codex whose sandbox
    // helper is broken does exactly this, and a probe meant to CATCH that tool
    // instead hung and piled up processes until the machine bogged down. Two
    // reader threads keep the pipes empty so the child can always make
    // progress -- to its answer, or to its own error and exit.
    let stdout_pipe = child.stdout.take();
    let stderr_pipe = child.stderr.take();
    let out_handle = std::thread::spawn(move || read_all(stdout_pipe));
    let err_handle = std::thread::spawn(move || read_all(stderr_pipe));

    // Poll rather than wait, so a tool that never answers is reported as slow
    // instead of hanging the caller forever.
    loop {
        match child.try_wait() {
            Ok(Some(status)) => {
                let stdout = out_handle.join().unwrap_or_default();
                let stderr = err_handle.join().unwrap_or_default();
                let stdout = stdout.trim().to_string();
                let stderr = stderr.trim().to_string();
                // A tool can exit 0 while its environment is actually broken --
                // codex logs its Windows sandbox helper failure and exits 0
                // anyway. Catch that from the output before trusting the exit
                // code, or the probe passes a tool that fails every real build.
                if let Some((reason, remedy)) = provider.output_failure(&stdout, &stderr) {
                    return Readiness::NotReady {
                        summary: reason,
                        remedy,
                        said: what_it_said(&stdout, &stderr),
                    };
                }
                // Exit 0 with output on *either* stream. Codex reports a
                // healthy login on stderr, so demanding stdout marked a working
                // tool as broken. The empty-and-failed case is still caught
                // below, which is the one that matters.
                //
                // AND the answer has to be the answer.
                //
                // The probe asks for the single word "ok" and then did not
                // look at what came back: any output at all with exit 0 was
                // "Working". A tool that prints its own refusal and exits 0
                // -- Grok does this, reporting `{"type":"error","message":
                // "Not signed in..."}` -- was therefore shown with a green
                // dot and "ready, in use", and every build against it failed
                // in one second. The founder saw "your AI is not signed in"
                // on a screen that listed that AI as ready, switched to the
                // other one, and got the same thing (K-825).
                //
                // The check is the word we asked for, not the absence of
                // scary words: a refusal we have never seen before still
                // fails, because it will not contain "ok" as its answer.
                // Tools wrap it (JSON, quotes, punctuation, a trailing
                // newline), so the test is a whole-word match over the last
                // part of what was said rather than equality.
                if status.success() && !(stdout.is_empty() && stderr.is_empty()) {
                    if said_ok(&stdout, &stderr) {
                        return Readiness::Working;
                    }
                    // It ran, it succeeded, and it did not answer. Whatever
                    // it said instead is the reason -- diagnose reads it the
                    // same way it reads a failure's.
                    return diagnose(provider, &stdout, &stderr);
                }
                return diagnose(provider, &stdout, &stderr);
            }
            Ok(None) => {
                if started.elapsed() >= timeout {
                    // Kill the whole tree, not just the direct child. A hung
                    // codex has spawned a sandbox helper subprocess; killing
                    // only the parent leaves that child running. On Windows
                    // taskkill /T reaches the tree; elsewhere killing the child
                    // is enough because these tools do not detach. The reader
                    // threads end on their own once the pipes close.
                    #[cfg(windows)]
                    crate::winproc::kill_process_tree(child.id());
                    let _ = child.kill();
                    return Readiness::NotReady {
                        summary: format!("did not answer within {}s", timeout.as_secs()),
                        remedy: None,
                        // The reader threads are still attached to a process we
                        // just killed; joining them here is what the comment
                        // above is avoiding. A tool that said nothing in time
                        // has said nothing.
                        said: None,
                    };
                }
                std::thread::sleep(Duration::from_millis(80));
            }
            Err(err) => {
                return Readiness::NotReady {
                    summary: format!("could not be checked ({err})"),
                    remedy: None,
                    said: None,
                };
            }
        }
    }
}

/// Did the tool actually answer the probe's question?
///
/// The probe asks every provider for the single word "ok". A tool that
/// answers something else -- its own "not signed in", a usage limit, a
/// prompt for a password -- has not proved it can author, whatever its
/// exit code says (K-825).
///
/// Deliberately loose about FORM and strict about CONTENT: providers wrap
/// the answer in JSON, quotes, markdown or a trailing newline, and any of
/// those is still an answer. What must be there is the word itself, as a
/// word -- so "not ok", "broken", or a refusal that happens to contain
/// "took" do not pass.
fn said_ok(stdout: &str, stderr: &str) -> bool {
    let blob = format!("{stdout}\n{stderr}").to_lowercase();
    // An error envelope is never an answer, however it exited. Checked
    // first because a tool can print BOTH -- a JSON error object whose
    // message happens to contain the word.
    if blob.contains("\"type\":\"error\"") || blob.contains("\"error\":") {
        return false;
    }
    blob.split(|c: char| !c.is_ascii_alphanumeric())
        .any(|word| word == "ok" || word == "okay")
}

/// Turn whatever the tool printed into one line a person can act on.
///
/// The hardest case is a tool that fails with nothing printed at all. Saying
/// "unknown" is honest and still useful, because the menu can then offer a
/// different AI rather than pretending the choice was fine.
fn diagnose(provider: &dyn AgentProvider, stdout: &str, stderr: &str) -> Readiness {
    let blob = format!("{stdout}\n{stderr}").to_lowercase();
    let name = provider.name();

    // A usage limit is checked FIRST. The tool IS signed in -- it had to be,
    // to be told its plan is used up -- and a limit reply can carry sign-in
    // words anywhere around it (an account URL, "log in to buy credits").
    // Codex's reply was "You've hit your usage limit ... try again at 3:47
    // PM", matched none of the old words ("rate limit", "quota"), fell
    // through to a JSON line about an MCP hook, and Studio offered "Sign in"
    // to somebody who was signed in (K-943).
    if let Some(summary) = usage_limit_summary(&blob, stdout, stderr) {
        return Readiness::NotReady {
            summary,
            remedy: None,
            said: what_it_said(stdout, stderr),
        };
    }

    let (summary, remedy) = if blob.contains("not logged in")
        || blob.contains("unauthorized")
        || blob.contains("authentication")
        || blob.contains("expired")
        || blob.contains("sign in")
        || blob.contains("login")
        || blob.contains("api key")
    {
        (
            "is installed but not signed in".to_string(),
            Some(sign_in_for(provider).command_line()),
        )
    } else if blob.contains("git repository") || blob.contains("not a git repo") {
        (
            "will only run inside a git repository".to_string(),
            Some("git init".to_string()),
        )
    } else if blob.contains("rate limit") || blob.contains("quota") {
        ("has hit its usage limit".to_string(), None)
    } else if blob.contains("requires a newer version")
        || blob.contains("please upgrade to the latest")
        || (blob.contains("model") && blob.contains("not found") && blob.contains("upgrade"))
    {
        // The tool runs but its own service refuses it as out of date. This is
        // the exact state a real codex install was in -- CLI 0.142.0 asking for
        // a model that needs a newer build -- and the old code reported the
        // harmless "Reading additional input from stdin..." notice instead,
        // which told nobody anything.
        (
            "is installed but out of date -- its service asks for a newer version".to_string(),
            Some(match provider.name() {
                "codex" => "npm install -g @openai/codex@latest".to_string(),
                other => format!("update {other} to the latest version"),
            }),
        )
    } else if stdout.is_empty() && stderr.is_empty() {
        ("fails to start, and prints no reason why".to_string(), None)
    } else {
        // The FIRST line is usually not the reason. Codex opens every run with
        // "Reading additional input from stdin...", and reporting that as the
        // verdict hid a perfectly actionable error underneath it. Prefer a line
        // that actually looks like a failure, and only fall back to the first
        // line when nothing does.
        let looks_like_error = |l: &str| {
            let low = l.to_lowercase();
            (low.contains("error")
                || low.contains("failed")
                || low.contains("cannot")
                || low.contains("not found")
                || low.contains("refused")
                || low.contains("denied"))
                && !low.contains("reading additional input")
        };
        let lines: Vec<&str> = stderr
            .lines()
            .chain(stdout.lines())
            .map(str::trim)
            .filter(|l| !l.is_empty())
            .collect();
        let chosen = lines
            .iter()
            .copied()
            .find(|l| looks_like_error(l))
            .or_else(|| lines.first().copied())
            .unwrap_or("failed for an unknown reason");
        // Pull the human sentence out of a JSON error blob when there is one,
        // so a person reads the message rather than the envelope.
        let message = extract_json_message(chosen).unwrap_or_else(|| chosen.to_string());
        let clipped: String = message.chars().take(120).collect();
        (clipped, None)
    };

    let _ = name;
    Readiness::NotReady {
        summary,
        remedy,
        said: what_it_said(stdout, stderr),
    }
}

/// "is signed in, but has hit its usage limit" -- and when it resets, if the
/// tool said -- for any of the ways the tools word a spent plan. `blob` is
/// the lower-cased pair of streams; the time is read from the originals so
/// "3:47 PM" keeps its case.
fn usage_limit_summary(blob: &str, stdout: &str, stderr: &str) -> Option<String> {
    const LIMIT: &[&str] = &[
        "usage limit",
        "hit your limit",
        "limit reached",
        "limit exceeded",
        "rate limit",
        "rate-limit",
        "quota",
        "too many requests",
        "out of credits",
        "insufficient credits",
        "purchase more credits",
    ];
    if !LIMIT.iter().any(|w| blob.contains(w)) {
        return None;
    }
    let original = format!("{stdout}\n{stderr}");
    let lower = original.to_lowercase();
    let when = lower.find("try again at").map(|at| {
        let rest = &original[at + "try again at".len()..];
        rest.trim_start()
            .split(['.', '\n', '"', ','])
            .next()
            .unwrap_or("")
            .trim()
            .chars()
            .take(24)
            .collect::<String>()
    });
    Some(match when.filter(|w| !w.is_empty()) {
        Some(w) => format!("is signed in, but has hit its usage limit -- it resets at {w}"),
        None => "is signed in, but has hit its usage limit".to_string(),
    })
}

/// What the tool printed, trimmed to something a person will actually read.
///
/// Both streams, in the order a terminal would have shown them, minus the
/// noise that is present on every run and means nothing: Claude Code prints a
/// block of permission-rule warnings from the repository's own settings before
/// it says anything about itself, and 39 lines of those above the one line
/// that matters is how evidence gets skipped.
///
/// Capped at 6 lines and 600 characters. Not truncation for its own sake --
/// this text goes on a chip in the AI picker, and a field that can be a
/// thousand lines long is a field the UI has to hide, which is the bug this
/// exists to fix.
///
/// JSON envelopes are unwrapped to the sentence inside them, and dropped when
/// they contain none. Claude's probe runs with streaming JSON output, so its
/// first line is a 2,000-character `{"type":"system","subtype":"init",...}`
/// listing every tool it loaded. Passing that through verbatim replaces one
/// misleading screen with a wall of machine noise, which is not an
/// improvement: the person still cannot see what went wrong.
fn what_it_said(stdout: &str, stderr: &str) -> Option<String> {
    let keep: Vec<String> = stdout
        .lines()
        .chain(stderr.lines())
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .filter(|l| {
            let low = l.to_lowercase();
            // Per-run chatter, not a statement about the tool's health.
            !low.starts_with("permission allow rule") && !low.contains("reading additional input")
        })
        .filter_map(|l| {
            // A line that is machine structure rather than a sentence: keep
            // only the human message inside it, and drop it when there is
            // none. Judged by what the line LOOKS like, not by whether it
            // parses -- a pretty-printed or truncated envelope is still
            // machine noise, and letting those through the prose branch is
            // how the init event leaked out as `"session_id":"8de9feae",...`.
            let looks_machine = l.starts_with('{')
                || l.starts_with('[')
                || (l.starts_with('"') && l.contains("\":"));
            if looks_machine {
                extract_json_message(l)
            } else {
                Some(l.to_string())
            }
        })
        .filter(|l| !l.trim().is_empty())
        .take(6)
        .collect();
    if keep.is_empty() {
        return None;
    }
    let joined = keep.join("\n");
    if joined.chars().count() > 600 {
        Some(joined.chars().take(600).collect::<String>() + "…")
    } else {
        Some(joined)
    }
}

/// Pull the human sentence out of a JSON error line, if it is one.
///
/// Codex reports failures as `{"type":"error","message":"{\"error\":{\"message\":
/// \"...\"}}"}` -- the sentence a person needs, wrapped in one or two layers of
/// envelope. Showing the raw blob makes a readable error unreadable, so dig for
/// the innermost `message` and show that. Anything unrecognised returns None
/// and the caller keeps the original line.
fn extract_json_message(line: &str) -> Option<String> {
    fn deepest(value: &serde_json::Value) -> Option<String> {
        match value {
            serde_json::Value::Object(map) => {
                // An inner error object wins over the outer wrapper's message.
                if let Some(found) = map.get("error").and_then(deepest) {
                    return Some(found);
                }
                // A streaming tool's final event puts its answer -- including
                // its refusal -- under `result`, not `message`. Claude's probe
                // ends with {"type":"result","is_error":true,
                // "result":"Not logged in · Please run /login"}, and reading
                // only `message` threw away the one sentence that explains the
                // whole screen (K-754). Checked before `message` because the
                // same event also carries a `message` object of token counts.
                if let Some(text) = map.get("result").and_then(|r| r.as_str()) {
                    if !text.trim().is_empty() {
                        return Some(text.to_string());
                    }
                }
                if let Some(msg) = map.get("message") {
                    if let Some(text) = msg.as_str() {
                        // The message may itself be JSON; unwrap once more.
                        if let Ok(inner) = serde_json::from_str::<serde_json::Value>(text) {
                            if let Some(found) = deepest(&inner) {
                                return Some(found);
                            }
                        }
                        return Some(text.to_string());
                    }
                    return deepest(msg);
                }
                None
            }
            _ => None,
        }
    }
    let start = line.find('{')?;
    let value: serde_json::Value = serde_json::from_str(line[start..].trim()).ok()?;
    deepest(&value)
}

/// The error for a provider whose CLI is not installed.
///
/// Without this, asking for a provider you do not have produces a raw spawn
/// failure naming a program you never typed. This says what is missing and how
/// to get it.
pub fn missing_cli_error(provider: &dyn AgentProvider) -> String {
    format!(
        "the `{program}` command is not installed, so Krate cannot use {name} to write your app.\n\n\
         {hint}\n\n\
         Already installed it? Open a new terminal so `{program}` is on your PATH, or use \
         --author-cmd to point Krate straight at it.",
        program = provider.program(),
        name = provider.name(),
        hint = provider.install_hint(),
    )
}

/// The places AI CLIs install, beyond whatever PATH happens to say.
///
/// An app launched from Finder does NOT inherit a shell PATH -- it gets the
/// bare system one. Every AI tool installs somewhere else: npm globals under a
/// version manager, Homebrew, or `~/.local/bin`. So Krate Studio reported
/// "Claude - not installed" on a machine with Claude installed and signed in,
/// while `krate ai` in a terminal said it was working. Same code, different
/// PATH, and the GUI is the one a person actually sees.
///
/// Searched after PATH, so an explicit PATH entry still wins.
fn extra_tool_dirs() -> Vec<std::path::PathBuf> {
    // An explicitly empty PATH means "find nothing", and it must keep meaning
    // that. Tests set `PATH=""` to prove the missing-tool message, and a
    // person who empties PATH is asking for exactly this. Searching our
    // fallback list anyway would make PATH unfalsifiable.
    if matches!(std::env::var("PATH").as_deref(), Ok("")) {
        return Vec::new();
    }

    let mut dirs = Vec::new();
    if let Some(home) = crate::home_dir() {
        // The Rust toolchain: authoring BUILDS the app, and a GUI-launched
        // engine saw no cargo, decided the machine had no compiler, and set
        // off installing one -- with an error tail the studio misread as a
        // sign-in problem. Terminals never hit this because shells carry
        // ~/.cargo/bin.
        dirs.push(home.join(".cargo/bin"));
        // Where Claude Code and many single-binary installers land.
        dirs.push(home.join(".local/bin"));
        // Grok's installer puts its agent here on every OS.
        dirs.push(home.join(".grok/bin"));
        dirs.push(home.join("bin"));
        dirs.push(home.join(".bun/bin"));
        dirs.push(home.join(".volta/bin"));
        dirs.push(home.join(".deno/bin"));
        // A desktop app the person already installed often CARRIES the CLI we
        // need. The ChatGPT app ships a full codex (verified: codex-cli
        // 0.148.0-alpha.15 with `exec`) in Contents/Resources. Somebody who
        // installed the desktop app and does not want a separate CLI install
        // already has everything Krate needs -- we simply were not looking.
        // Checking these costs one stat each and turns "you must install a CLI"
        // into "you are already set up".
        #[cfg(target_os = "macos")]
        {
            for app in [
                "/Applications/ChatGPT.app/Contents/Resources",
                "/Applications/Codex.app/Contents/Resources",
                "/Applications/Claude.app/Contents/Resources",
            ] {
                dirs.push(std::path::PathBuf::from(app));
            }
            // The same apps, installed for one user rather than system-wide.
            for app in [
                "Applications/ChatGPT.app/Contents/Resources",
                "Applications/Codex.app/Contents/Resources",
                "Applications/Claude.app/Contents/Resources",
            ] {
                dirs.push(home.join(app));
            }
        }
        // npm globals under a Node version manager, newest version first.
        for (root, tail) in [
            (home.join(".nvm/versions/node"), "bin"),
            (home.join(".fnm/node-versions"), "installation/bin"),
        ] {
            if let Ok(entries) = std::fs::read_dir(&root) {
                let mut found: Vec<std::path::PathBuf> = entries
                    .filter_map(|e| e.ok())
                    .map(|e| e.path().join(tail))
                    .collect();
                found.sort();
                found.reverse();
                dirs.extend(found);
            }
        }
        dirs.push(home.join(".npm-global/bin"));
    }
    // Homebrew, both architectures, and the usual system prefixes.
    dirs.push(std::path::PathBuf::from("/opt/homebrew/bin"));
    dirs.push(std::path::PathBuf::from("/usr/local/bin"));
    dirs
}

/// Keep a spawned child's console window off the screen when this process
/// has no console of its own.
///
/// A GUI-launched engine has none: the studio spawns it hidden, and a
/// double-clicked engine detaches the console it solely owns. From that
/// state, spawning a console-subsystem child makes Windows mint a brand-new
/// terminal window right on screen -- seen as agent windows popping up over
/// the studio after every probe, each one stealing focus and so triggering
/// the studio's on-focus re-probe into the next popup. With a real terminal
/// attached this does nothing, so CLI runs keep ordinary console behavior.
pub fn hide_child_console(command: &mut ProcessCommand) {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        let attached = unsafe { windows_sys::Win32::System::Console::GetConsoleWindow() };
        if attached.is_null() {
            command.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
        }
    }
    #[cfg(not(windows))]
    {
        let _ = command;
    }
}

/// Give a spawned tool a PATH that includes where tools actually live.
///
/// Finding the binary is only half of it. These CLIs shell out to `node`, to
/// `git`, and to each other, and they read credentials through helpers that
/// have to be findable. Launched from Finder the child inherits a bare system
/// PATH, so a tool that IS signed in reports "not signed in" -- which is what
/// the studio showed for Claude on a machine where it worked fine in a
/// terminal.
///
/// Existing PATH entries keep their priority; the extra directories are
/// appended.
pub fn with_tool_path(command: &mut ProcessCommand) {
    hide_child_console(command);
    let existing = std::env::var_os("PATH").unwrap_or_default();
    let dirs = std::env::split_paths(&existing)
        .chain(extra_tool_dirs())
        .collect::<Vec<_>>();
    if let Ok(joined) = std::env::join_paths(dirs) {
        command.env("PATH", joined);
    }

    // USER, if the launcher did not set it.
    //
    // Claude Code reads its credentials from the login keychain and needs
    // USER to find the entry; without it, a tool that is signed in answers
    // "Not logged in - Please run /login". Measured one variable at a time:
    // USER alone fixes it, and LOGNAME, SHELL and TMPDIR do not. A GUI app
    // launched from Finder does not reliably have USER set, which is why the
    // studio reported "Claude - not installed" on a machine where the same
    // check passed in a terminal.
    if std::env::var_os("USER").is_none() {
        if let Some(home) = crate::home_dir() {
            if let Some(name) = home.file_name() {
                command.env("USER", name);
                command.env("LOGNAME", name);
            }
        }
    }
}

/// Find an executable on PATH, honoring PATHEXT on Windows.
///
/// Also searches [`extra_tool_dirs`], because a GUI app's PATH does not
/// include where these tools live. Without that, the studio tells people
/// their AI is not installed when it is.
/// The LAST match of `"<key>":"<value>"` in a transcript. Last, because a
/// resumed run logs the ids of the sessions it came from too, and the final
/// one is the session this transcript actually is.
fn last_json_string_field(transcript: &str, key: &str) -> Option<String> {
    let needle = format!("\"{key}\":\"");
    let at = transcript.rfind(&needle)?;
    let rest = &transcript[at + needle.len()..];
    let end = rest.find('"')?;
    let value = &rest[..end];
    (!value.is_empty() && value.len() < 128).then(|| value.to_string())
}

pub fn which_on_path(program: &str) -> Option<std::path::PathBuf> {
    let path = std::env::var_os("PATH").unwrap_or_default();
    // On Windows a bare name resolves against a list of extensions; on Unix the
    // file itself must be executable.
    let extensions: Vec<String> = if cfg!(windows) {
        std::env::var("PATHEXT")
            .unwrap_or_else(|_| ".EXE;.CMD;.BAT;.COM".to_string())
            .split(';')
            .filter(|e| !e.is_empty())
            .map(|e| e.to_ascii_lowercase())
            .collect()
    } else {
        Vec::new()
    };

    let searched = std::env::split_paths(&path)
        .chain(extra_tool_dirs())
        .collect::<Vec<_>>();
    for dir in searched {
        if dir.as_os_str().is_empty() {
            continue;
        }
        let direct = dir.join(program);
        if is_executable_file(&direct) {
            return Some(direct);
        }
        for extension in &extensions {
            let candidate = dir.join(format!("{program}{extension}"));
            if is_executable_file(&candidate) {
                return Some(candidate);
            }
        }
    }
    None
}

fn is_executable_file(path: &std::path::Path) -> bool {
    let Ok(metadata) = std::fs::metadata(path) else {
        return false;
    };
    if !metadata.is_file() {
        return false;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        metadata.permissions().mode() & 0o111 != 0
    }
    #[cfg(not(unix))]
    {
        true
    }
}

/// Claude Code, driven headlessly through the `claude` CLI.
pub struct ClaudeProvider;

impl AgentProvider for ClaudeProvider {
    fn name(&self) -> &'static str {
        "claude"
    }

    /// macOS only: the keychain follows the real user session, so confining
    /// HOME would hide the credential rather than protect anything. See the
    /// trait's note and the authoring path in main.rs, which reads this.
    fn keeps_real_home(&self) -> bool {
        cfg!(target_os = "macos")
    }

    fn description(&self) -> &'static str {
        "Claude Code (the `claude` CLI)"
    }

    fn program(&self) -> &'static str {
        "claude"
    }

    fn sign_in(&self) -> SignIn {
        claude_sign_in(which_on_path(self.program()))
    }

    fn install_hint(&self) -> &'static str {
        "Install Claude Code from https://claude.com/claude-code, then run `claude` once to \
         sign in."
    }

    fn install_package(&self) -> Option<&'static str> {
        Some("@anthropic-ai/claude-code")
    }

    fn author_args(&self, prompt: &str) -> Vec<String> {
        [
            "-p",
            prompt,
            // Bash is the flag that makes authoring a loop rather than a single
            // shot: the agent can run `krate check-app .`, read the failure, and
            // fix it. Read/Edit/Write let it write the code; Bash lets it verify.
            "--allowed-tools",
            "Read,Edit,Write,Bash",
            // Streamed JSON events, one object per line, so the progress
            // reporter can say what the agent is doing right now instead of
            // printing dots. The transcript keeps every line either way.
            "--output-format",
            "stream-json",
            "--verbose",
            // bypassPermissions, not acceptEdits. This session is headless, so
            // any permission prompt blocks forever with nobody to clear it.
            // acceptEdits auto-accepts file edits but still prompts on Bash --
            // which meant the agent could not run `krate check-app` at all and
            // fell back to writing code blind, the exact failure the loop exists
            // to prevent. The agent works inside a throwaway app dir on the
            // user's own machine, doing precisely what `krate create` was asked
            // to do, on source that is the person's own. For an app somebody
            // else wrote that is not so: see `limited_args`.
            "--permission-mode",
            "bypassPermissions",
        ]
        .iter()
        .map(|s| s.to_string())
        .collect()
    }

    fn limited_args(
        &self,
        prompt: &str,
        app_dir: &str,
        sdk: &str,
        checks: &[String],
    ) -> Option<Vec<String>> {
        // `//` at the front is Claude's way to write a path from the root.
        let under = |tool: &str, dir: &str| {
            let dir = dir.replace('\\', "/");
            format!("{tool}(//{}/**)", dir.trim_start_matches('/'))
        };
        let mut allow = vec![
            under("Read", app_dir),
            under("Edit", app_dir),
            under("Read", sdk),
        ];
        allow.extend(checks.iter().map(|check| format!("Bash({check})")));
        let settings = serde_json::json!({
            "permissions": { "defaultMode": "dontAsk", "allow": allow },
        });
        Some(
            [
                "-p",
                prompt,
                "--output-format",
                "stream-json",
                "--verbose",
                // No settings, hooks, servers or skills but these: none of
                // the person's, and none that came in the app's folder. File
                // tools stay in the working folder and --add-dir.
                "--restricted",
                "--setting-sources",
                "",
                "--strict-mcp-config",
                "--disable-slash-commands",
                "--settings",
                &settings.to_string(),
                // What is not allowed is refused, and nobody is asked.
                "--permission-mode",
                "dontAsk",
                "--tools",
                "Read,Edit,Write,Glob,Grep,Bash",
                "--add-dir",
                sdk,
            ]
            .iter()
            .map(|s| s.to_string())
            .collect(),
        )
    }

    fn plan_args(&self, prompt: &str) -> Vec<String> {
        // -p alone: pure text one-shot, no tools, no permission machinery.
        // The plan call reads nothing and writes nothing; speed is the
        // feature.
        vec!["-p".to_string(), prompt.to_string()]
    }

    fn author_args_stdin(&self) -> Option<Vec<String>> {
        // `claude -p` with no prompt argument reads the prompt from stdin.
        let mut args = self.author_args("");
        args.retain(|arg| !arg.is_empty());
        Some(args)
    }

    fn plan_args_with_session(&self, prompt: &str) -> Option<Vec<String>> {
        // The json envelope carries the answer AND the session_id, and the
        // plan extractor already descends envelopes.
        Some(vec![
            "-p".to_string(),
            prompt.to_string(),
            "--output-format".to_string(),
            "json".to_string(),
        ])
    }

    fn author_args_stdin_resuming(&self, session_id: &str) -> Option<Vec<String>> {
        let mut args = self.author_args_stdin()?;
        args.push("--resume".to_string());
        args.push(session_id.to_string());
        Some(args)
    }

    fn session_id_in_transcript(&self, transcript: &str) -> Option<String> {
        // Every stream-json event carries the run's session_id.
        last_json_string_field(transcript, "session_id")
    }

    fn author_args_resuming(&self, prompt: &str, session_id: &str) -> Option<Vec<String>> {
        let mut args = self.author_args(prompt);
        args.push("--resume".to_string());
        args.push(session_id.to_string());
        Some(args)
    }

    fn adopt_session(&self, session_id: &str, app_dir: &str) {
        // Claude keeps each session's transcript under
        // ~/.claude/projects/<munged-cwd>/<id>.jsonl, where the munge maps
        // every non-alphanumeric character of the canonical working
        // directory to '-'. `--resume` looks ONLY in the directory claude is
        // started from, so a session made anywhere else -- the plan step's
        // temp dir, a previous build's workspace -- answers "No conversation
        // found with session ID", live from the first Studio plan-then-build.
        // Copy the transcript into this workspace's project directory so the
        // resume can see it. Every step is best effort: on any miss the
        // resume fails and the caller falls back to a fresh run.
        //
        // The destination is the config directory the BUILD's claude reads:
        // CLAUDE_CONFIG_DIR when set (the Studio sets it to the agent home),
        // else ~/.claude. The plan ran without it, so its transcript sits in
        // ~/.claude; copying it within ~/.claude left every Studio build
        // saying "the earlier session could not be continued" and paying a
        // cold start (K-883). Both places are searched for the source.
        let Some(home) = crate::home_dir() else {
            return;
        };
        let config = std::env::var_os("CLAUDE_CONFIG_DIR")
            .filter(|c| !c.is_empty())
            .map(std::path::PathBuf::from)
            .unwrap_or_else(|| home.join(".claude"));
        let projects = config.join("projects");
        let file_name = format!("{session_id}.jsonl");
        let Some(source) = [projects.clone(), home.join(".claude/projects")]
            .iter()
            .filter_map(|root| std::fs::read_dir(root).ok())
            .flat_map(|entries| entries.filter_map(|e| e.ok()))
            .map(|e| e.path().join(&file_name))
            .find(|p| p.is_file())
        else {
            return;
        };
        let canonical =
            std::fs::canonicalize(app_dir).unwrap_or_else(|_| std::path::PathBuf::from(app_dir));
        let munged: String = canonical
            .to_string_lossy()
            .chars()
            .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
            .collect();
        let dest_dir = projects.join(munged);
        let dest = dest_dir.join(&file_name);
        if dest.is_file() {
            return;
        }
        let _ = std::fs::create_dir_all(&dest_dir);
        let _ = std::fs::copy(&source, &dest);
    }

    fn configure(&self, command: &mut ProcessCommand) {
        // Close stdin. `claude -p` reads stdin for piped input; inheriting the
        // parent's made it block waiting for input that never comes -- the
        // transcript literally said "no stdin data received in 3s, proceeding
        // without it", and create hung.
        command.stdin(Stdio::null());
        // Run the child `claude` as a fresh, clean session. If `krate create` is
        // itself launched from inside a Claude Code session (which a developer
        // may well do), the inherited CLAUDE_CODE_* / session environment can
        // confuse the nested agent into stalling. Strip those so the child
        // starts as if launched from a plain terminal, with its own auth.
        for (key, _) in std::env::vars() {
            if key.starts_with("CLAUDE_CODE_") || key == "CLAUDECODE" {
                command.env_remove(key);
            }
        }
    }

    fn raw_tool_call(&self, line: &str) -> Option<(String, String)> {
        // claude's stream-json: message.content[] with a tool_use part. The
        // target is the file path for a read/write, or the command for Bash --
        // enough to reconstruct the full read/explore/write sequence, including
        // the Bash `cat`/`sed` exploration progress_line never surfaces.
        let event: serde_json::Value = serde_json::from_str(line.trim()).ok()?;
        let content = event.get("message")?.get("content")?.as_array()?;
        for part in content {
            if part.get("type").and_then(|t| t.as_str()) != Some("tool_use") {
                continue;
            }
            let name = part
                .get("name")
                .and_then(|n| n.as_str())
                .unwrap_or("")
                .to_string();
            let input = part.get("input");
            let target = input
                .and_then(|i| i.get("file_path").or_else(|| i.get("path")))
                .and_then(|v| v.as_str())
                .map(|s| s.to_string())
                .or_else(|| {
                    input
                        .and_then(|i| i.get("command").or_else(|| i.get("pattern")))
                        .and_then(|v| v.as_str())
                        .map(|s| s.chars().take(200).collect())
                })
                .unwrap_or_default();
            return Some((name, target));
        }
        None
    }

    fn progress_line(&self, line: &str) -> Option<String> {
        let event: serde_json::Value = serde_json::from_str(line.trim()).ok()?;
        let content = event.get("message")?.get("content")?.as_array()?;

        for part in content {
            if part.get("type")?.as_str()? != "tool_use" {
                continue;
            }
            let name = part.get("name").and_then(|n| n.as_str()).unwrap_or("");
            let input = part.get("input");
            let arg =
                |key: &str| -> Option<String> { Some(input?.get(key)?.as_str()?.to_string()) };

            return Some(match name {
                "Write" | "Edit" => {
                    let path = arg("file_path").unwrap_or_default();
                    // Both separators: a Windows path is backslash-delimited,
                    // and '/' alone left the whole path as the file name.
                    let file = path.rsplit(['/', '\\']).next().unwrap_or(&path).to_string();
                    match file.as_str() {
                        "lib.rs" => "writing the app's code".to_string(),
                        "Cargo.toml" => "setting up the build".to_string(),
                        "manifest.toml" => "declaring what the app needs access to".to_string(),
                        "" => "writing a file".to_string(),
                        other => format!("writing {other}"),
                    }
                }
                // Name what is being read.
                //
                // These used to collapse to one fixed sentence, on the theory
                // that "it is studying the reference" is one fact rather than
                // six. But the reporter drops a step identical to the last
                // one, so twenty consecutive reads produced a single line and
                // the display sat frozen on it -- ten minutes on one machine,
                // with the person believing it had hung when it was working.
                // A changing line is the difference between waiting and
                // giving up.
                "Read" | "Glob" | "Grep" => describe_read(name, input),
                "Bash" => {
                    let cmd = arg("command").unwrap_or_default();
                    if cmd.contains("check-app") && cmd.contains("--shoot") {
                        // This is the step that opens the app for real: a
                        // window flashes and its sound plays. Unexplained
                        // that reads as the machine misbehaving, so name it
                        // before it happens (K-132).
                        "opening your app to see it -- a window may flash".to_string()
                    } else if cmd.contains("check-app") {
                        "checking it builds, runs, and only uses what it declared".to_string()
                    } else if cmd.contains("krate run") {
                        "running your app to test it -- a window may flash".to_string()
                    } else if cmd.contains("cargo build") || cmd.contains("cargo component") {
                        "building the app".to_string()
                    } else if cmd.contains("cargo") {
                        "running the Rust toolchain".to_string()
                    } else {
                        continue;
                    }
                }
                _ => continue,
            });
        }
        None
    }
}

/// What a read-shaped tool call is looking at, in plain words.
///
/// The point is that consecutive reads read *differently*. A person watching a
/// five-minute run needs to see it moving; a fixed sentence is the same as a
/// frozen one, and the reporter drops exact repeats so a fixed sentence
/// literally stops the display.
fn describe_read(tool: &str, input: Option<&serde_json::Value>) -> String {
    let field = |key: &str| -> Option<String> { Some(input?.get(key)?.as_str()?.to_string()) };

    // Reading the rendered frame is the AI looking at the picture the app
    // just drew -- the human half of "does this actually work". "reading
    // frame.png" told nobody that.
    if let Some(path) = field("file_path") {
        if path.ends_with(".png") {
            return "looking at how your app turned out".to_string();
        }
    }

    if let Some(pattern) = field("pattern") {
        let pattern = pattern.trim();
        if !pattern.is_empty() {
            let short = truncate_middle(pattern, 40);
            return if tool == "Grep" {
                format!("searching the reference for {short}")
            } else {
                format!("looking for {short}")
            };
        }
    }

    let Some(path) = field("file_path").or_else(|| field("path")) else {
        return "reading Krate's API reference".to_string();
    };
    let file = path.rsplit(['/', '\\']).next().unwrap_or(&path).to_string();
    match file.as_str() {
        "KRATE_AUTHORING.md" => "reading Krate's API reference".to_string(),
        "manifest.toml" => "reading the app's capabilities".to_string(),
        "Cargo.toml" => "reading the build setup".to_string(),
        "lib.rs" => {
            // Which app's lib.rs matters: reading an example is a different
            // activity from re-reading the app being written.
            match example_app_name(&path) {
                Some(app) => format!("reading the {app} example"),
                None => "re-reading the app's code".to_string(),
            }
        }
        "" => "reading Krate's API reference".to_string(),
        other => format!("reading {}", truncate_middle(other, 40)),
    }
}

/// The example app a path points into, e.g. `apps/krate-paint/src/lib.rs`.
fn example_app_name(path: &str) -> Option<String> {
    let normalized = path.replace('\\', "/");
    let rest = normalized.split("apps/").nth(1)?;
    let app = rest.split('/').next()?;
    if app.is_empty() {
        return None;
    }
    Some(app.trim_start_matches("krate-").to_string())
}

/// Shorten with an ellipsis in the middle, keeping both ends readable.
fn truncate_middle(text: &str, max: usize) -> String {
    let count = text.chars().count();
    if count <= max {
        return text.to_string();
    }
    let keep = max.saturating_sub(1) / 2;
    let head: String = text.chars().take(keep).collect();
    let tail: String = text.chars().skip(count - keep).collect();
    format!("{head}…{tail}")
}

/// A shared plain-English translation of a tool-use event.
///
/// Every provider streams a different envelope, but underneath they all report
/// the same handful of actions: wrote a file, read a file, ran a command. The
/// mapping from those actions to what a waiting person wants to read is the
/// same regardless of which AI did it, so it lives here once.
/// The file a read-shaped shell command is pointing at, if it is one.
///
/// Only the plainly-reading commands, and only the last path-looking word --
/// enough to say "reading lib.rs" instead of nothing, without trying to parse
/// a shell.
fn read_target(command: &str) -> Option<String> {
    let reads = [
        "cat ", "sed ", "head ", "tail ", "less ", "grep ", "rg ", "nl ",
    ];
    if !reads.iter().any(|verb| command.contains(verb)) {
        return None;
    }
    command
        .split_whitespace()
        .rfind(|word| word.contains('.') && !word.starts_with('-'))
        .map(|word| {
            let word = word.trim_matches(|c| c == '"' || c == '\'' || c == '\\');
            word.rsplit(['/', '\\']).next().unwrap_or(word).to_string()
        })
        .filter(|file| !file.is_empty())
}

fn describe_tool_use(tool: &str, path: Option<&str>, command: Option<&str>) -> Option<String> {
    let tool = tool.to_ascii_lowercase();
    if tool.contains("write") || tool.contains("edit") || tool.contains("apply") {
        let path = path.unwrap_or("");
        // Split on both separators: grok on Windows reports backslash paths
        // (C:\app\src\lib.rs), and splitting on '/' alone left the whole path
        // as the "file", so the step read "writing C:\app\src\lib.rs" instead
        // of "writing the app's code".
        let file = path.rsplit(['/', '\\']).next().unwrap_or(path);
        return Some(match file {
            "lib.rs" => "writing the app's code".to_string(),
            "Cargo.toml" => "setting up the build".to_string(),
            "manifest.toml" => "declaring what the app needs access to".to_string(),
            "" => "writing a file".to_string(),
            other => format!("writing {other}"),
        });
    }
    if tool.contains("read")
        || tool.contains("glob")
        || tool.contains("grep")
        || tool.contains("search")
        || tool.contains("list")
    {
        // Name the file for the same reason the Claude path does: identical
        // consecutive lines are dropped, so a fixed sentence freezes the
        // display for as long as the agent keeps reading.
        let Some(path) = path.filter(|path| !path.is_empty()) else {
            return Some("reading Krate's API reference".to_string());
        };
        let file = path.rsplit(['/', '\\']).next().unwrap_or(path);
        return Some(match file {
            "KRATE_AUTHORING.md" | "" => "reading Krate's API reference".to_string(),
            "manifest.toml" => "reading the app's capabilities".to_string(),
            "Cargo.toml" => "reading the build setup".to_string(),
            "lib.rs" => match example_app_name(path) {
                Some(app) => format!("reading the {app} example"),
                None => "re-reading the app's code".to_string(),
            },
            other => format!("reading {}", truncate_middle(other, 40)),
        });
    }
    if tool.contains("bash")
        || tool.contains("shell")
        || tool.contains("exec")
        || tool.contains("terminal")
    {
        let command = command.unwrap_or("");
        if command.contains("check-app") {
            return Some("checking it builds, runs, and only uses what it declared".to_string());
        }
        if command.contains("cargo build") || command.contains("cargo component") {
            return Some("building the app".to_string());
        }
        if command.contains("cargo") {
            return Some("running the Rust toolchain".to_string());
        }
        // An agent that reads through a SHELL rather than a read tool -- codex
        // does its whole pack-read with `cat` and `sed` -- was silent here,
        // and silence is what the person watches. A build spent twelve minutes
        // on "Reading Krate's API" with nothing under it because every one of
        // those commands landed on the `return None` below (K-155).
        if command.contains("KRATE_AUTHORING") {
            return Some("reading Krate's API reference".to_string());
        }
        if let Some(file) = read_target(command) {
            return Some(match file.as_str() {
                "lib.rs" => "reading the app's code".to_string(),
                "Cargo.toml" => "reading the build setup".to_string(),
                "manifest.toml" => "reading what the app declares".to_string(),
                other => format!("reading {}", truncate_middle(other, 40)),
            });
        }
        if command.starts_with("ls") || command.contains(" ls ") {
            return Some("looking at what is there".to_string());
        }
        return None;
    }
    None
}

/// OpenAI Codex CLI. Flags verified against `codex exec --help` on 2026-08-04.
struct CodexProvider;

impl AgentProvider for CodexProvider {
    fn name(&self) -> &'static str {
        "codex"
    }

    fn description(&self) -> &'static str {
        "OpenAI Codex CLI"
    }

    fn program(&self) -> &'static str {
        "codex"
    }

    fn install_hint(&self) -> &'static str {
        "npm install -g @openai/codex@latest, then run `codex` once to sign in"
    }

    fn install_package(&self) -> Option<&'static str> {
        Some("@openai/codex")
    }

    fn author_args(&self, prompt: &str) -> Vec<String> {
        [
            "exec",
            // Streamed JSON events, so progress can be reported as real steps.
            "--json",
            // Krate authors into a throwaway directory that is not a git repo.
            // Without this, codex refuses to start there.
            "--skip-git-repo-check",
            // The agent must write files and run check-app inside the app dir.
            // workspace-write is the narrowest mode that allows both; it is not
            // full access.
            "--sandbox",
            "workspace-write",
            prompt,
        ]
        .iter()
        .map(|s| s.to_string())
        .collect()
    }

    fn author_args_stdin(&self) -> Option<Vec<String>> {
        // `codex exec -` reads the prompt from stdin -- its own banner even
        // says "Reading additional input from stdin...".
        Some(self.author_args("-"))
    }

    fn configure(&self, command: &mut ProcessCommand) {
        command.stdin(Stdio::null());
    }

    /// Probe with a real `exec` that RUNS A COMMAND, not `login status` and not
    /// a text-only reply.
    ///
    /// `login status` only answers "is the sign-in valid" and returns instantly
    /// -- and on a Windows machine whose codex sandbox helper
    /// (`codex-windows-sandbox-setup.exe`) is broken it says "Logged in using
    /// ChatGPT" while every actual build fails the moment codex runs a tool. So
    /// codex passed the probe, was offered, and the user picked it and hit a
    /// confusing "that build didn't come together" -- twice, on the founder's
    /// PC.
    ///
    /// But a text-only `exec` ("reply with ok") does NOT catch it either:
    /// verified on the broken machine, codex replies "ok" cleanly because a pure
    /// text answer never touches the sandbox. The sandbox only engages when
    /// codex runs a shell command or writes a file -- which is exactly what
    /// authoring does and what fails there. So the probe asks codex to run one
    /// command. On a healthy machine it runs `echo` and exits 0; on the broken
    /// one the sandbox helper fails and the exec errors, which marks codex
    /// not-ready with the reason instead of offering it as working.
    ///
    /// `--sandbox workspace-write` matches author_args so the probe exercises
    /// the same sandbox mode the build uses.
    fn probe_args(&self) -> Vec<String> {
        self.author_args(
            "Run this shell command and nothing else: echo krate-probe-ok. \
             Do not write any files.",
        )
    }

    fn output_failure(&self, stdout: &str, stderr: &str) -> Option<(String, Option<String>)> {
        // Codex exits 0 even when its Windows sandbox helper fails to launch --
        // it logs the error and moves on -- so the sandbox break is only
        // visible in the output. This is the exact signature from the founder's
        // machine, where the helper was present but codex reported it "not
        // found". When it appears, no build can run a command or write a file.
        let blob = format!("{stdout}\n{stderr}");
        if blob.contains("orchestrator_helper_launch_failed")
            || blob.contains("codex-windows-sandbox-setup.exe")
            || (blob.contains("windows sandbox") && blob.contains("helper"))
        {
            return Some((
                "is installed but its Windows sandbox helper will not launch, so it \
                 cannot run builds"
                    .to_string(),
                Some("reinstall the Codex CLI to restore its sandbox helper".to_string()),
            ));
        }
        None
    }

    /// `codex login` (measured on 0.148) opens the browser, takes the
    /// answer back on a local port and exits.
    fn sign_in(&self) -> SignIn {
        login_or_inside(
            "codex",
            which_on_path(self.program()),
            SignInKind::Browser,
            "choose Sign in with ChatGPT",
            true,
        )
    }

    fn progress_line(&self, line: &str) -> Option<String> {
        let event: serde_json::Value = serde_json::from_str(line.trim()).ok()?;
        // Only the START of a step. Codex emits `item.started` and then
        // `item.completed` for the same work, and reporting both made every
        // line appear twice.
        if event.get("type").and_then(|v| v.as_str()) == Some("item.completed") {
            return None;
        }
        // Codex's real shape, measured against a build that printed nothing
        // for twelve minutes: the kind of work is `/item/type` and the command
        // is `/item/command`. The parser looked for `name`, `tool` and
        // `/item/name`, none of which codex sends -- so 68 command executions
        // and 6 file changes were all invisible, the stage list sat on
        // "Reading Krate's API" for the whole build, and the trace recorded
        // one unbroken 730-second silence (K-155).
        //
        // The older shapes are kept as fallbacks: they cost nothing, and a
        // codex version that goes back to them should not go silent again.
        let name = event
            .pointer("/item/type")
            .or_else(|| event.get("name"))
            .or_else(|| event.get("tool"))
            .or_else(|| event.pointer("/item/name"))
            .and_then(|v| v.as_str())?;
        let path = event
            .pointer("/item/path")
            .or_else(|| event.pointer("/arguments/path"))
            .or_else(|| event.pointer("/input/path"))
            .or_else(|| event.pointer("/arguments/file_path"))
            .and_then(|v| v.as_str());
        let command = event
            .pointer("/item/command")
            .or_else(|| event.pointer("/arguments/command"))
            .or_else(|| event.pointer("/input/command"))
            .and_then(|v| v.as_str());
        // `command_execution` and `file_change` are codex's own words for
        // "ran something" and "wrote something"; describe_tool_use matches on
        // substrings like "write" and "read", so translate first.
        let name = match name {
            "command_execution" => "bash",
            "file_change" => "write",
            other => other,
        };
        describe_tool_use(name, path, command)
    }
}

/// Google Gemini CLI. Flags from Google's published CLI reference; the binary
/// was not installed on the machine where this was written, so the event shape
/// is parsed defensively rather than assumed.
struct GeminiProvider;

impl AgentProvider for GeminiProvider {
    fn name(&self) -> &'static str {
        "gemini"
    }

    fn description(&self) -> &'static str {
        "Google Gemini CLI"
    }

    fn program(&self) -> &'static str {
        "gemini"
    }

    /// Gemini CLI signs in from its own first screen ("Login with Google"),
    /// not from a subcommand.
    fn sign_in(&self) -> SignIn {
        login_or_inside(
            "gemini",
            which_on_path(self.program()),
            SignInKind::Terminal,
            "choose Login with Google",
            false,
        )
    }

    fn install_hint(&self) -> &'static str {
        "npm install -g @google/gemini-cli@latest, then run `gemini` once to sign in"
    }

    fn install_package(&self) -> Option<&'static str> {
        Some("@google/gemini-cli")
    }

    fn author_args(&self, prompt: &str) -> Vec<String> {
        [
            "--prompt",
            prompt,
            // Headless: approve the agent's own tool calls, since there is
            // nobody at the terminal to answer a prompt.
            "--approval-mode",
            "yolo",
            "--output-format",
            "stream-json",
        ]
        .iter()
        .map(|s| s.to_string())
        .collect()
    }

    fn configure(&self, command: &mut ProcessCommand) {
        command.stdin(Stdio::null());
    }

    fn progress_line(&self, line: &str) -> Option<String> {
        let event: serde_json::Value = serde_json::from_str(line.trim()).ok()?;
        let name = event
            .pointer("/toolCall/name")
            .or_else(|| event.get("name"))
            .and_then(|v| v.as_str())?;
        let args = event
            .pointer("/toolCall/args")
            .or_else(|| event.get("args"));
        let path = args
            .and_then(|a| a.get("file_path").or_else(|| a.get("path")))
            .and_then(|v| v.as_str());
        let command = args.and_then(|a| a.get("command")).and_then(|v| v.as_str());
        describe_tool_use(name, path, command)
    }
}

/// GitHub Copilot CLI. Flags verified against `copilot --help` on 2026-08-04.
///
/// Copilot does not stream structured events in non-interactive mode, so there
/// is no progress to report beyond the heartbeat the caller prints. The app
/// still gets built and checked; only the step-by-step narration is missing.
struct CopilotProvider;

impl AgentProvider for CopilotProvider {
    fn name(&self) -> &'static str {
        "copilot"
    }

    fn description(&self) -> &'static str {
        "GitHub Copilot CLI"
    }

    fn program(&self) -> &'static str {
        "copilot"
    }

    /// Copilot CLI 0.0.357 has no `login` subcommand: its help lists only
    /// `help`, and signing in is `/login` inside the tool. A release that
    /// adds one gets it, in a terminal, since GitHub's device sign-in shows
    /// a code to type.
    fn sign_in(&self) -> SignIn {
        login_or_inside(
            "copilot",
            which_on_path(self.program()),
            SignInKind::Terminal,
            "type /login",
            false,
        )
    }

    fn install_hint(&self) -> &'static str {
        "npm install -g @github/copilot@latest, then run `copilot` once to sign in"
    }

    fn install_package(&self) -> Option<&'static str> {
        Some("@github/copilot")
    }

    fn author_args(&self, prompt: &str) -> Vec<String> {
        [
            "-p",
            prompt,
            // Headless: nobody is there to approve each tool call.
            "--allow-all-tools",
        ]
        .iter()
        .map(|s| s.to_string())
        .collect()
    }

    fn configure(&self, command: &mut ProcessCommand) {
        command.stdin(Stdio::null());
    }

    fn progress_line(&self, _line: &str) -> Option<String> {
        // Plain prose output, not structured events. Reporting a guessed step
        // from a substring match would be worse than reporting nothing.
        None
    }
}

/// xAI Grok CLI, which installs its binary as `agent`. Flags verified against
/// `agent --help` on 2026-08-04 (grok 0.2.14).
struct GrokProvider;

impl AgentProvider for GrokProvider {
    fn reports_progress(&self) -> bool {
        // Authoring streams now (see author_args): grok emits one NDJSON event
        // per line -- thought and text deltas, then tool_call events -- so a
        // progress display CAN follow along, the transcript survives a kill,
        // and the silence-based stall detector has real lines to time from. The
        // old `--output-format json` wrote a single blob at the very end, which
        // meant a live run looked identical to a hung one and a killed run left
        // an empty transcript with no way to see what happened.
        true
    }

    fn name(&self) -> &'static str {
        "grok"
    }

    fn description(&self) -> &'static str {
        "xAI Grok CLI"
    }

    fn program(&self) -> &'static str {
        // Grok ships as `agent`, not `grok`. Using the wrong name here would
        // report "not installed" on a machine that has it.
        "agent"
    }

    fn install_hint(&self) -> &'static str {
        "install the Grok CLI from xAI (docs.x.ai), then run `grok login` once to sign in"
    }

    /// The installer puts `grok` beside `agent`, and `grok login` is what
    /// Grok's own refusal tells people to run. The default would say
    /// `agent login`, which is not a command anyone has heard of. On 1.0.52
    /// it is browser OAuth with a local callback (`--device-auth` is the
    /// headless one).
    fn sign_in(&self) -> SignIn {
        let path = which_on_path("grok").or_else(|| {
            let agent = which_on_path(self.program())?;
            let beside = agent.with_file_name(if cfg!(windows) { "grok.exe" } else { "grok" });
            beside.is_file().then_some(beside)
        });
        login_or_inside("grok", path, SignInKind::Browser, "type /login", true)
    }

    fn author_args(&self, prompt: &str) -> Vec<String> {
        // --always-approve is not optional here. Writing an app means writing
        // files, and a headless run has no terminal to approve that in: Grok
        // falls back to explaining the app instead, which Krate then rejects
        // as "the agent finished without changing the app".
        //
        // It went unnoticed because a machine that had used Grok interactively
        // carries permission_mode = "always-approve" in ~/.grok/config.toml,
        // so authoring worked there and failed on every fresh install.
        [
            "--single",
            prompt,
            "--always-approve",
            // Stream the run as NDJSON (one event per line) rather than a single
            // blob at the end. This is what lets progress be reported, keeps the
            // transcript alive if the run is killed, and gives the stall
            // detector real lines to measure silence between. The final app is
            // judged by files-changed + check-app, not by parsing this stream,
            // so the format is free to be the streaming one.
            "--output-format",
            "streaming-json",
        ]
        .iter()
        .map(|s| s.to_string())
        .collect()
    }

    /// The plan and probe steps keep the single-blob `json` format.
    ///
    /// Both read grok's answer out of stdout -- the plan wants one JSON object,
    /// the probe wants the word "ok" -- so the streaming NDNJSON authoring
    /// format would only add noise to parse around. Only authoring needs the
    /// live stream.
    fn plan_args(&self, prompt: &str) -> Vec<String> {
        vec![
            "--single".to_string(),
            prompt.to_string(),
            "--always-approve".to_string(),
            "--output-format".to_string(),
            "json".to_string(),
        ]
    }

    fn session_id_in_transcript(&self, transcript: &str) -> Option<String> {
        // Grok's final stream event carries the run's sessionId.
        last_json_string_field(transcript, "sessionId")
    }

    fn author_args_resuming(&self, prompt: &str, session_id: &str) -> Option<Vec<String>> {
        let mut args = self.author_args(prompt);
        args.push("--resume".to_string());
        args.push(session_id.to_string());
        Some(args)
    }

    fn probe_args(&self) -> Vec<String> {
        self.plan_args("Reply with the single word: ok")
    }

    fn configure(&self, command: &mut ProcessCommand) {
        command.stdin(Stdio::null());
    }

    fn progress_line(&self, line: &str) -> Option<String> {
        // The streaming-json events, verified live against grok 0.2.14:
        //   {"type":"tool_call","toolName":"write",
        //    "rawInput":{"file_path":"...","content":"..."}}
        //   {"type":"tool_call","toolName":"run_terminal_command",
        //    "rawInput":{"command":"krate check-app ."}}
        // Only a tool_call is a step worth showing; thought/text deltas and
        // tool_call_update are proof-of-life for the heartbeat but not a line.
        let event: serde_json::Value = serde_json::from_str(line.trim()).ok()?;
        if event.get("type").and_then(|t| t.as_str()) != Some("tool_call") {
            return None;
        }
        let name = event
            .get("toolName")
            .or_else(|| event.get("kind"))
            .and_then(|v| v.as_str())?;
        let path = event
            .pointer("/rawInput/file_path")
            .or_else(|| event.pointer("/rawInput/path"))
            .and_then(|v| v.as_str());
        let command = event.pointer("/rawInput/command").and_then(|v| v.as_str());
        describe_tool_use(name, path, command)
    }
}

#[cfg(test)]
mod sign_in_tests {
    use super::*;

    /// `claude auth --help`, Claude Code 2.1.353, verbatim.
    const CLAUDE_AUTH_HELP: &str = "Usage: claude auth [options] [command]

Manage authentication

Options:
  -h, --help        Display help for command

Commands:
  help [command]    display help for command
  login [options]   Sign in to your Anthropic account
  logout [options]  Log out from your Anthropic account
  status [options]  Show authentication status
";

    /// What a Claude Code without `auth` prints for `claude auth --help`:
    /// its main help, whose commands have no `login`.
    const CLAUDE_OLD_MAIN_HELP: &str = "Usage: claude [options] [command] [prompt]

Options:
  -p, --print                     Print response and exit (useful for pipes)

Commands:
  config                          Manage configuration
  mcp                             Configure and manage MCP servers
  setup-token                     Set up a long-lived authentication token
  doctor                          Check the health of your Claude Code auto-updater
";

    /// `copilot --help`, Copilot CLI 0.0.357: `help` is its only command.
    const COPILOT_HELP: &str = "Usage: copilot [options] [command]

Options:
  --banner                            Show the startup banner

Commands:
  help [topic]                        Display help information

Help Topics:
  config       Configuration Settings
  commands     Interactive Mode Commands
";

    /// `codex --help`, 0.148, with a description wrapped onto a deeper line.
    const CODEX_HELP: &str = "Usage: codex [OPTIONS] [PROMPT]

Commands:
  exec              Run Codex non-interactively [aliases: e]
  login             Manage login
  apply             Apply the latest diff produced by Codex agent as a `git apply` to your local
                    working tree [aliases: a]
  help              Print this message or the help of the given subcommand(s)

Arguments:
  [PROMPT]
          Optional user prompt to start the session
";

    #[test]
    fn the_commands_are_read_from_commander_and_clap_help() {
        assert_eq!(
            commands_listed(CLAUDE_AUTH_HELP),
            vec!["help", "login", "logout", "status"]
        );
        assert!(!commands_listed(CLAUDE_OLD_MAIN_HELP).contains(&"login".to_string()));
        // "Help Topics" is not "Commands": `config` and `commands` there are
        // topics, not things to run.
        assert_eq!(commands_listed(COPILOT_HELP), vec!["help"]);
        // The wrapped "working tree" line is a description, not a command.
        assert_eq!(
            commands_listed(CODEX_HELP),
            vec!["exec", "login", "apply", "help"]
        );
        assert!(commands_listed("").is_empty());
    }

    #[test]
    fn the_printed_fix_and_the_button_are_one_command() {
        let modern = SignIn::new(
            &["claude", "auth", "login"],
            None,
            SignInKind::Browser,
            None,
        );
        assert_eq!(modern.command_line(), "claude auth login");
        assert_eq!(modern.launch_argv(), vec!["claude", "auth", "login"]);
        let inside = SignIn::new(
            &["copilot"],
            Some(std::path::PathBuf::from("/opt/tools/copilot")),
            SignInKind::Terminal,
            Some("type /login"),
        );
        assert_eq!(inside.command_line(), "copilot, then type /login");
        // The launcher runs the full path, because a Finder-launched app's
        // PATH has none of these tools on it.
        assert_eq!(inside.launch_argv(), vec!["/opt/tools/copilot"]);
        assert_eq!(SignInKind::Browser.as_str(), "browser");
        assert_eq!(SignInKind::Terminal.as_str(), "terminal");
    }

    #[test]
    fn a_signed_out_tool_is_told_the_command_its_own_sign_in_says() {
        struct Fake;
        impl AgentProvider for Fake {
            fn name(&self) -> &'static str {
                "fake-sign-in"
            }
            fn description(&self) -> &'static str {
                "not real"
            }
            fn program(&self) -> &'static str {
                "fake"
            }
            fn install_hint(&self) -> &'static str {
                "nothing to install"
            }
            fn author_args(&self, _prompt: &str) -> Vec<String> {
                Vec::new()
            }
            fn progress_line(&self, _line: &str) -> Option<String> {
                None
            }
            fn sign_in(&self) -> SignIn {
                SignIn::new(&["fake", "auth", "login"], None, SignInKind::Browser, None)
            }
        }
        match diagnose(&Fake, "", "Not logged in · Please run /login") {
            Readiness::NotReady {
                summary, remedy, ..
            } => {
                assert_eq!(summary, "is installed but not signed in");
                assert_eq!(remedy.as_deref(), Some("fake auth login"));
            }
            other => panic!("expected not-ready, got {other:?}"),
        }
    }

    /// A fake tool on disk that prints `help` for any `--help`.
    #[cfg(unix)]
    fn fake_tool(dir: &std::path::Path, name: &str, body: &str) -> std::path::PathBuf {
        use std::os::unix::fs::PermissionsExt;
        let path = dir.join(name);
        std::fs::write(&path, format!("#!/bin/sh\n{body}\n")).unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
        path
    }

    #[cfg(unix)]
    #[test]
    fn claude_signs_in_with_auth_login_when_its_help_lists_it() {
        let dir = tempfile::tempdir().unwrap();
        let help = dir.path().join("auth-help.txt");
        std::fs::write(&help, CLAUDE_AUTH_HELP).unwrap();
        let claude = fake_tool(
            dir.path(),
            "claude",
            &format!(
                "[ \"$1 $2\" = \"auth --help\" ] && cat '{}' && exit 0\necho unexpected \"$@\"; exit 3",
                help.display()
            ),
        );
        let found = claude_sign_in(Some(claude.clone()));
        assert_eq!(found.argv, vec!["claude", "auth", "login"]);
        assert_eq!(found.kind, SignInKind::Browser);
        assert_eq!(found.then, None);
        assert_eq!(found.launch_argv()[0], claude.display().to_string());
    }

    #[cfg(unix)]
    #[test]
    fn an_older_claude_without_auth_signs_in_inside_itself() {
        let dir = tempfile::tempdir().unwrap();
        let help = dir.path().join("main-help.txt");
        std::fs::write(&help, CLAUDE_OLD_MAIN_HELP).unwrap();
        let claude = fake_tool(dir.path(), "claude", &format!("cat '{}'", help.display()));
        let found = claude_sign_in(Some(claude));
        assert_eq!(found.argv, vec!["claude"]);
        assert_eq!(found.kind, SignInKind::Terminal);
        assert_eq!(found.command_line(), "claude, then type /login");
    }

    #[cfg(unix)]
    #[test]
    fn copilot_without_a_login_command_signs_in_inside_itself() {
        let dir = tempfile::tempdir().unwrap();
        let help = dir.path().join("help.txt");
        std::fs::write(&help, COPILOT_HELP).unwrap();
        let copilot = fake_tool(dir.path(), "copilot", &format!("cat '{}'", help.display()));
        let found = login_or_inside(
            "copilot",
            Some(copilot),
            SignInKind::Terminal,
            "type /login",
            false,
        );
        assert_eq!(found.command_line(), "copilot, then type /login");
        assert_eq!(found.kind, SignInKind::Terminal);

        // And one whose help does list `login` gets it.
        let codex_help = dir.path().join("codex.txt");
        std::fs::write(&codex_help, CODEX_HELP).unwrap();
        let codex = fake_tool(
            dir.path(),
            "codex",
            &format!("cat '{}'", codex_help.display()),
        );
        let found = login_or_inside("codex", Some(codex), SignInKind::Browser, "x", true);
        assert_eq!(found.argv, vec!["codex", "login"]);
        assert_eq!(found.kind, SignInKind::Browser);
    }

    #[cfg(unix)]
    #[test]
    fn a_help_that_hangs_is_cut_off_and_reads_as_unread() {
        let dir = tempfile::tempdir().unwrap();
        let stuck = fake_tool(dir.path(), "stuck", "sleep 30");
        let started = Instant::now();
        let listed = help_commands_within(&stuck, &[], Duration::from_millis(300));
        assert!(listed.is_empty());
        assert!(started.elapsed() < Duration::from_secs(5), "bounded");
    }
}

#[cfg(test)]
mod usage_limit_tests {
    use super::*;

    #[test]
    fn a_spent_plan_is_a_usage_limit_not_a_sign_in() {
        // Codex 0.148's real reply to the probe on 2026-09-29, signed in
        // with ChatGPT, plan used up.
        let stdout = r#"{"type":"item.completed","item":{"id":"item_0","type":"error","message":"skipping MCP tool hook in /Users/someone/.codex"}}
{"type":"error","message":"You've hit your usage limit. Upgrade to Pro (https://chatgpt.com/explore/pro), visit https://chatgpt.com/codex/settings/usage to purchase more credits or try again at 3:47 PM."}"#;
        let blob = stdout.to_lowercase();
        let summary = usage_limit_summary(&blob, stdout, "").expect("a usage limit");
        assert_eq!(
            summary,
            "is signed in, but has hit its usage limit -- it resets at 3:47 PM"
        );
        assert!(!summary.contains("not signed in"));
    }

    #[test]
    fn a_limit_with_login_words_around_it_is_still_a_limit() {
        let stderr = "Rate limit reached. Log in to your account to buy more.";
        let summary = usage_limit_summary(&stderr.to_lowercase(), "", stderr).expect("a limit");
        assert_eq!(summary, "is signed in, but has hit its usage limit");
    }

    #[test]
    fn a_real_sign_out_is_not_a_limit() {
        let stderr = "Error: Not logged in. Please run claude login.";
        assert!(usage_limit_summary(&stderr.to_lowercase(), "", stderr).is_none());
    }
}

#[cfg(test)]
mod tests {
    /// K-882: the agent gets the access token and nothing that refreshes.
    #[test]
    fn claude_sign_in_is_the_access_token_and_its_expiry_only() {
        use super::*;
        let credential = r#"{"claudeAiOauth":{"accessToken":"at-1","refreshToken":"rt-1","expiresAt":1790000000000,"scopes":["user:inference"]}}"#;
        assert_eq!(
            parse_claude_credential(credential),
            Some(("at-1".to_string(), 1_790_000_000_000))
        );
        assert_eq!(parse_claude_credential("{}"), None);
        assert_eq!(parse_claude_credential("not json"), None);
        assert_eq!(
            parse_claude_credential(r#"{"claudeAiOauth":{"accessToken":""}}"#),
            None,
            "an empty token is no sign-in"
        );
        // Long past: expired whatever the margin; far future: not.
        assert!(expires_within(1_000, Duration::ZERO));
        assert!(!expires_within(u64::MAX / 2, CLAUDE_REFRESH_MARGIN));
    }

    #[test]
    fn the_real_home_is_found_from_inside_the_confined_one() {
        use super::*;
        let real = std::path::PathBuf::from("/Users/someone");
        assert_eq!(real_home_from(real.clone()), Some(real.clone()));
        assert_eq!(
            real_home_from(real.join(".krate").join("agent-home")),
            Some(real),
            "the Studio runs the engine with HOME set to the agent home on Linux and Windows"
        );
    }

    /// The bug that made a working eleven-minute run look hung.
    ///
    /// Every Read/Glob/Grep used to collapse to the one sentence "reading
    /// Krate's API reference". The reporter drops a step identical to the
    /// previous one, so a run that read twenty files reported one line and the
    /// display froze on it. Three people on three operating systems concluded
    /// the tool had hung while it was working normally; one waited eleven
    /// minutes and saw the screen go straight from that line to "done".
    #[test]
    fn consecutive_reads_do_not_all_say_the_same_thing() {
        let paths = [
            "/tmp/app/KRATE_AUTHORING.md",
            "/tmp/app/manifest.toml",
            "/tmp/app/Cargo.toml",
            "/repo/apps/krate-paint/src/lib.rs",
            "/repo/apps/krate-checklist/src/lib.rs",
        ];
        let lines: Vec<String> = paths
            .iter()
            .map(|path| {
                let input = serde_json::json!({ "file_path": path });
                describe_read("Read", Some(&input))
            })
            .collect();

        // Adjacent duplicates are exactly what the reporter discards.
        for pair in lines.windows(2) {
            assert_ne!(
                pair[0], pair[1],
                "consecutive reads must differ or the display freezes: {lines:?}"
            );
        }
        assert!(
            lines[3].contains("paint"),
            "names the example: {:?}",
            lines[3]
        );
        assert!(
            lines[4].contains("checklist"),
            "names the example: {:?}",
            lines[4]
        );
    }

    #[test]
    fn a_search_says_what_it_is_searching_for() {
        let input = serde_json::json!({ "pattern": "Event::Pointer" });
        let line = describe_read("Grep", Some(&input));
        assert!(line.contains("Event::Pointer"), "got {line:?}");
    }

    /// The twelve minutes of silence (K-155).
    ///
    /// These are real events from a build that showed nothing under "Reading
    /// Krate's API" for its whole 730 seconds. Codex puts the kind of work in
    /// `/item/type` and the command in `/item/command`; the parser looked for
    /// `name`, `tool` and `/item/name`, so every one of them fell through.
    #[test]
    fn codex_command_events_become_progress_lines() {
        let codex = super::CodexProvider;
        let read = r#"{"type":"item.started","item":{"id":"item_1","type":"command_execution","command":"/bin/zsh -lc 'cat KRATE_AUTHORING.md'"}}"#;
        assert_eq!(
            codex.progress_line(read).as_deref(),
            Some("reading Krate's API reference"),
            "the pack read is the longest phase of a build and must not be silent"
        );

        let check = r#"{"type":"item.started","item":{"id":"item_9","type":"command_execution","command":"/bin/zsh -lc 'krate check-app .'"}}"#;
        assert_eq!(
            codex.progress_line(check).as_deref(),
            Some("checking it builds, runs, and only uses what it declared")
        );

        let write = r#"{"type":"item.started","item":{"id":"item_4","type":"file_change","path":"/tmp/app/src/lib.rs"}}"#;
        assert_eq!(
            codex.progress_line(write).as_deref(),
            Some("writing the app's code")
        );

        // Only the start of a step. Codex emits started AND completed for the
        // same work, and reporting both printed every line twice.
        let done = r#"{"type":"item.completed","item":{"id":"item_1","type":"command_execution","command":"/bin/zsh -lc 'cat KRATE_AUTHORING.md'"}}"#;
        assert_eq!(codex.progress_line(done), None);
    }

    /// An agent that reads through a shell rather than a read tool still has
    /// to show progress -- that is exactly what codex does.
    #[test]
    fn a_shell_read_names_the_file_it_is_reading() {
        assert_eq!(
            super::read_target("/bin/zsh -lc \"sed -n '1,400p' src/lib.rs\"").as_deref(),
            Some("lib.rs")
        );
        assert_eq!(
            super::read_target("/bin/zsh -lc 'cat manifest.toml'").as_deref(),
            Some("manifest.toml")
        );
        // Not a read: nothing to say, rather than a wrong guess.
        assert_eq!(super::read_target("cargo build --release"), None);
    }

    #[test]
    fn codex_sandbox_break_is_caught_from_output() {
        let codex = super::CodexProvider;
        // The exact stderr line from the founder's Windows PC. codex exits 0
        // and logs this; the probe must still mark it not-ready.
        let broken = "2026-08-19T08:51:39Z ERROR codex_core::exec: exec error: windows sandbox: \
             orchestrator_helper_launch_failed: setup refresh failed to launch helper: \
             helper=codex-windows-sandbox-setup.exe, error=program not found";
        let found = codex.output_failure("", broken);
        assert!(found.is_some(), "sandbox break must be detected");
        let (reason, remedy) = found.unwrap();
        assert!(reason.contains("sandbox helper"), "reason: {reason}");
        assert!(remedy.is_some(), "a remedy should be offered");

        // A clean codex run (the healthy machine) is not flagged.
        let ok = "{\"type\":\"item.completed\",\"item\":{\"text\":\"krate-probe-ok\"}}\n\
                  {\"type\":\"turn.completed\"}";
        assert_eq!(codex.output_failure(ok, ""), None);
    }

    #[test]
    fn grok_streaming_events_become_progress_lines() {
        // The real streaming-json events captured live from grok 0.2.14. A
        // tool_call turns into a step; a thought/text delta and a
        // tool_call_update do not (they are heartbeat, not a line).
        let grok = super::GrokProvider;
        let write = r#"{"type":"tool_call","toolName":"write","rawInput":{"file_path":"C:\\app\\src\\lib.rs","content":"..."}}"#;
        assert_eq!(
            grok.progress_line(write).as_deref(),
            Some("writing the app's code")
        );

        let check = r#"{"type":"tool_call","toolName":"run_terminal_command","rawInput":{"command":"krate check-app ."}}"#;
        assert_eq!(
            grok.progress_line(check).as_deref(),
            Some("checking it builds, runs, and only uses what it declared")
        );

        // Deltas and updates are not steps.
        assert_eq!(
            grok.progress_line(r#"{"type":"thought","data":"The"}"#),
            None
        );
        assert_eq!(grok.progress_line(r#"{"type":"text","data":"I'll"}"#), None);
        assert_eq!(
            grok.progress_line(r#"{"type":"tool_call_update","toolCallId":"x","status":null}"#),
            None
        );
        // And a non-JSON line never panics.
        assert_eq!(grok.progress_line("not json"), None);
    }

    #[test]
    fn a_read_with_nothing_to_name_still_says_something() {
        assert_eq!(describe_read("Read", None), "reading Krate's API reference");
    }

    #[test]
    fn the_app_being_written_is_not_confused_with_an_example() {
        let mine = serde_json::json!({ "file_path": "/tmp/work/tip-calc/src/lib.rs" });
        assert_eq!(
            describe_read("Read", Some(&mine)),
            "re-reading the app's code"
        );
    }

    use super::*;

    /// Resolve a name that must succeed, without requiring `Debug` on the
    /// trait object that `expect` would need.
    fn resolved(name: &str) -> &'static dyn AgentProvider {
        match resolve(name) {
            Ok(provider) => provider,
            Err(error) => panic!("{name} should resolve: {error}"),
        }
    }

    #[test]
    fn a_known_provider_name_resolves() {
        let provider = resolved("claude");
        assert_eq!(provider.name(), "claude");
        assert_eq!(provider.program(), "claude");
    }

    #[test]
    fn provider_names_are_matched_case_insensitively() {
        assert_eq!(resolved("Claude").name(), "claude");
        assert_eq!(resolved(" claude ").name(), "claude");
    }

    /// An unknown provider must list the ones that exist. A bare "invalid
    /// value" tells someone they were wrong without telling them what is right.
    #[test]
    fn an_unknown_provider_lists_the_available_ones() {
        let Err(error) = resolve("gpt-9") else {
            panic!("gpt-9 is not a provider and must not resolve");
        };
        assert!(
            error.contains("unknown AI provider \"gpt-9\""),
            "it must quote the name that was given: {error}"
        );
        assert!(
            error.contains("Available providers:"),
            "it must offer a listing: {error}"
        );
        for provider in PROVIDERS {
            assert!(
                error.contains(provider.name()),
                "the listing must name {}: {error}",
                provider.name()
            );
        }
        assert!(
            error.contains("--author-cmd"),
            "it must mention the escape hatch for unsupported tools: {error}"
        );
    }

    /// The missing-CLI message has to be actionable: what is missing, and the
    /// step that fixes it. This is the difference between a person installing
    /// Claude Code and a person filing a bug about a spawn failure.
    #[test]
    fn a_missing_cli_explains_how_to_install_it() {
        let message = missing_cli_error(&ClaudeProvider);
        assert!(
            message.contains("`claude` command is not installed"),
            "it must name the missing program: {message}"
        );
        assert!(
            message.contains("claude.com/claude-code"),
            "it must say where to get it: {message}"
        );
        assert!(
            !message.contains("No such file or directory"),
            "it must not read like a raw spawn error: {message}"
        );
    }

    #[test]
    fn installed_detection_finds_a_real_program_and_misses_a_fake_one() {
        struct Fake(&'static str);
        impl AgentProvider for Fake {
            fn name(&self) -> &'static str {
                "fake"
            }
            fn description(&self) -> &'static str {
                "not real"
            }
            fn program(&self) -> &'static str {
                self.0
            }
            fn install_hint(&self) -> &'static str {
                "there is nothing to install"
            }
            fn author_args(&self, _prompt: &str) -> Vec<String> {
                Vec::new()
            }
            fn progress_line(&self, _line: &str) -> Option<String> {
                None
            }
        }

        // A program every supported platform has, versus one nobody has.
        let real = if cfg!(windows) { "cmd" } else { "sh" };
        assert!(is_installed(&Fake(real)), "{real} must be found on PATH");
        assert!(!is_installed(&Fake("krate-no-such-agent-cli-xyz")));
    }

    /// The Claude flags are load-bearing and were each fixed in response to a
    /// real hang or a real silent failure. This pins them so a refactor cannot
    /// quietly drop one.
    #[test]
    fn claude_is_invoked_headlessly_with_the_flags_that_keep_it_unblocked() {
        let args = ClaudeProvider.author_args("build me an app");
        assert_eq!(args[0], "-p");
        assert_eq!(args[1], "build me an app");
        let joined = args.join(" ");
        assert!(joined.contains("--allowed-tools Read,Edit,Write,Bash"));
        assert!(joined.contains("--output-format stream-json"));
        assert!(joined.contains("--permission-mode bypassPermissions"));
    }

    #[test]
    fn claude_progress_lines_are_plain_english() {
        let write = r#"{"message":{"content":[{"type":"tool_use","name":"Write",
            "input":{"file_path":"/tmp/app/src/lib.rs"}}]}}"#;
        assert_eq!(
            ClaudeProvider.progress_line(write).as_deref(),
            Some("writing the app's code")
        );

        let check = r#"{"message":{"content":[{"type":"tool_use","name":"Bash",
            "input":{"command":"/usr/bin/krate check-app ."}}]}}"#;
        assert_eq!(
            ClaudeProvider.progress_line(check).as_deref(),
            Some("checking it builds, runs, and only uses what it declared")
        );

        // Anything we do not recognize prints nothing rather than guessing.
        assert_eq!(ClaudeProvider.progress_line("not json"), None);
        assert_eq!(ClaudeProvider.progress_line(r#"{"type":"other"}"#), None);
    }

    /// A verdict about someone's machine has to carry its evidence.
    ///
    /// Claude Code was signed in and answering in one terminal while Krate said
    /// "is installed but not signed in". Both statements were true -- the probe
    /// runs the tool for real, and for a reason local to that machine the tool
    /// printed "Not logged in" to it -- but the screen showed only our reading,
    /// so the only available conclusion was that Krate was wrong about a tool
    /// the person could watch working. A second user hit the same screen.
    ///
    /// The fix is not a better summary. It is that the tool's own words travel
    /// with the summary, so the two can be compared (K-754).
    #[test]
    fn a_refusal_carries_what_the_tool_actually_said() {
        // The exact shape measured on the affected machine: the verdict on
        // stdout, and a stderr full of this repository's permission-rule
        // warnings, which every run prints and which say nothing about health.
        let stdout = "Not logged in · Please run /login";
        let stderr = "Permission allow rule (.claude/settings.local.json): Bash(grep -vE x) has a \
wildcard before the rest of the command.\n\
Permission allow rule (.claude/settings.local.json): Bash(cp docs/landing/*.png /tmp/) has a \
wildcard before the rest of the command.";

        let Readiness::NotReady { summary, said, .. } = diagnose(&ClaudeProvider, stdout, stderr)
        else {
            panic!("a tool printing 'Not logged in' must not read as ready");
        };

        // The reading is still made -- this does not replace the summary.
        assert!(
            summary.contains("not signed in"),
            "the summary should still name the cause: {summary:?}"
        );

        // And the evidence for it is present, verbatim.
        let said = said.expect("a refusal with output must carry that output");
        assert!(
            said.contains("Not logged in"),
            "the tool's own verdict must survive to the screen: {said:?}"
        );

        // The per-run noise must NOT, or the one line that matters is the 40th
        // line of the fold and nobody reads it. This is what made the evidence
        // useless before it was filtered, not a cosmetic preference.
        assert!(
            !said.contains("Permission allow rule"),
            "per-run chatter must be filtered out or it buries the reason: {said:?}"
        );

        // Bounded, because this text renders on a chip in the AI picker. A
        // field that can be a thousand lines is a field the UI must hide,
        // which is the bug being fixed.
        assert!(
            said.lines().count() <= 6 && said.chars().count() <= 601,
            "the output must stay small enough to show without a fold: \
{} lines, {} chars",
            said.lines().count(),
            said.chars().count()
        );
    }

    /// A tool that prints nothing must say `said: None`, not `Some("")`.
    ///
    /// An empty string is truthy in the UI's check, so it would render an
    /// "What Claude said" fold containing nothing -- which reads as the tool
    /// having answered and the answer being lost.
    #[test]
    fn silence_is_reported_as_silence() {
        assert_eq!(what_it_said("", ""), None);
        assert_eq!(what_it_said("   \n\n  ", "\t"), None);
        // Chatter alone is silence too: none of it is about the tool's health.
        assert_eq!(
            what_it_said("", "Reading additional input from stdin..."),
            None
        );
    }

    /// Showing the raw output is not the same as showing the reason.
    ///
    /// Claude's probe runs with streaming JSON, so `krate ai` printed a
    /// 2,000-character `{"type":"system","subtype":"init",...}` listing every
    /// tool it had loaded -- under a heading promising to say what the tool
    /// said. That trades a misleading screen for an unreadable one and the
    /// person still cannot see what went wrong, so the machine envelope is
    /// unwrapped to the sentence inside it, or dropped when it holds none.
    #[test]
    fn machine_envelopes_are_unwrapped_not_dumped() {
        // The real event, shortened only in the tool list. ONE line, because
        // that is how a streaming tool emits it -- wrapping it here would test
        // a shape the tool never produces.
        let init = r#"{"type":"system","subtype":"init","cwd":"/repo","session_id":"8de9feae","tools":["Task","Bash","Edit","Read"]}"#;
        // An init event says nothing about health, so it must not appear.
        assert_eq!(what_it_said(init, ""), None);

        // Nor may a FRAGMENT of one. A pretty-printed or clipped envelope
        // does not start with a brace, and routing it to the prose branch put
        // `"session_id":"8de9feae","tools":[...]` on screen under a heading
        // promising what the tool said. Caught while reading real output.
        assert_eq!(
            what_it_said(r#""session_id":"8de9feae","tools":["Task","Bash"]}"#, ""),
            None
        );

        // An envelope that DOES carry a sentence gives up the sentence, and
        // nothing else -- no braces, no keys, no session id.
        let err = r#"{"type":"result","error":{"message":"Credit balance is too low"}}"#;
        let said = what_it_said(err, "").expect("an error envelope must yield its message");
        assert_eq!(said, "Credit balance is too low");

        // The event that actually carries Claude's refusal. Its answer is
        // under `result`, and the same event's `message` holds token counts --
        // so reading `message` first finds nothing usable and the one sentence
        // that explains the screen is lost. Captured from a real probe run.
        let result_event = r#"{"type":"result","subtype":"success","is_error":true,"session_id":"6d6279c0","message":{"usage":{"input_tokens":3}},"result":"Not logged in · Please run /login"}"#;
        let said = what_it_said(result_event, "").expect("the result event carries the refusal");
        assert_eq!(said, "Not logged in · Please run /login");

        // And plain prose is still passed through untouched: copilot prints
        // four usable lines of authentication advice, which is the best
        // evidence any tool gives us and must not be mangled.
        let prose = "Error: No authentication information found.\n\
                     To authenticate, run 'gh auth login'.";
        let said = what_it_said(prose, "").expect("prose must survive");
        assert!(
            said.contains("No authentication information found") && said.contains("gh auth login"),
            "plain output must pass through whole: {said:?}"
        );
    }
}
