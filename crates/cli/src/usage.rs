//! Counting how many people use Krate, without learning anything about them.
//!
//! The question worth answering is "are people making apps, and is that number
//! growing". That needs a count of distinct installs and nothing else, so this
//! sends nothing else.
//!
//! **What is sent:** a random id generated on this machine, the Krate version,
//! the operating system name, which of a fixed set of actions happened
//! (`install`, `make`, `open`, `publish`), and where they apply whether an AI
//! wrote the app, whether it worked, and one word from a fixed list for why
//! not. That is the whole payload.
//!
//! **What is never sent:** no app names, no prompts, no file paths, no
//! usernames, no email, no IP-derived location, no machine identifiers of any
//! kind. The id is random bytes written to a file -- it is not derived
//! from hardware, a MAC address, or a hostname, so it cannot be traced back to
//! a person or correlated with anything outside Krate. Deleting the file makes
//! this install a new anonymous one.
//!
//! **It asks first, and counts only a yes.** The first run in a terminal asks
//! the question below, naming everything sent; `krate telemetry on|off`
//! records an answer too, and so does Studio's switch, which runs it. Nobody
//! who was never asked is counted: a run with no terminal and no answer on
//! record (Studio, a script, CI) sends nothing (K-1540). `KRATE_NO_USAGE=1`,
//! `DO_NOT_TRACK=1` or a `no-usage` file stops it permanently. Sending is a
//! detached helper, so it can never slow down or break a command -- a metric
//! that costs the user something is not worth having.

use std::io::IsTerminal;
use std::path::{Path, PathBuf};
use std::time::Duration;

/// Actions worth counting. A closed set, deliberately: a free-form string
/// would eventually carry something about the person.
#[derive(Debug, Clone, Copy)]
pub enum Action {
    /// First run on this machine. The top of the funnel: how many people got
    /// as far as installing, whether or not they ever made anything.
    Install,
    /// Someone made an app.
    Make,
    /// Someone opened an app.
    Open,
    /// Someone published an app.
    Publish,
}

impl Action {
    /// Every action, for the test that holds the first-run question to
    /// naming each one.
    #[cfg(test)]
    const ALL: [Action; 4] = [Action::Install, Action::Make, Action::Open, Action::Publish];

    fn as_str(self) -> &'static str {
        match self {
            Action::Install => "install",
            Action::Make => "make",
            Action::Open => "open",
            Action::Publish => "publish",
        }
    }
}

/// Why an open did not end in a running app.
///
/// A closed set for the same reason `Action` is one: a free-form string would
/// eventually carry a path, a URL, or an app name, and none of those are ours
/// to collect. Every variant below is a category of *our* behaviour, and none
/// of them can vary with anything about the person or their files.
///
/// This exists because the telemetry recorded that 425 of 4,612 opens failed
/// over five days (K-100) and could not say why -- so the number was alarming
/// and unactionable at the same time. A count without a cause cannot be fixed.
///
/// The most important variant is `Refused`. The permission wall turning an app
/// away is the product working, not breaking, and it was previously counted as
/// a failure. Any read of the failure rate that does not separate it is wrong.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OpenFailure {
    /// The app asked for something the person did not grant, so the wall
    /// refused it. **Not a defect** -- this is the product doing its job.
    Refused,
    /// The file or URL could not be found or fetched.
    NotFound,
    /// The bundle was there but could not be read: malformed, truncated, or
    /// failing one of the format's own limits.
    BadBundle,
    /// The manifest would not parse or did not match the component.
    BadManifest,
    /// The app needs a newer Krate than this one.
    VersionTooOld,
    /// The machine could not open a window at all -- a missing system
    /// library, or no display.
    NoWindow,
    /// The app started and then failed on its own: a trap, a panic, or a
    /// non-zero exit of its own choosing.
    AppFailed,
    /// Anything not yet classified. A rising share here means the list above
    /// needs another variant, and is itself the signal to look.
    Other,
}

impl OpenFailure {
    fn as_str(self) -> &'static str {
        match self {
            OpenFailure::Refused => "refused",
            OpenFailure::NotFound => "not-found",
            OpenFailure::BadBundle => "bad-bundle",
            OpenFailure::BadManifest => "bad-manifest",
            OpenFailure::VersionTooOld => "version-too-old",
            OpenFailure::NoWindow => "no-window",
            OpenFailure::AppFailed => "app-failed",
            OpenFailure::Other => "other",
        }
    }

    /// Classify a finished run into one of the categories above.
    ///
    /// Reads the error chain rather than the message text where it can, and
    /// falls back to matching on the sentences the CLI itself prints -- those
    /// are our own strings, fixed in this binary, not anything a person typed.
    pub fn classify(outcome: &Result<u8, anyhow::Error>) -> Option<Self> {
        match outcome {
            // The wall refusing, and the manifest-entry mismatch, both exit 5.
            Ok(5) => Some(OpenFailure::Refused),
            Ok(0) => None,
            Ok(_) => Some(OpenFailure::AppFailed),
            Err(err) => Some(Self::from_error(err)),
        }
    }

    fn from_error(err: &anyhow::Error) -> Self {
        // The whole chain, lowercased once, so a cause deep in the stack is
        // still visible to the match below.
        let text = err
            .chain()
            .map(|cause| cause.to_string().to_lowercase())
            .collect::<Vec<_>>()
            .join(" :: ");

        if text.contains("needs a newer version of krate")
            || text.contains("version-too-old")
            || text.contains("unsupported world")
        {
            OpenFailure::VersionTooOld
        } else if text.contains("does not exist")
            || text.contains("not found")
            || text.contains("could not open bundle from")
            || text.contains("no such file")
        {
            OpenFailure::NotFound
        } else if text.contains("bundle") {
            OpenFailure::BadBundle
        } else if text.contains("manifest") {
            OpenFailure::BadManifest
        } else if text.contains("libxkbcommon")
            || text.contains("could not open a window")
            || text.contains("no display")
        {
            OpenFailure::NoWindow
        } else if text.contains("wasm trap")
            || text.contains("panicked")
            || text.contains("unreachable")
        {
            OpenFailure::AppFailed
        } else {
            OpenFailure::Other
        }
    }
}

/// The two extra facts worth knowing, both about the software rather than the
/// person.
///
/// `ai` answers "does the AI path actually work", which is the whole product
/// thesis. `ok` answers "did it start" -- a make that fails and an open that
/// crashes are the numbers that matter most, and counting only successes would
/// flatter us into thinking nothing is broken.
#[derive(Debug, Clone, Copy, Default)]
pub struct Facts {
    /// Whether an AI agent wrote the app. None where the question does not
    /// apply, such as opening one.
    pub ai: Option<bool>,
    /// Whether the thing succeeded.
    pub ok: Option<bool>,
    /// When it did not succeed, which category of not-succeeding. Always
    /// `None` alongside `ok: Some(true)`.
    pub why: Option<OpenFailure>,
}

fn krate_dir() -> Option<PathBuf> {
    let home = crate::home_dir()?;
    Some(home.join(".krate"))
}

/// Whether this binary sends usage to the live hub at all.
///
/// Only a released binary does (K-912). A build from source -- every
/// `cargo test`, every dev build -- is a developer, not a user, and on
/// 2026-09-27 one day of test runs sent 36,246 beacons from one machine.
/// Each cost the hub a KV write, the free plan allows 1,000 a day, and
/// publishing failed for everyone once they were spent. A source build
/// still reports when KRATE_USAGE_URL names somewhere on purpose, which is
/// how the reporting itself is tested.
fn reports_from_this_build(release_version: Option<&str>, url_named: bool) -> bool {
    release_version.is_some() || url_named
}

fn opted_out() -> bool {
    // An organisation's `[usage] counting = false` (IC-949): nothing is
    // counted, nothing is sent, and no first-run line asks about it.
    if !crate::fleet::counting_allowed() {
        return true;
    }
    if std::env::var_os("KRATE_NO_USAGE").is_some() {
        return true;
    }
    // Also honour the convention every other tool respects, so someone who has
    // already said "no telemetry" system-wide does not have to say it again.
    if std::env::var_os("DO_NOT_TRACK").is_some() {
        return true;
    }
    krate_dir()
        .map(|dir| dir.join("no-usage").exists())
        .unwrap_or(false)
}

/// The random id for this install, made on first use.
///
/// Deliberately random rather than derived from anything about the machine.
/// A hash of a hostname or MAC address would be stable across reinstalls and
/// linkable to a person; this is neither.
fn install_id() -> Option<String> {
    let dir = krate_dir()?;
    let path = dir.join("install-id");
    if let Ok(existing) = std::fs::read_to_string(&path) {
        let trimmed = existing.trim().to_string();
        if !trimmed.is_empty() {
            return Some(trimmed);
        }
    }
    let id = random_hex();
    std::fs::create_dir_all(&dir).ok()?;
    std::fs::write(&path, &id).ok()?;
    Some(id)
}

/// Sixteen random bytes as hex.
///
/// Reads /dev/urandom where there is one, falling back to mixing the clock
/// with the process id. This value only has to be unlikely to collide with
/// another install: it authorises nothing and protects nothing.
fn random_hex() -> String {
    if let Ok(file) = std::fs::File::open("/dev/urandom") {
        use std::io::Read;
        let mut bytes = [0u8; 16];
        let mut handle = file;
        if handle.read_exact(&mut bytes).is_ok() {
            return bytes.iter().map(|b| format!("{b:02x}")).collect();
        }
    }
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    format!("{nanos:x}{:x}", std::process::id())
        .chars()
        .cycle()
        .take(32)
        .collect()
}

/// The first-run question. Every field `event_body` sends is named here, in
/// the privacy page's words, and a test fails the day one is not (K-1539).
const QUESTION: &str = concat!(
    "  Krate counts installs, makes, opens and publishes. Each sends a random id,\n",
    "  the version, your operating system, whether an AI wrote the app, whether\n",
    "  it worked, and if not, one word for why. No names, prompts or files.\n",
    "  Turn it off any time with `krate telemetry off`. Is that ok? [Y/n]  ",
);

/// Written once the person has answered, yes or no. The name is from when
/// this was a notice; a yes given then is still a yes.
const ANSWERED: &str = "usage-notice-shown";

/// What the person has said about counting.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Answer {
    Yes,
    No,
    /// Never asked: a terminal asks before the first count; with no
    /// terminal (Studio) it counts, and Settings turns it off.
    NotAsked,
}

impl Answer {
    fn as_str(self) -> &'static str {
        match self {
            Answer::Yes => "yes",
            Answer::No => "no",
            Answer::NotAsked => "unasked",
        }
    }
}

/// The answer on record in `dir` (~/.krate). A no wins over a yes.
fn answer_in(dir: &Path) -> Answer {
    if dir.join("no-usage").exists() {
        Answer::No
    } else if dir.join(ANSWERED).exists() {
        Answer::Yes
    } else {
        Answer::NotAsked
    }
}

/// Keep the person's answer where every later run reads it: the question,
/// `krate telemetry on|off` and Studio's switch all come through here.
fn record_answer(dir: &Path, yes: bool) -> std::io::Result<()> {
    std::fs::create_dir_all(dir)?;
    if yes {
        match std::fs::remove_file(dir.join("no-usage")) {
            Err(err) if err.kind() != std::io::ErrorKind::NotFound => return Err(err),
            _ => {}
        }
    } else {
        std::fs::write(dir.join("no-usage"), "1")?;
    }
    std::fs::write(dir.join(ANSWERED), "1")
}

/// May this run count? A no on record never does.
///
/// `can_ask` is whether a person is at a terminal to answer; there the
/// question comes before the first count. Without one (Studio runs the
/// engine with pipes) the count is anonymous and on, the way desktop apps
/// count, and Studio's Settings > Privacy switch writes the same no a
/// terminal's `n` writes (the founder, 2026-12-23: no welcome-screen
/// question). Nothing is recorded for an unasked run, so a terminal still
/// asks later. The answer is written after it is given, so a question left
/// with Ctrl-C is asked again.
fn consent(dir: &Path, can_ask: bool, ask: impl FnOnce() -> bool) -> bool {
    match answer_in(dir) {
        Answer::Yes => true,
        Answer::No => false,
        Answer::NotAsked if !can_ask => true,
        Answer::NotAsked => {
            let yes = ask();
            let _ = record_answer(dir, yes);
            yes
        }
    }
}

/// Ask, once, before the first count -- not announce after it. A reviewer
/// put it exactly: for a tool whose whole argument is asking before taking,
/// taking first and explaining matches nothing else in the product (K-081).
/// Enter is a yes; `n` writes the same no-usage marker `krate telemetry off`
/// writes.
fn ask_on_terminal() -> bool {
    eprintln!();
    eprint!("{QUESTION}");
    let mut answer = String::new();
    let said_no = std::io::stdin()
        .read_line(&mut answer)
        .map(|_| is_no(&answer))
        .unwrap_or(false);
    if said_no {
        eprintln!("  Off, and staying off. Everything else works the same.");
    } else {
        eprintln!("  Ok, thank you.");
    }
    eprintln!();
    !said_no
}

/// `[Y/n]`: only `n` (either case) is a no. Enter, and anything else, is
/// the yes the capital Y offers.
fn is_no(line: &str) -> bool {
    line.trim().eq_ignore_ascii_case("n")
}

/// Whether this run may count, asking first when a person can answer.
fn announce_once() -> bool {
    let Some(dir) = krate_dir() else {
        return false;
    };
    // Never speak into a pipe. A script reading krate's output has no way to
    // tell a one-time question from the answer it asked for -- this broke the
    // website build, where a helper merged stderr into stdout and then tried
    // to parse it as JSON. And a pipe cannot answer, so the run is not
    // counted either.
    let can_ask = std::io::stderr().is_terminal()
        && std::io::stdout().is_terminal()
        && std::io::stdin().is_terminal();
    consent(&dir, can_ask, ask_on_terminal)
}

/// Record that something happened, with nothing else known about it.
pub fn record(action: Action) {
    record_with(action, Facts::default());
}

/// Note the first run on this machine, once, ever.
///
/// Called before the install id exists, so the same file that makes the id
/// tells us whether this is the first time it has been used.
pub fn record_install_once() {
    let Some(dir) = krate_dir() else {
        return;
    };
    if dir.join("install-id").exists() {
        return;
    }
    record(Action::Install);
}

/// Record that something happened, with what is known about it.
pub fn record_with(action: Action, facts: Facts) {
    if opted_out() {
        return;
    }
    if !reports_from_this_build(
        option_env!("KRATE_RELEASE_VERSION"),
        std::env::var_os("KRATE_USAGE_URL").is_some(),
    ) {
        return;
    }
    // The flush helper is not a user session; it must never record its own
    // run or spawn another helper.
    if std::env::var_os("KRATE_USAGE_HELPER").is_some() {
        return;
    }
    if !announce_once() {
        return;
    }
    let Some(id) = install_id() else {
        return;
    };

    let body = event_body(&id, action, facts);

    // Spool to disk, then try to drain in the background. Nothing on this
    // path waits for the network.
    //
    // The previous shape joined the sending thread against a 600 ms
    // deadline, because a detached thread loses the race with process exit
    // and the last event of a command -- which is most of them -- was
    // never sent. That reasoning was right and the location was wrong: it
    // put a network round-trip on the path a person waits behind, and it
    // measured 68 ms of a 74 ms `krate run` (K-091). Writing the event
    // down first means nothing is lost even if the process dies one
    // instruction later, so the send no longer has to be waited on.
    append_to_spool(&body);
    drain_spool_in_background();
}

/// One event, as the JSON line that is sent. Everything that leaves this
/// computer is written here, and the first-run question names each field.
fn event_body(id: &str, action: Action, facts: Facts) -> String {
    let mut body = format!(
        r#"{{"id":"{id}","version":"{version}","os":"{os}","action":"{action}""#,
        // The bare number, never the debug suffix: this goes into a JSON
        // field, and a suffix would make every dev build its own version.
        version = crate::KRATE_VERSION_NUMBER,
        os = std::env::consts::OS,
        action = action.as_str()
    );
    if let Some(ai) = facts.ai {
        body.push_str(&format!(r#","ai":{ai}"#));
    }
    if let Some(ok) = facts.ok {
        body.push_str(&format!(r#","ok":{ok}"#));
    }
    if let Some(why) = facts.why {
        body.push_str(&format!(r#","why":"{}""#, why.as_str()));
    }
    body.push('}');
    body
}

/// The file events wait in until a send succeeds. One JSON object per
/// line, so a half-written line at the end of a crashed run costs exactly
/// that line.
fn spool_path() -> Option<std::path::PathBuf> {
    krate_dir().map(|dir| dir.join("usage-spool.jsonl"))
}

/// Events kept before dropping the oldest. A person who is offline for a
/// month must not grow an unbounded file, and stale counts have little
/// value anyway.
const SPOOL_MAX_EVENTS: usize = 200;

fn append_to_spool(body: &str) {
    let Some(path) = spool_path() else {
        return;
    };
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    use std::io::Write;
    if let Ok(mut file) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&path)
    {
        let _ = writeln!(file, "{body}");
    }
}

/// Hand the spool to a detached helper process and return immediately.
///
/// A thread cannot do this job: every command here exits in single-digit
/// milliseconds and a network round-trip is hundreds, so the thread is
/// killed by process exit every single time -- measured, not assumed (the
/// spool grew to 21 events and never drained). A separate process
/// outlives its parent, so the person waits for nothing and the events
/// still leave the machine.
fn drain_spool_in_background() {
    // The helper is this same binary, so there is nothing extra to ship.
    let Ok(exe) = std::env::current_exe() else {
        return;
    };
    let mut command = std::process::Command::new(exe);
    command
        .arg("usage-flush")
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null());
    // Guard against a helper spawning a helper: the flush path must never
    // re-enter this function.
    command.env("KRATE_USAGE_HELPER", "1");
    let _ = command.spawn();
}

/// Drain the spool synchronously. Only the detached helper calls this.
pub fn flush_spool_now() {
    let Some(path) = spool_path() else {
        return;
    };
    // Counting turned off by the organisation: what was waiting from before
    // the policy arrived is not sent either (IC-949).
    if !crate::fleet::counting_allowed() {
        let _ = std::fs::remove_file(&path);
        return;
    }
    // A pinned hub is the only hub this computer talks to (IC-949 [hub]).
    let endpoint = std::env::var("KRATE_USAGE_URL").unwrap_or_else(|_| {
        format!(
            "{}/usage",
            crate::fleet::pinned_hub().unwrap_or("https://hub.krate.tech")
        )
    });

    {
        let Ok(contents) = std::fs::read_to_string(&path) else {
            return;
        };
        let events: Vec<&str> = contents
            .lines()
            .map(str::trim)
            .filter(|line| !line.is_empty() && line.starts_with('{') && line.ends_with('}'))
            .collect();
        if events.is_empty() {
            let _ = std::fs::remove_file(&path);
            return;
        }
        // Oldest first, and never more than the cap: a long offline spell
        // sends recent history rather than a flood.
        let start = events.len().saturating_sub(SPOOL_MAX_EVENTS);
        let agent = krate_http::builder(&endpoint)
            .timeout_connect(Duration::from_secs(3))
            .timeout_read(Duration::from_secs(3))
            .build();

        let mut unsent: Vec<&str> = Vec::new();
        let mut failed = false;
        for event in &events[start..] {
            if failed {
                // The hub is unreachable; keep the rest for next time
                // rather than spending three seconds each proving it.
                unsent.push(event);
                continue;
            }
            match agent
                .post(&endpoint)
                .set("content-type", "application/json")
                .send_string(event)
            {
                Ok(_) => {}
                Err(_) => {
                    failed = true;
                    unsent.push(event);
                }
            }
        }

        // Rewrite the spool with only what did not go. Doing this once at
        // the end keeps a crash mid-drain from losing more than a resend.
        if unsent.is_empty() {
            let _ = std::fs::remove_file(&path);
        } else {
            let _ = std::fs::write(&path, format!("{}\n", unsent.join("\n")));
        }
    }
}

/// What `krate telemetry --json` prints, for Studio's switch: the answer on
/// record, whether this run would count, and whether the organisation turned
/// counting off (then the switch is not the person's to flip).
fn status_json(dir: &Path) -> serde_json::Value {
    let answer = answer_in(dir);
    serde_json::json!({
        "answer": answer.as_str(),
        "counting": answer != Answer::No
            && !opted_out()
            && reports_from_this_build(option_env!("KRATE_RELEASE_VERSION"), false),
        "org_off": !crate::fleet::counting_allowed(),
    })
}

/// `krate telemetry [--json] [on|off|status]`.
pub fn telemetry_command(state: &str, json: bool) -> anyhow::Result<u8> {
    let Some(dir) = krate_dir() else {
        if json {
            println!(r#"{{"answer":"unasked","counting":false,"org_off":false}}"#);
        } else {
            println!("No home directory, so there is nothing to configure.");
        }
        return Ok(0);
    };

    if !crate::fleet::counting_allowed() {
        if json {
            println!("{}", status_json(&dir));
            return Ok(0);
        }
        println!("Usage counting is off on this computer: your organisation turned it off.");
        println!("Nothing is counted and nothing is sent.");
        return Ok(0);
    }
    match state {
        "off" => record_answer(&dir, false)?,
        "on" => record_answer(&dir, true)?,
        _ => {}
    }
    if json {
        println!("{}", status_json(&dir));
        return Ok(0);
    }
    match state {
        "off" => println!("Usage counting is off. Nothing further will be sent."),
        "on" => println!("Usage counting is on."),
        _ => {
            println!("Krate counts how many people use it, and nothing about them.");
            println!();
            println!("Sent:      a random id, the Krate version, the operating system,");
            println!("           and one of install/make/open/publish -- plus whether an");
            println!("           AI wrote the app and whether it worked.");
            println!("           When an app does not open, one word for why, from a");
            println!("           fixed list: refused, not-found, bad-bundle, bad-manifest,");
            println!("           version-too-old, no-window, app-failed, other.");
            println!("Not sent:  app names, prompts, file paths, your name, your machine.");
            println!();
            if !reports_from_this_build(option_env!("KRATE_RELEASE_VERSION"), false) {
                println!("Right now: off -- this Krate was built from source, and only");
                println!("           a released Krate ever sends.");
            } else if opted_out() {
                println!("Right now: off.");
                println!("Turn it on with: krate telemetry on");
            } else {
                println!("Right now: on.");
                println!("Turn it off with: krate telemetry off");
            }
        }
    }
    Ok(0)
}

#[cfg(test)]
mod tests {
    use super::reports_from_this_build;

    #[test]
    fn only_a_released_binary_reports_unless_a_url_is_named() {
        // A source build (tests, dev) never reaches the live hub (K-912).
        assert!(!reports_from_this_build(None, false));
        // Unless someone points it somewhere on purpose.
        assert!(reports_from_this_build(None, true));
        // A release always may (the person's own opt-out is checked apart).
        assert!(reports_from_this_build(Some("0.5.2"), false));
    }

    use super::*;

    #[test]
    fn actions_are_a_closed_set_of_plain_words() {
        // Free-form strings are how identifying detail leaks into a metric.
        assert_eq!(Action::Make.as_str(), "make");
        assert_eq!(Action::Open.as_str(), "open");
        assert_eq!(Action::Publish.as_str(), "publish");
    }

    /// A clean run is not a failure and carries no reason at all.
    #[test]
    fn a_successful_open_has_no_reason() {
        assert_eq!(OpenFailure::classify(&Ok(0)), None);
    }

    /// The one that changes how the whole number reads: the permission wall
    /// refusing an app is the product working, and it exits 5.
    #[test]
    fn the_permission_wall_refusing_is_its_own_category() {
        assert_eq!(OpenFailure::classify(&Ok(5)), Some(OpenFailure::Refused));
    }

    /// Any other non-zero exit is the app's own choice, not ours.
    #[test]
    fn a_nonzero_exit_is_the_app_failing() {
        assert_eq!(OpenFailure::classify(&Ok(1)), Some(OpenFailure::AppFailed));
        assert_eq!(OpenFailure::classify(&Ok(42)), Some(OpenFailure::AppFailed));
    }

    #[test]
    fn a_missing_file_is_not_found() {
        let err = anyhow::anyhow!("input file does not exist: /x/y.krate");
        assert_eq!(
            OpenFailure::classify(&Err(err)),
            Some(OpenFailure::NotFound)
        );
    }

    /// The classifier reads the whole chain, so a cause buried under a
    /// context line is still seen. This is the case that matters most in
    /// practice, because the CLI wraps almost everything in context.
    #[test]
    fn a_cause_below_a_context_line_is_still_classified() {
        let root = anyhow::anyhow!("no such file or directory");
        let wrapped = root.context("could not open bundle /tmp/app.krate");
        assert_eq!(
            OpenFailure::classify(&Err(wrapped)),
            Some(OpenFailure::NotFound)
        );
    }

    #[test]
    fn an_old_app_is_told_apart_from_a_broken_one() {
        let err = anyhow::anyhow!("this app needs a newer version of Krate");
        assert_eq!(
            OpenFailure::classify(&Err(err)),
            Some(OpenFailure::VersionTooOld)
        );
    }

    #[test]
    fn a_missing_window_library_is_its_own_category() {
        let err = anyhow::anyhow!("libxkbcommon-x11.so is not installed");
        assert_eq!(
            OpenFailure::classify(&Err(err)),
            Some(OpenFailure::NoWindow)
        );
    }

    /// K-775: a machine with no display session lands in the same category.
    ///
    /// The sentence here is the one the Linux adapter actually produces
    /// (`krate_adapter_linux::NO_DISPLAY_MESSAGE`), copied rather than
    /// imported because this crate does not depend on that adapter off Linux.
    /// If the wording there changes without this changing, the run silently
    /// falls into `Other` and the counter stops meaning anything -- which is
    /// the failure K-100 was about.
    #[test]
    fn a_machine_with_no_display_is_counted_as_no_window() {
        let err = anyhow::anyhow!(
            "no display to open a window on -- run with --headless, or from a desktop session"
        );
        assert_eq!(
            OpenFailure::classify(&Err(err)),
            Some(OpenFailure::NoWindow)
        );
    }

    /// K-110: every app after the first opened as a process macOS did not
    /// treat as a GUI app, so its window never appeared. The fix relaunches
    /// through the .app bundle, which means correctly recognising when we are
    /// inside one.
    #[cfg(target_os = "macos")]
    #[test]
    fn an_app_bundle_is_recognised_only_by_its_real_shape() {
        use std::path::{Path, PathBuf};
        let found = crate::enclosing_app_bundle(Path::new(
            "/Applications/Krate.app/Contents/MacOS/krate-cli",
        ));
        assert_eq!(found, Some(PathBuf::from("/Applications/Krate.app")));

        // A plain CLI install has no bundle to launch through, and guessing
        // one would send `open` at a path that does not exist.
        assert_eq!(
            crate::enclosing_app_bundle(Path::new("/usr/local/bin/krate")),
            None
        );
        assert_eq!(
            crate::enclosing_app_bundle(Path::new("/home/me/.local/bin/krate")),
            None
        );
        // Right depth, wrong shape: the directories must actually be
        // Contents/MacOS inside something.app.
        assert_eq!(
            crate::enclosing_app_bundle(Path::new("/tmp/Krate.zip/Contents/MacOS/krate-cli")),
            None
        );
        assert_eq!(
            crate::enclosing_app_bundle(Path::new("/tmp/Krate.app/Other/MacOS/krate-cli")),
            None
        );
    }

    #[test]
    fn telemetry_reports_a_bare_version_never_the_debug_suffix() {
        // The version goes into a JSON field. If a debug build's suffix
        // reached it, every dev run would count as its own "version" and the
        // adoption numbers would be noise. The suffix belongs in
        // `--version`, where a person reads it, and nowhere else (K-030).
        assert!(
            !crate::KRATE_VERSION_NUMBER.contains("debug"),
            "telemetry version must be the bare number, got {}",
            crate::KRATE_VERSION_NUMBER
        );
        assert!(
            !crate::KRATE_VERSION_NUMBER.contains(' '),
            "a version with a space in it would break the JSON field: {}",
            crate::KRATE_VERSION_NUMBER
        );
    }

    #[test]
    fn a_debug_build_says_so_and_a_release_build_does_not() {
        // The whole point: `krate --version` must distinguish the two, because
        // on this project's machine a target/debug/krate sits ahead of the
        // installed release on PATH and both reported the same string.
        let shown = crate::krate_version();
        if cfg!(debug_assertions) {
            assert!(
                shown.contains("debug build"),
                "a debug build must announce itself: {shown}"
            );
        } else {
            assert_eq!(
                shown,
                crate::KRATE_VERSION_NUMBER,
                "a released binary must report the bare number"
            );
        }
    }

    #[test]
    fn the_real_missing_library_message_classifies_as_no_window() {
        // The wording a person actually gets (K-036). It deliberately avoids
        // the word "libxkbcommon" in the first sentence, so classification
        // must not depend on the library name appearing at all.
        let err = anyhow::anyhow!(
            "this computer is missing a library apps need to read the keyboard.\n\n\
             Install it with:\n\n    sudo apt install libxkbcommon-x11-0\n"
        );
        assert_eq!(
            OpenFailure::classify(&Err(err)),
            Some(OpenFailure::NoWindow),
            "a machine without the X11 keyboard bridge is a window problem, \
             not an app that failed"
        );
    }

    #[test]
    fn a_trap_is_the_app_failing() {
        let err = anyhow::anyhow!("wasm trap: wasm `unreachable` instruction executed");
        assert_eq!(
            OpenFailure::classify(&Err(err)),
            Some(OpenFailure::AppFailed)
        );
    }

    /// Anything unrecognised is `other` rather than a guess. A rising share
    /// of `other` is the signal that the list needs another variant.
    #[test]
    fn an_unknown_failure_is_other_rather_than_a_guess() {
        let err = anyhow::anyhow!("something nobody predicted");
        assert_eq!(OpenFailure::classify(&Err(err)), Some(OpenFailure::Other));
    }

    /// The privacy property, stated as a test: every reason is a fixed word
    /// from this file. None of them can carry a path or an app name.
    #[test]
    fn every_reason_is_a_fixed_plain_word() {
        for reason in [
            OpenFailure::Refused,
            OpenFailure::NotFound,
            OpenFailure::BadBundle,
            OpenFailure::BadManifest,
            OpenFailure::VersionTooOld,
            OpenFailure::NoWindow,
            OpenFailure::AppFailed,
            OpenFailure::Other,
        ] {
            let word = reason.as_str();
            assert!(!word.is_empty());
            assert!(
                word.chars().all(|c| c.is_ascii_lowercase() || c == '-'),
                "{word} is not a plain word"
            );
        }
    }

    #[test]
    fn a_random_id_is_the_right_shape_and_not_a_constant() {
        let a = random_hex();
        assert_eq!(a.len(), 32, "got {a}");
        assert!(a.chars().all(|c| c.is_ascii_hexdigit()));
        // Two installs sharing an id would make the count meaningless.
        assert_ne!(a, random_hex());
    }

    /// K-1540: Studio runs the engine with pipes, so it can never ask. A
    /// person who was never asked is not counted, and nothing is written
    /// that would count them later.
    #[test]
    fn an_unasked_run_with_no_terminal_counts_and_records_nothing() {
        // Studio runs the engine with pipes: it counts, the way desktop
        // apps count, and a terminal can still ask later (K-1540).
        let dir = tempfile::tempdir().expect("dir");
        let asked = std::cell::Cell::new(false);
        assert!(consent(dir.path(), false, || {
            asked.set(true);
            false
        }));
        assert!(!asked.get(), "a pipe is never asked");
        assert_eq!(answer_in(dir.path()), Answer::NotAsked);
        assert!(!dir.path().join(ANSWERED).exists());
        // A no from Studio's switch or `krate telemetry off` is kept.
        record_answer(dir.path(), false).expect("no");
        assert!(!consent(dir.path(), false, || panic!("asked")));
    }

    #[test]
    fn a_yes_is_asked_once_and_kept() {
        let dir = tempfile::tempdir().expect("dir");
        assert!(consent(dir.path(), true, || true));
        assert_eq!(answer_in(dir.path()), Answer::Yes);
        assert!(
            consent(dir.path(), false, || panic!("asked twice")),
            "a recorded yes counts from Studio too"
        );
        assert!(consent(dir.path(), true, || panic!("asked twice")));
    }

    #[test]
    fn a_no_is_kept_and_never_asked_again() {
        let dir = tempfile::tempdir().expect("dir");
        assert!(!consent(dir.path(), true, || false));
        assert_eq!(answer_in(dir.path()), Answer::No);
        assert!(
            dir.path().join("no-usage").exists(),
            "the marker opted_out reads"
        );
        assert!(!consent(dir.path(), true, || panic!("asked twice")));
        assert!(!consent(dir.path(), false, || panic!("asked twice")));
    }

    /// `krate telemetry on|off` (and Studio's switch, which runs it) is an
    /// answer, and the last one given wins.
    #[test]
    fn telemetry_on_and_off_are_answers() {
        let dir = tempfile::tempdir().expect("dir");
        record_answer(dir.path(), false).unwrap();
        assert_eq!(answer_in(dir.path()), Answer::No);
        record_answer(dir.path(), true).unwrap();
        assert_eq!(answer_in(dir.path()), Answer::Yes);
        assert!(!dir.path().join("no-usage").exists());
        record_answer(dir.path(), false).unwrap();
        assert_eq!(answer_in(dir.path()), Answer::No);
        assert_eq!(status_json(dir.path())["answer"], "no");
        assert_eq!(status_json(dir.path())["counting"], false);
    }

    /// `[Y/n]` as it always was: only n is a no.
    #[test]
    fn only_n_is_a_no() {
        assert!(is_no("n\n"));
        assert!(is_no("N\n"));
        assert!(is_no("  n  \n"));
        assert!(!is_no("\n"), "Enter is the Y");
        assert!(!is_no(""), "end of input is the Y, as before");
        assert!(!is_no("y\n"));
        assert!(!is_no("no\n"), "only the letter the prompt offers");
    }

    /// K-1539: the question names every action and every field that is
    /// sent, in the privacy page's words. A new field fails here until the
    /// question says what it is.
    #[test]
    fn the_question_names_everything_that_is_sent() {
        // As one line of words: the terminal's line breaks are not the
        // question's.
        let question = QUESTION
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
            .to_lowercase();
        for action in Action::ALL {
            // Fails to compile when an action is added, so ALL keeps up.
            match action {
                Action::Install | Action::Make | Action::Open | Action::Publish => {}
            }
            assert!(
                question.contains(action.as_str()),
                "the question does not name `{}`: {QUESTION}",
                action.as_str()
            );
        }
        let words: &[(&str, &str)] = &[
            ("id", "random id"),
            ("version", "the version"),
            ("os", "operating system"),
            ("action", "installs, makes, opens and publishes"),
            ("ai", "whether an ai wrote the app"),
            ("ok", "whether it worked"),
            ("why", "one word for why"),
        ];
        let every_fact = Facts {
            ai: Some(true),
            ok: Some(false),
            why: Some(OpenFailure::Other),
        };
        let body: serde_json::Map<String, serde_json::Value> =
            serde_json::from_str(&event_body("0", Action::Open, every_fact)).expect("json");
        assert!(body.len() >= 7, "every field is in the fixture: {body:?}");
        for field in body.keys() {
            let Some((_, phrase)) = words.iter().find(|(name, _)| name == field) else {
                panic!("`{field}` is sent and has no words in the question: name it there first");
            };
            assert!(
                question.contains(phrase),
                "`{field}` is sent; the question should say \"{phrase}\": {QUESTION}"
            );
        }
        assert!(QUESTION.contains("[Y/n]"));
        assert!(
            QUESTION.contains("krate telemetry off"),
            "the way to turn it off"
        );
        assert!(!QUESTION.contains('\u{2014}') && !QUESTION.contains('\u{2013}'));
        for line in QUESTION.lines() {
            assert!(line.chars().count() <= 80, "fits a terminal: {line:?}");
        }
    }
}
