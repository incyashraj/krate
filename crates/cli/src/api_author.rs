//! Authoring against a model API instead of a coding CLI.
//!
//! Every other provider in Krate is a program on PATH that already knows how
//! to edit files and run commands. This one is not: it is an HTTP endpoint
//! that can only produce text. So the agent loop that a CLI gives us for
//! free has to be written here.
//!
//! ## The loop
//!
//! The model gets the same authoring prompt every CLI provider gets, plus a
//! small set of tools it can call: write a file, read a file, and run
//! `krate check-app`. It writes code, asks for the check, reads the errors,
//! and fixes them. That is exactly what the CLI agents do; the difference is
//! that here Krate is the one executing the tool calls.
//!
//! ## What it may touch
//!
//! Every path is resolved inside the app directory and refused if it escapes.
//! The only command that can be run is this binary's own `check-app`, never
//! an arbitrary shell line. A CLI agent is sandboxed by its own permission
//! system; this loop is sandboxed by having no general command tool at all.

use std::io::Write;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};

use crate::api_key::{self, ApiVendor};

/// How many times the model may act before the loop gives up. A build that
/// has not converged in this many rounds is not one round from converging,
/// and a runaway loop against a paid API is the person's money.
const MAX_ROUNDS: usize = 40;

/// The most one reply may be, in tokens.
///
/// 8,192 is roughly 30 KB of Rust, and a single-file app can reach that on
/// its own: `krate-checklist`, the worked example the model is told to
/// adapt, is 28 KB. A reply that hits the ceiling is truncated mid-file and
/// costs a whole round to discover, so the ceiling was being paid for in
/// rounds. Raised with room to spare; the loop still tells the model to
/// split long files when it does hit it.
///
/// This is also what the budget guard reserves for the next call, so the
/// two must be the same number: a request that may return 16,000 tokens and
/// a guard that budgets 8,192 would let a run pass its ceiling by a round.
const MAX_REPLY_TOKENS: u64 = 16_000;

/// The most a plan's one answer may run to (K-862).
///
/// A plan is one JSON object: up to three short questions, or three
/// sentences and a short list. That is a few hundred tokens. It was sent
/// with the build loop's 16,000 ceiling and the whole tool schema, so the
/// worst case was about $0.41 of Opus output per plan, on a step the build
/// service offers twelve times an hour to anyone signed in. 2,000 is several
/// times what an honest plan needs and a fortieth of that bill.
const PLAN_REPLY_TOKENS: u64 = 2_000;

/// Room for thinking on top of a reply, for an OpenAI model that thinks.
///
/// OpenAI counts a model's thinking against the same ceiling as its answer,
/// and a reply that spends the whole ceiling thinking comes back empty. Its
/// reasoning guide asks for at least 25,000 tokens for both; a build gets
/// 32,000. A plan thinks at the low setting and needs far less.
const THINKING_TOKENS: u64 = 16_000;
const PLAN_THINKING_TOKENS: u64 = 8_000;

/// The most one app may cost before the loop stops, in US dollars.
///
/// Rounds alone were never a spending limit, only a proxy for one, and a bad
/// proxy: measured on this machine, the same request converged in 7 rounds on
/// Opus and took 92 on Haiku. Priced out on Opus with the pack cached, the 40
/// rounds allowed here run to about $7.72 -- several times what a normal
/// build costs. Nothing was watching that.
///
/// A WARNING about that "normal build" figure: this comment used to name
/// $0.76, and nothing ever measured it. The only $0.76 anywhere was a
/// hardcoded string in a test harness's fake agent, written to match this
/// sentence, which the sentence then cited back. The hub has recorded zero
/// real builds. Derived from this machine's own transcripts instead -- a
/// ~25,000 token pack, a MEDIAN of 14.5 tool calls (not the 7 above, which
/// is the optimistic tail), and this crate's own rate card -- a typical
/// Opus build prices at about $1.40, with a realistic range of $0.50 to
/// $3.00 and the ceiling below stopping anything worse.
///
/// That is still derived, not measured. The FIRST real build emits a true
/// `krate-spend:` line; that line is the number to trust, and it is worth
/// reading before opening the door wide.
///
/// One correction to the intuition around it: losing the cache costs about
/// 75%, but DOUBLING THE ROUNDS costs more, because output tokens are the
/// majority of the bill at these sizes and output is never cacheable. A
/// build that will not converge is the expensive failure, not a cold cache.
///
/// So the ceiling is the thing actually being protected: money. It is checked
/// against the token counts the API itself returns, not an estimate, and a
/// build that reaches it stops with a sentence the person can read.
///
/// The number is chosen to be unreachable by honest builds and firm on
/// runaways: roughly four times a typical Opus build, and about the point
/// where a loop is clearly not converging rather than merely having a hard
/// day. `KRATE_BUILD_BUDGET_USD` overrides it.
const DEFAULT_BUDGET_USD: f64 = 3.50;

/// The rate card: what each model charges per million tokens, and since when
/// (IC-636, IC-764).
///
/// Each row is (name fragment, effective-from, input, output, cache write,
/// cache read). The dates are the point: the old table was a bare
/// string-match, and when Anthropic changed Sonnet 5's rates on 2026-09-01
/// the compiled numbers kept pricing calls at the old 2/10 -- every build's
/// spend understated, and the budget ceiling firing late because of it. A
/// dated row can be checked against the vendor's published change; an undated
/// number can only be trusted.
///
/// Order matters: first fragment match wins, so the more specific name goes
/// first.
const RATE_CARD: &[(&str, &str, f64, f64, f64, f64)] = &[
    ("haiku", "2025-10-01", 1.00, 5.00, 1.25, 0.10),
    // Anthropic's 2026-09-01 change: 3/15, five-minute cache writes 3.75,
    // cache reads 0.30. The stale 2/10 row this replaces is the exact
    // understatement IC-636 records.
    ("sonnet-5", "2026-09-01", 3.00, 15.00, 3.75, 0.30),
    ("sonnet", "2025-05-01", 3.00, 15.00, 3.75, 0.30),
    // OpenAI's rows were read on its own model pages on the date given.
    ("gpt-6.3-astra", "2027-01-01", 8.00, 40.00, 10.00, 0.40),
    ("gpt-6.2-sol", "2027-01-01", 2.00, 10.00, 2.50, 0.10),
    ("gpt-6.1-terra", "2027-01-01", 1.00, 5.00, 1.25, 0.05),
    ("gpt-6-luna", "2027-01-01", 0.10, 0.50, 0.125, 0.01),
    ("gpt-4o", "2024-08-01", 2.50, 10.00, 2.50, 1.25),
    ("opus", "2025-05-01", 5.00, 25.00, 6.25, 0.50),
];

/// A model's rates, and whether they came from its own row.
///
/// An unknown model gets its family's dearest prices -- Opus's, or Astra's for
/// an OpenAI name -- because guessing low on a model we do not recognise would
/// quietly raise the ceiling on exactly the runs we understand least. The
/// caller is told it is a guess, so the evidence can say "priced as unknown"
/// rather than presenting the guess as the vendor's rate.
fn prices(model: &str) -> ((f64, f64, f64, f64), bool) {
    for (fragment, _, inp, out, cw, cr) in RATE_CARD {
        if model.contains(fragment) {
            return ((*inp, *out, *cw, *cr), true);
        }
    }
    if model.starts_with("gpt-") {
        return ((8.00, 40.00, 10.00, 0.40), false);
    }
    ((5.00, 25.00, 6.25, 0.50), false)
}

/// Announce what this run cost, for anything downstream that has to
/// account for it: the build service records it against the account, and a
/// person who brought their own key deserves to see the number rather than
/// be told it is "a few cents". Stderr, because stdout is the app's own
/// output; a fixed prefix, because a log line that has to be guessed at is
/// a log line that will be parsed wrong.
///
/// Emitted on every exit that spent anything, success or not -- a build
/// that failed on the fourth round still cost four rounds.
///
/// The token counts ride along behind the number, because the dollars
/// alone cannot say WHY a build cost what it did. Caching is the largest
/// lever on that cost and it fails silently: if a breakpoint stops
/// matching, nothing breaks and nothing is logged, the bill simply
/// doubles. `cache_read` near zero on a multi-round build is that failure,
/// visible at a glance.
///
/// Additive fields on the same prefix, so the build service's parser keeps
/// working unchanged.
pub(crate) fn announce_spend_detailed(
    dollars: f64,
    model: &str,
    rounds: usize,
    input: u64,
    output: u64,
    cache_write: u64,
    cache_read: u64,
) {
    eprintln!(
        "krate-spend: {{\"usd\": {dollars:.4}, \"model\": \"{model}\", \"rounds\": {rounds}, \
         \"input\": {input}, \"output\": {output}, \
         \"cache_write\": {cache_write}, \"cache_read\": {cache_read}}}"
    );
}

/// What the run has cost so far, in dollars, from the API's own counts.
#[derive(Default)]
struct Spend {
    input: u64,
    output: u64,
    cache_write: u64,
    cache_read: u64,
}

impl Spend {
    /// Add one reply's usage, and say whether there was any to add.
    ///
    /// This used to count a missing field as zero, on the theory that a
    /// billing detail must never stop somebody's app being made. That theory
    /// is the hole IC-764 names: a vendor change that drops or renames the
    /// usage block makes every subsequent call cost $0.00 in our arithmetic,
    /// and the ceiling never fires while real money leaves. A reply that
    /// cannot be priced has to stop the loop BEFORE the next call -- the
    /// caller does that; this reports the fact.
    fn add(&mut self, vendor: ApiVendor, reply: &serde_json::Value) -> bool {
        let usage = &reply["usage"];
        if !usage.is_object() {
            return false;
        }
        let n = |key: &str| usage.get(key).and_then(|v| v.as_u64()).unwrap_or(0);
        match vendor {
            ApiVendor::Anthropic => {
                self.input += n("input_tokens");
                self.output += n("output_tokens");
                self.cache_write += n("cache_creation_input_tokens");
                self.cache_read += n("cache_read_input_tokens");
                // Zero input AND zero output is not a real reply's usage;
                // it is the shape of a renamed field.
                usage.get("input_tokens").is_some() || usage.get("output_tokens").is_some()
            }
            ApiVendor::OpenAi => {
                // OpenAI's input count includes what the cache read and
                // wrote; each token is billed at one of the three rates.
                let detail = |key: &str| {
                    usage["input_tokens_details"]
                        .get(key)
                        .and_then(|v| v.as_u64())
                        .unwrap_or(0)
                };
                let (read, written) = (detail("cached_tokens"), detail("cache_write_tokens"));
                self.input += n("input_tokens").saturating_sub(read + written);
                self.output += n("output_tokens");
                self.cache_write += written;
                self.cache_read += read;
                usage.get("input_tokens").is_some() || usage.get("output_tokens").is_some()
            }
        }
    }

    fn dollars(&self, model: &str) -> f64 {
        let ((inp, out, cw, cr), _known) = prices(model);
        (self.input as f64 * inp
            + self.output as f64 * out
            + self.cache_write as f64 * cw
            + self.cache_read as f64 * cr)
            / 1_000_000.0
    }

    /// The most the NEXT call could add, in dollars, overstated on purpose.
    ///
    /// The ceiling used to be checked only after a call had been paid for,
    /// which reads honestly for small rounds and stops reading at all when
    /// one round is expensive: a long conversation resent uncached is input
    /// tokens alone worth dollars. Before each call the worst case is
    /// reserved against the budget -- the request's bytes at a deliberately
    /// low 3 bytes per token (fewer bytes per token means MORE tokens, so
    /// this overstates), plus the full output allowance -- and a call whose
    /// worst case cannot fit does not start.
    fn worst_next_call(&self, model: &str, request_bytes: usize, max_tokens: u64) -> f64 {
        let ((inp, out, _cw, _cr), _known) = prices(model);
        let est_input_tokens = (request_bytes as f64) / 3.0;
        (est_input_tokens * inp + max_tokens as f64 * out) / 1_000_000.0
    }
}

fn budget_usd() -> f64 {
    std::env::var("KRATE_BUILD_BUDGET_USD")
        .ok()
        .and_then(|v| v.trim().parse::<f64>().ok())
        .filter(|v| *v > 0.0)
        .unwrap_or(DEFAULT_BUDGET_USD)
}

/// Cap on what a read_file tool call returns, so one enormous file cannot
/// eat the whole context window.
const MAX_READ_BYTES: usize = 60_000;

/// The model each vendor defaults to, with the date somebody last confirmed
/// it against the live API (IC-762).
///
/// The previous default here was `claude-sonnet-4-20250514`, which Anthropic
/// retired on 2026-06-15 -- so `krate create --agent anthropic` failed with a
/// raw 404 for everyone who had not set the env var, for months, and nothing
/// in this file could say why. A default that names a dated snapshot retires
/// with it; these entries carry a validated-on date so the next person can
/// see how stale the claim is, and the retirement error below says what to do
/// instead of handing back the API's JSON.
///
/// Deliberately the strong coding model rather than the cheap one, per the
/// founder's quality-over-spend call: the loop's cost is dominated by rounds,
/// a weaker model spends more of them (measured: 7 rounds on Opus vs 92 on
/// Haiku for the same app), and the budget ceiling above is the real limit.
const MODEL_DEFAULTS: &[(ApiVendor, &str, &str)] = &[
    (
        ApiVendor::Anthropic,
        "claude-opus-5",
        "validated 2026-09-06",
    ),
    // OpenAI switches gpt-4o off on 2027-01-14 (K-1628). Sol is the one its
    // models page gives for everyday coding. Read there, not run: no key was
    // spent on it.
    (ApiVendor::OpenAi, "gpt-6.2-sol", "validated 2027-01-01"),
];

/// The catalog default for a vendor, before any env override.
fn default_model(vendor: ApiVendor) -> &'static str {
    MODEL_DEFAULTS
        .iter()
        .find(|(v, _, _)| *v == vendor)
        .map(|(_, model, _)| *model)
        .unwrap_or("")
}

/// The variable a person names a model with.
fn model_env(vendor: ApiVendor) -> &'static str {
    match vendor {
        ApiVendor::Anthropic => "KRATE_ANTHROPIC_MODEL",
        ApiVendor::OpenAi => "KRATE_OPENAI_MODEL",
    }
}

/// The model the person named, if they named one.
fn named_model(vendor: ApiVendor) -> Option<String> {
    std::env::var(model_env(vendor))
        .ok()
        .map(|name| name.trim().to_string())
        .filter(|name| !name.is_empty())
}

/// The model this process moved to when the vendor no longer had the default.
static MOVED_TO: std::sync::Mutex<Option<String>> = std::sync::Mutex::new(None);

pub(crate) fn model_for(vendor: ApiVendor) -> String {
    named_model(vendor)
        .or_else(|| MOVED_TO.lock().ok().and_then(|moved| moved.clone()))
        .unwrap_or_else(|| default_model(vendor).to_string())
}

/// The file the authoring process leaves in the app's folder when it had to
/// move to another model, so the process that packs the app records the model
/// that really wrote it.
const MOVED_FILE: &str = ".krate-model";

/// Leave word of a move for the process that started this one.
pub(crate) fn leave_moved_model(app_dir: &Path) {
    if let Some(model) = MOVED_TO.lock().ok().and_then(|moved| moved.clone()) {
        let _ = write_in_app(&app_dir.join(MOVED_FILE), &model);
    }
}

/// Take that word, and the file with it. Only a model's name is believed: the
/// folder is one an AI writes in.
pub(crate) fn take_moved_model(app_dir: &Path) {
    if let Some(said) = moved_model_in(app_dir) {
        if let Ok(mut moved) = MOVED_TO.lock() {
            *moved = Some(said);
        }
    }
}

fn moved_model_in(app_dir: &Path) -> Option<String> {
    let path = app_dir.join(MOVED_FILE);
    let said = read_in_app(&path).unwrap_or_default();
    let _ = std::fs::remove_file(&path);
    [ApiVendor::Anthropic, ApiVendor::OpenAi]
        .iter()
        .any(|vendor| coding_rank(*vendor, &said).is_some())
        .then_some(said)
}

/// Is this API error the model itself not existing -- retired, misspelled, or
/// not open to this key?
///
/// A 404 from either vendor's endpoint means the model, not the route: the
/// URL is fixed and correct. OpenAI also answers 403 with the code
/// `model_not_found`. A 400 that names the model AND says it is not there is
/// the other spelling of the same fact; a 400 that only names it is about
/// something else we sent ("tools are not supported for gpt-..."), and
/// blaming the model for that hides the real fault.
fn looks_like_unknown_model(code: u16, detail: &str, model: &str) -> bool {
    if code == 404 || detail.contains("model_not_found") {
        return true;
    }
    code == 400
        && detail.contains(model)
        && [
            "not a valid model",
            "does not exist",
            "not found",
            "deprecated",
            "retired",
            "shut down",
        ]
        .iter()
        .any(|sign| detail.contains(sign))
}

/// How well a model suits writing an app: lower is better, and `None` is a
/// model that does something else, or one this file does not know.
///
/// The name carries the kind and the version: `gpt-6.2-sol`,
/// `claude-opus-5-6`, `claude-opus-4-5-20251101`. The kind comes first,
/// because it also sets the price -- a person whose default is gone is not
/// moved to a model four times dearer while a nearer one is there -- and the
/// newest of a kind wins.
fn coding_rank(vendor: ApiVendor, id: &str) -> Option<(usize, std::cmp::Reverse<(u32, u32)>)> {
    let number = |text: &str| text.parse::<u32>().ok().filter(|n| *n < 1_000);
    let (kind, version) = match vendor {
        ApiVendor::OpenAi => {
            let (version, kind) = id.strip_prefix("gpt-")?.split_once('-')?;
            let (major, minor) = version.split_once('.').unwrap_or((version, "0"));
            (kind, (number(major)?, number(minor)?))
        }
        ApiVendor::Anthropic => {
            let mut parts = id.strip_prefix("claude-")?.split('-');
            let kind = parts.next()?;
            let major = number(parts.next()?)?;
            let minor = parts.next().and_then(number).unwrap_or(0);
            (kind, (major, minor))
        }
    };
    let kinds: &[&str] = match vendor {
        ApiVendor::OpenAi => &["sol", "terra", "astra", "luna"],
        ApiVendor::Anthropic => &["opus", "sonnet", "haiku"],
    };
    let place = kinds.iter().position(|k| *k == kind)?;
    Some((place, std::cmp::Reverse(version)))
}

/// The best model for writing an app in a vendor's own list, leaving out the
/// ones already refused and the ones past their last day.
fn best_listed(
    vendor: ApiVendor,
    list: &serde_json::Value,
    refused: &[String],
    today: &str,
) -> Option<String> {
    list["data"]
        .as_array()?
        .iter()
        // OpenAI says when a model ends: "2027-01-14", or null.
        .filter(|m| m["shutdown_date"].as_str().is_none_or(|last| last > today))
        .filter_map(|m| m["id"].as_str())
        .filter(|id| !refused.iter().any(|r| r == id))
        .filter_map(|id| coding_rank(vendor, id).map(|rank| (rank, id)))
        .min()
        .map(|(_, id)| id.to_string())
}

/// Whether an OpenAI model thinks before it answers, which decides what it may
/// be sent: an older one refuses the settings for it.
fn openai_thinks(model: &str) -> bool {
    let major = |rest: &str| {
        let digits: String = rest.chars().take_while(char::is_ascii_digit).collect();
        digits.parse::<u32>().ok()
    };
    match model.strip_prefix("gpt-") {
        Some(rest) => major(rest).is_some_and(|n| n >= 5),
        None => model.strip_prefix('o').and_then(major).is_some(),
    }
}

/// The ceiling sent for one reply, thinking included. The budget guard
/// reserves this same number.
fn reply_ceiling(vendor: ApiVendor, model: &str, reply: u64) -> u64 {
    if vendor != ApiVendor::OpenAi || !openai_thinks(model) {
        return reply;
    }
    reply
        + if reply <= PLAN_REPLY_TOKENS {
            PLAN_THINKING_TOKENS
        } else {
            THINKING_TOKENS
        }
}

/// Did this batch of tool calls end in a state the check has verified?
///
/// Each event is (tool name, was it a passing check_app). The rule is the
/// acceptance-order rule (IC-767): only a check that comes after the final
/// mutation says anything about what is on disk. A passing check followed by
/// a write is a verdict about a tree that no longer exists.
fn batch_ends_verified(events: &[(String, bool)]) -> bool {
    let mut verified = false;
    for (name, passing_check) in events {
        if *passing_check {
            verified = true;
        } else if name == "write_file" {
            verified = false;
        }
    }
    verified
}

/// A tool call the model asked for.
struct ToolCall {
    id: String,
    name: String,
    input: serde_json::Value,
}

/// Resolve a model-supplied path inside the app directory, or refuse it.
///
/// The model is told to use relative paths, but it is a language model and
/// will occasionally produce `../` or an absolute path. Containment is
/// checked here rather than trusted there.
fn resolve_in_app(app_dir: &Path, raw: &str) -> Result<PathBuf, String> {
    let candidate = Path::new(raw);
    if candidate.is_absolute() {
        return Err(format!(
            "{raw} is an absolute path; use a path inside the app"
        ));
    }
    let joined = app_dir.join(candidate);
    // Compare against the app dir after normalising `..` lexically. The file
    // may not exist yet, so canonicalize() is not available for the target.
    let mut normalized = PathBuf::new();
    for part in joined.components() {
        match part {
            std::path::Component::ParentDir => {
                if !normalized.pop() {
                    return Err(format!("{raw} points outside the app"));
                }
            }
            std::path::Component::CurDir => {}
            other => normalized.push(other.as_os_str()),
        }
    }
    let root = app_dir
        .canonicalize()
        .unwrap_or_else(|_| app_dir.to_path_buf());
    if !normalized.starts_with(&root) && !normalized.starts_with(app_dir) {
        return Err(format!("{raw} points outside the app"));
    }

    // The lexical check above is not containment on its own (IC-768). The
    // model cannot make a symlink through write_file, but check_app runs a
    // full cargo build in this directory, and anything that build executes
    // can drop one -- after which `src/lib.rs` is a perfectly relative path
    // whose middle or end walks out of the app. So every component that
    // exists is checked for being a link, from the app root down.
    // Strip against whichever spelling of the root the path carries. On
    // macOS the temp dir is `/var/...` while its canonical form is
    // `/private/var/...`; stripping only the canonical form silently skipped
    // this walk for every app under /tmp, and the directory-link escape
    // below went straight through it.
    let mut walk = app_dir.to_path_buf();
    if let Ok(relative) = normalized
        .strip_prefix(&root)
        .or_else(|_| normalized.strip_prefix(app_dir))
    {
        for part in relative.components() {
            walk.push(part.as_os_str());
            match std::fs::symlink_metadata(&walk) {
                Ok(meta) if meta.file_type().is_symlink() => {
                    return Err(format!(
                        "{raw} goes through a symlink, which could point outside the app"
                    ));
                }
                // Nothing at this component: the rest of the path does not
                // exist yet, so there is nothing left that could be a link.
                Err(_) => break,
                Ok(_) => {}
            }
        }
    }
    Ok(normalized)
}

/// Read a file the model asked for, without following a final symlink.
///
/// `resolve_in_app` vets every component that existed when it looked; this
/// closes the gap between that check and the open. On unix the open itself
/// refuses a symlink (O_NOFOLLOW), so a link swapped into place after the
/// check is refused rather than followed.
fn read_in_app(target: &Path) -> std::io::Result<String> {
    #[cfg(unix)]
    {
        use std::io::Read;
        use std::os::unix::fs::OpenOptionsExt;
        let mut file = std::fs::OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_NOFOLLOW)
            .open(target)?;
        let mut text = String::new();
        file.read_to_string(&mut text)?;
        Ok(text)
    }
    #[cfg(not(unix))]
    {
        std::fs::read_to_string(target)
    }
}

/// Write a file the model asked for: atomically, and never through a link.
///
/// The bytes go to a temporary sibling first and are renamed into place, so
/// an interrupted write leaves the old file or the complete new one, never a
/// torn half (the same discipline pack uses, IC-861). Rename has the second
/// property this needs: if something swapped a symlink into place after the
/// checks, rename replaces the link itself rather than writing through it.
fn write_in_app(target: &Path, contents: &str) -> std::io::Result<()> {
    let name = target
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| "file".to_string());
    let staging = target.with_file_name(format!(".{name}.{}.tmp", std::process::id()));
    std::fs::write(&staging, contents)?;
    match std::fs::rename(&staging, target) {
        Ok(()) => Ok(()),
        Err(err) => {
            let _ = std::fs::remove_file(&staging);
            Err(err)
        }
    }
}

/// Run one tool call and return what the model should see.
fn run_tool(app_dir: &Path, krate_bin: &str, call: &ToolCall) -> String {
    match call.name.as_str() {
        "write_file" => {
            let path = call.input["path"].as_str().unwrap_or_default();
            let contents = call.input["contents"].as_str().unwrap_or_default();
            match resolve_in_app(app_dir, path) {
                Err(why) => format!("refused: {why}"),
                Ok(target) => {
                    if let Some(parent) = target.parent() {
                        let _ = std::fs::create_dir_all(parent);
                    }
                    match write_in_app(&target, contents) {
                        Ok(()) => {
                            crate::report_progress_note(&format!("writing {path}"));
                            // The digest goes into the transcript with the
                            // path, so what was written is checkable later
                            // rather than a size someone has to trust.
                            let digest = {
                                use sha2::{Digest, Sha256};
                                let mut hasher = Sha256::new();
                                hasher.update(contents.as_bytes());
                                format!("{:x}", hasher.finalize())
                            };
                            format!(
                                "wrote {path} ({} bytes, sha256:{})",
                                contents.len(),
                                &digest[..16]
                            )
                        }
                        Err(err) => format!("could not write {path}: {err}"),
                    }
                }
            }
        }
        // A long file in parts, one per reply (K-1365): a reply cut off at
        // MAX_REPLY_TOKENS arrives with its write_file contents lost, so a
        // file bigger than one reply could only ever be thrown away and
        // written again, round after round, until the money ran out.
        "append_file" => {
            let path = call.input["path"].as_str().unwrap_or_default();
            let contents = call.input["contents"].as_str().unwrap_or_default();
            if contents.is_empty() {
                return "refused: `contents` is empty; give the next part of the file".to_string();
            }
            match resolve_in_app(app_dir, path) {
                Err(why) => format!("refused: {why}"),
                Ok(target) => {
                    let before = match read_in_app(&target) {
                        Ok(text) => text,
                        Err(err) if err.kind() == std::io::ErrorKind::NotFound => String::new(),
                        Err(err) => return format!("could not read {path}: {err}"),
                    };
                    if let Some(parent) = target.parent() {
                        let _ = std::fs::create_dir_all(parent);
                    }
                    let next = before + contents;
                    match write_in_app(&target, &next) {
                        Ok(()) => {
                            crate::report_progress_note(&format!("writing {path}"));
                            let digest = {
                                use sha2::{Digest, Sha256};
                                let mut hasher = Sha256::new();
                                hasher.update(next.as_bytes());
                                format!("{:x}", hasher.finalize())
                            };
                            format!(
                                "appended to {path} ({} bytes now, {} lines, sha256:{})",
                                next.len(),
                                next.lines().count(),
                                &digest[..16]
                            )
                        }
                        Err(err) => format!("could not write {path}: {err}"),
                    }
                }
            }
        }
        "edit_file" => {
            let path = call.input["path"].as_str().unwrap_or_default();
            let find = call.input["find"].as_str().unwrap_or_default();
            let replace = call.input["replace"].as_str().unwrap_or_default();
            if find.is_empty() {
                return "refused: `find` is empty; give the exact text to replace".to_string();
            }
            match resolve_in_app(app_dir, path) {
                Err(why) => format!("refused: {why}"),
                Ok(target) => match read_in_app(&target) {
                    Err(err) => format!("could not read {path}: {err}"),
                    Ok(text) => {
                        let n = text.matches(find).count();
                        if n == 0 {
                            return format!("no match in {path}: `find` must be the exact text as it is in the file (read_file to see it)");
                        }
                        if n > 1 {
                            return format!("{n} matches in {path}: include more surrounding lines so `find` is unique");
                        }
                        let next = text.replacen(find, replace, 1);
                        match write_in_app(&target, &next) {
                            Ok(()) => {
                                crate::report_progress_note(&format!("editing {path}"));
                                let digest = {
                                    use sha2::{Digest, Sha256};
                                    let mut hasher = Sha256::new();
                                    hasher.update(next.as_bytes());
                                    format!("{:x}", hasher.finalize())
                                };
                                format!(
                                    "edited {path} ({} bytes now, sha256:{})",
                                    next.len(),
                                    &digest[..16]
                                )
                            }
                            Err(err) => format!("could not write {path}: {err}"),
                        }
                    }
                },
            }
        }
        "read_file" => {
            let path = call.input["path"].as_str().unwrap_or_default();
            match resolve_in_app(app_dir, path) {
                Err(why) => format!("refused: {why}"),
                Ok(target) => match read_in_app(&target) {
                    Ok(mut text) => {
                        if text.len() > MAX_READ_BYTES {
                            text.truncate(MAX_READ_BYTES);
                            text.push_str("\n... (truncated)");
                        }
                        text
                    }
                    Err(err) => format!("could not read {path}: {err}"),
                },
            }
        }
        "check_app" => {
            crate::report_progress_note("checking it builds");
            let mut check = std::process::Command::new(krate_bin);
            check.args(["check-app", "."]).current_dir(app_dir);
            // The check compiles and runs the app. The model's key is this
            // process's to use, not theirs (IC-1038).
            crate::without_secrets(&mut check);
            let out = check.output();
            match out {
                Ok(out) => {
                    let mut text = String::from_utf8_lossy(&out.stdout).to_string();
                    text.push_str(&String::from_utf8_lossy(&out.stderr));
                    // The tail carries the errors; the head is mostly banner.
                    if text.len() > MAX_READ_BYTES {
                        let cut = text.len() - MAX_READ_BYTES;
                        text = format!("... (earlier output trimmed)\n{}", &text[cut..]);
                    }
                    if out.status.success() {
                        format!("check-app PASSED\n{text}")
                    } else {
                        format!("check-app FAILED\n{text}")
                    }
                }
                Err(err) => format!("could not run check-app: {err}"),
            }
        }
        other => format!("unknown tool: {other}"),
    }
}

/// The tools, in the JSON shape each vendor expects.
fn tool_schema(vendor: ApiVendor) -> serde_json::Value {
    let tools = serde_json::json!([
        {
            "name": "write_file",
            "description": "Write a file inside the app directory, creating or replacing it. Use relative paths like src/lib.rs. One reply holds about 1,200 lines of Rust at most, and a reply that runs past that is cut off and its file lost: for a longer file, write the first part here and add each next part with append_file, one part per reply.",
            "input_schema": {
                "type": "object",
                "properties": {
                    "path": {"type": "string", "description": "Relative path inside the app, e.g. src/lib.rs"},
                    "contents": {"type": "string", "description": "The complete new contents of the file"}
                },
                "required": ["path", "contents"]
            }
        },
        {
            "name": "append_file",
            "description": "Add text to the end of a file inside the app directory (creating it if missing): the way to write a file too long for one reply, in parts, one part per reply. The reply says the file's size and line count so far.",
            "input_schema": {
                "type": "object",
                "properties": {
                    "path": {"type": "string", "description": "Relative path inside the app, e.g. src/lib.rs"},
                    "contents": {"type": "string", "description": "The next part of the file, exactly as it continues"}
                },
                "required": ["path", "contents"]
            }
        },
        {
            "name": "edit_file",
            "description": "Replace one exact snippet in a file inside the app directory. `find` must match exactly once; the reply says if it matched nowhere or more than once. Cheaper than rewriting the file: use it for every fix after the first write.",
            "input_schema": {
                "type": "object",
                "properties": {
                    "path": {"type": "string", "description": "Relative path inside the app, e.g. src/lib.rs"},
                    "find": {"type": "string", "description": "The exact text to replace, as it appears in the file"},
                    "replace": {"type": "string", "description": "What it becomes"}
                },
                "required": ["path", "find", "replace"]
            }
        },
        {
            "name": "read_file",
            "description": "Read a file inside the app directory.",
            "input_schema": {
                "type": "object",
                "properties": {
                    "path": {"type": "string", "description": "Relative path inside the app"}
                },
                "required": ["path"]
            }
        },
        {
            "name": "check_app",
            "description": "Build the app, check it imports only krate:* interfaces, run it, and confirm it paints a frame. This is the oracle: an app is finished when this passes. Call it after every change.",
            "input_schema": {"type": "object", "properties": {}}
        }
    ]);
    match vendor {
        ApiVendor::Anthropic => tools,
        // OpenAI calls the schema `parameters`. `strict` is said out loud:
        // left out, OpenAI tries to rewrite the schema into its strict form.
        ApiVendor::OpenAi => serde_json::Value::Array(
            tools
                .as_array()
                .unwrap()
                .iter()
                .map(|t| {
                    serde_json::json!({
                        "type": "function",
                        "name": t["name"],
                        "description": t["description"],
                        "parameters": t["input_schema"],
                        "strict": false,
                    })
                })
                .collect(),
        ),
    }
}

/// Ask the model one question and return its text. No tools, no loop.
///
/// `krate plan` needs this. It only ever knew how to drive a CLI provider,
/// so on a machine whose agent is an API vendor -- which is exactly the
/// build service, `KRATE_AGENT=anthropic` -- planning failed with "unknown
/// AI provider" while building worked. The browser's plan step was answering
/// from the failure path, not from the model.
///
/// Deliberately small: one call, one answer, no tool schema and no retry.
/// A plan is a sentence, and anything more here would be spend on a step
/// whose whole job is to cost almost nothing.
pub fn ask_once(vendor: ApiVendor, prompt: &str) -> Result<String> {
    let (key, _source) = api_key::load(vendor)
        .ok_or_else(|| anyhow::anyhow!("no {} API key is set", vendor.label()))?;
    let mut api = Api::new(vendor, key);
    let messages = vec![serde_json::json!({"role": "user", "content": prompt})];
    // A short answer and no tools: the plan never calls one, and the schema
    // alone is input paid for on every plan (K-862).
    let reply = api.call_with(&messages, "", PLAN_REPLY_TOKENS, false)?;
    let model = api.model;
    // Priced like a build, on the same `krate-spend:` line, so the build
    // service can hold planning to a daily ceiling and a person on their own
    // key can see what a plan cost. A reply with no usage block is still
    // announced -- at zero, with the model named -- and the service charges
    // an unpriced plan at its high guess rather than as free.
    let mut spend = Spend::default();
    spend.add(vendor, &reply);
    announce_spend_detailed(
        spend.dollars(&model),
        &model,
        1,
        spend.input,
        spend.output,
        spend.cache_write,
        spend.cache_read,
    );
    let (text, _calls, _stop) = parse_reply(vendor, &reply);
    Ok(text)
}

/// The request body for one call. Split out so a test can see exactly what
/// a plan sends without a network.
fn request_body(
    vendor: ApiVendor,
    model: &str,
    messages: &[serde_json::Value],
    system: &str,
    max_tokens: u64,
    with_tools: bool,
) -> serde_json::Value {
    match vendor {
        ApiVendor::Anthropic => {
            let mut body = serde_json::json!({
                "model": model,
                "max_tokens": max_tokens,
                "messages": cached_tail(messages),
            });
            // The authoring pack, marked cacheable.
            //
            // It is ~21,000 tokens and it is byte-identical on every
            // round of the fix-it loop, so without this it is bought at
            // full price eight or more times to build one app. Written
            // once on the first round and read at a tenth of the price
            // after that, which is close to half the cost of a build --
            // on any model, with nothing given up, because the bytes the
            // model sees do not change.
            //
            // This helps the FIRST person too, which is the part that is
            // easy to get wrong: the saving is within one build, not
            // across builds. Round 1 writes the cache and rounds 2..n
            // read it. Cross-build reuse would need another build inside
            // the five-minute window, which is not the common case and is
            // not what this is for.
            //
            // Left out when there is none: a plan has no system prompt,
            // and an empty text block is not something to send.
            if !system.is_empty() {
                body["system"] = serde_json::json!([{
                    "type": "text",
                    "text": system,
                    "cache_control": { "type": "ephemeral" }
                }]);
            }
            if with_tools {
                body["tools"] = tool_schema(vendor);
            }
            body
        }
        ApiVendor::OpenAi => {
            // The Responses API, not Chat Completions: from GPT-5.4 on, Chat
            // Completions refuses tools unless thinking is off, and the
            // default model refuses to have it off (K-1628).
            let mut body = serde_json::json!({
                "model": model,
                "input": messages,
                "max_output_tokens": reply_ceiling(vendor, model, max_tokens),
                // OpenAI keeps every response unless told not to. The whole
                // conversation is sent each round, so nothing needs keeping.
                "store": false,
            });
            if !system.is_empty() {
                body["instructions"] = serde_json::json!(system);
            }
            if openai_thinks(model) {
                // With nothing kept at OpenAI, the thinking behind a tool
                // call travels with the conversation, encrypted.
                body["include"] = serde_json::json!(["reasoning.encrypted_content"]);
                if !with_tools {
                    body["reasoning"] = serde_json::json!({ "effort": "low" });
                }
            }
            if with_tools {
                body["tools"] = tool_schema(vendor);
            }
            body
        }
    }
}

/// The conversation, with its tail marked cacheable.
///
/// The system prompt is cached (see `call_api`), and it was the only thing
/// that was: the MESSAGES are resent in full on every round, at full input
/// price, and they only grow. Every version of every file the model has
/// written stays in the transcript forever, so a 25 KB `lib.rs` rewritten
/// four times is 100 KB of dead source re-read on every later round. The
/// cost of that grows with the SQUARE of the round count, which is why a
/// build that needs twelve rounds costs so much more than twice one that
/// needs six.
///
/// Marking the last block of the last message makes everything before it a
/// cache prefix, read at a tenth of the price on the next round. The mark
/// moves forward each round, so each round caches what the one before it
/// added. Nothing is given up: the bytes the model sees do not change.
///
/// Only Anthropic has this; OpenAI caches automatically and takes no such
/// field, so its messages are passed through untouched by the caller.
fn cached_tail(messages: &[serde_json::Value]) -> Vec<serde_json::Value> {
    let mut out = messages.to_vec();
    let Some(last) = out.last_mut() else {
        return out;
    };
    // A string content block cannot carry cache_control, so it is widened
    // into the one-element array form the API also accepts. Both shapes are
    // pushed by the loop above, depending on which branch appended them.
    if let Some(text) = last["content"].as_str() {
        last["content"] = serde_json::json!([{
            "type": "text",
            "text": text,
            "cache_control": { "type": "ephemeral" }
        }]);
        return out;
    }
    if let Some(blocks) = last["content"].as_array_mut() {
        if let Some(block) = blocks.last_mut() {
            if block.is_object() {
                block["cache_control"] = serde_json::json!({ "type": "ephemeral" });
            }
        }
    }
    out
}

/// Why a call failed: the model is not there, which another model may fix, or
/// anything else, which is the answer.
enum CallError {
    NoSuchModel,
    Other(anyhow::Error),
}

/// A vendor's API, the key for it, and the model in use.
struct Api {
    vendor: ApiVendor,
    key: String,
    base: String,
    model: String,
    /// The person named the model, so it is theirs to change.
    named: bool,
}

impl Api {
    fn new(vendor: ApiVendor, key: String) -> Self {
        let base = match vendor {
            ApiVendor::Anthropic => "https://api.anthropic.com",
            ApiVendor::OpenAi => "https://api.openai.com",
        };
        // A debug build's tests talk to a server of their own on this
        // computer. A release build never reads this: a key goes to its
        // vendor and nowhere else.
        let base = std::env::var("KRATE_TEST_AI_URL")
            .ok()
            .filter(|url| cfg!(debug_assertions) && url.starts_with("http://127.0.0.1:"))
            .unwrap_or_else(|| base.to_string());
        Api {
            vendor,
            key,
            base,
            model: model_for(vendor),
            named: named_model(vendor).is_some(),
        }
    }

    /// One round trip as the build loop makes it: the full reply allowance
    /// and the tool schema.
    fn call(&mut self, messages: &[serde_json::Value], system: &str) -> Result<serde_json::Value> {
        self.call_with(messages, system, MAX_REPLY_TOKENS, true)
    }

    /// One round trip, with the reply allowance and tools chosen by the
    /// caller. When the vendor no longer has our default model, it is asked
    /// which models it has and the call goes to the nearest one, said out
    /// loud. A model the person named is never swapped for another.
    fn call_with(
        &mut self,
        messages: &[serde_json::Value],
        system: &str,
        max_tokens: u64,
        with_tools: bool,
    ) -> Result<serde_json::Value> {
        let mut refused = Vec::new();
        loop {
            let body = request_body(
                self.vendor,
                &self.model,
                messages,
                system,
                max_tokens,
                with_tools,
            );
            match self.post(&body) {
                Ok(reply) => return Ok(reply),
                Err(CallError::Other(err)) => return Err(err),
                Err(CallError::NoSuchModel) => {
                    refused.push(self.model.clone());
                    let other = self.best_model(&refused);
                    // A list can name models this key may not use, so three
                    // refusals is enough asking.
                    let Some(other) = other.clone().filter(|_| !self.named && refused.len() < 3)
                    else {
                        return Err(self.no_such_model(&refused[0], other.as_deref()));
                    };
                    let said = format!(
                        "{} no longer has {}, so this uses {other}",
                        self.vendor.label(),
                        self.model
                    );
                    if !crate::report_progress_note(&said) {
                        eprintln!("note: {said}");
                    }
                    if let Ok(mut moved) = MOVED_TO.lock() {
                        *moved = Some(other.clone());
                    }
                    self.model = other;
                }
            }
        }
    }

    /// What to say when the model is not there and we do not move on.
    fn no_such_model(&self, model: &str, other: Option<&str>) -> anyhow::Error {
        let (label, env) = (self.vendor.label(), model_env(self.vendor));
        let fix = match other {
            Some(other) if self.named => {
                format!("Set {env}={other}, or remove {env} and Krate picks one.")
            }
            Some(other) => format!("Set {env}={other} and try again."),
            None => format!(
                "Set {env} to a model your {label} account has and try again, or update Krate."
            ),
        };
        anyhow::anyhow!(
            "{label} does not serve the model `{model}` (it may have been retired). {fix}"
        )
    }

    /// The best model the vendor says it has, or `None` when it will not say.
    fn best_model(&self, refused: &[String]) -> Option<String> {
        let list = self
            .authorized(krate_http::get(&format!("{}/v1/models", self.base)))
            .timeout(std::time::Duration::from_secs(30));
        let list = match self.vendor {
            ApiVendor::Anthropic => list.query("limit", "1000"),
            ApiVendor::OpenAi => list,
        };
        let text = list.call().ok()?.into_string().ok()?;
        let list = serde_json::from_str(&text).ok()?;
        let today = crate::current_date_string();
        best_listed(self.vendor, &list, refused, &today)
    }

    fn authorized(&self, request: ureq::Request) -> ureq::Request {
        match self.vendor {
            ApiVendor::Anthropic => request
                .set("x-api-key", &self.key)
                .set("anthropic-version", "2023-06-01"),
            ApiVendor::OpenAi => request.set("Authorization", &format!("Bearer {}", self.key)),
        }
    }

    fn post(&self, body: &serde_json::Value) -> Result<serde_json::Value, CallError> {
        let vendor = self.vendor;
        let path = match vendor {
            ApiVendor::Anthropic => "v1/messages",
            ApiVendor::OpenAi => "v1/responses",
        };
        let request = self
            .authorized(krate_http::post(&format!("{}/{path}", self.base)))
            .set("Content-Type", "application/json");
        // ureq is built here without its json feature, so the body is
        // serialized and the reply parsed with serde_json directly.
        let payload = serde_json::to_string(body)
            .context("could not encode the request")
            .map_err(CallError::Other)?;
        let other = |message: String| Err(CallError::Other(anyhow::anyhow!(message)));
        match request.send_string(&payload) {
            Ok(response) => {
                let reply = response
                    .into_string()
                    .context("could not read the model's reply")
                    .and_then(|text| {
                        serde_json::from_str::<serde_json::Value>(&text)
                            .context("the model's reply was not JSON")
                    })
                    .map_err(CallError::Other)?;
                // OpenAI can answer 200 and say inside that it failed.
                if vendor == ApiVendor::OpenAi && reply["status"] == "failed" {
                    let why = reply["error"]["message"].as_str().unwrap_or("no detail");
                    return other(format!("{} returned an error: {why}", vendor.label()));
                }
                Ok(reply)
            }
            Err(ureq::Error::Status(code, response)) => {
                let detail = response
                    .into_string()
                    .unwrap_or_else(|_| "no detail".to_string());
                // Asked first: OpenAI answers 403 for a model a key may not
                // use, and "rejected the API key" would send the person to
                // the wrong place. The old default here was retired on
                // 2026-06-15 and every run died with an unexplained JSON
                // blob (IC-762), so a missing model is its own answer.
                let model = body["model"].as_str().unwrap_or_default();
                if looks_like_unknown_model(code, &detail, model) {
                    return Err(CallError::NoSuchModel);
                }
                // 401 is nearly always a bad or expired key, and saying so
                // beats handing back a raw API error body.
                if code == 401 || code == 403 {
                    return other(format!(
                        "{} rejected the API key. Check it in Settings, or set {}.",
                        vendor.label(),
                        vendor.env_var()
                    ));
                }
                if code == 429 {
                    return other(format!(
                        "{} is rate limiting this key right now.",
                        vendor.label()
                    ));
                }
                other(format!("{} returned {code}: {detail}", vendor.label()))
            }
            Err(err) => other(format!("could not reach {}: {err}", vendor.label())),
        }
    }
}

/// Pull the assistant's text and tool calls out of a vendor's reply shape.
fn parse_reply(vendor: ApiVendor, reply: &serde_json::Value) -> (String, Vec<ToolCall>, String) {
    let mut text = String::new();
    let mut calls = Vec::new();
    let stop;
    match vendor {
        ApiVendor::Anthropic => {
            stop = reply["stop_reason"].as_str().unwrap_or("").to_string();
            if let Some(blocks) = reply["content"].as_array() {
                for block in blocks {
                    match block["type"].as_str() {
                        Some("text") => text.push_str(block["text"].as_str().unwrap_or("")),
                        Some("tool_use") => calls.push(ToolCall {
                            id: block["id"].as_str().unwrap_or("").to_string(),
                            name: block["name"].as_str().unwrap_or("").to_string(),
                            input: block["input"].clone(),
                        }),
                        _ => {}
                    }
                }
            }
        }
        ApiVendor::OpenAi => {
            // A reply cut off at the ceiling says so in `incomplete_details`.
            // Given the name Anthropic uses, so the loop handles one word.
            stop = match reply["incomplete_details"]["reason"].as_str() {
                Some("max_output_tokens") => "max_tokens".to_string(),
                Some(other) => other.to_string(),
                None => reply["status"].as_str().unwrap_or("").to_string(),
            };
            for item in reply["output"].as_array().into_iter().flatten() {
                match item["type"].as_str() {
                    Some("message") => {
                        for part in item["content"].as_array().into_iter().flatten() {
                            let said = part["text"].as_str().or(part["refusal"].as_str());
                            text.push_str(said.unwrap_or(""));
                        }
                    }
                    Some("function_call") => {
                        // OpenAI sends arguments as a JSON *string*.
                        let raw = item["arguments"].as_str().unwrap_or("{}");
                        calls.push(ToolCall {
                            id: item["call_id"].as_str().unwrap_or("").to_string(),
                            name: item["name"].as_str().unwrap_or("").to_string(),
                            input: serde_json::from_str(raw).unwrap_or(serde_json::json!({})),
                        });
                    }
                    _ => {}
                }
            }
        }
    }
    (text, calls, stop)
}

/// Author an app by talking to a model API.
///
/// Mirrors `run_provider_author`: same app directory, same request, same
/// authoring prompt. Returns the process exit code the caller expects.
pub fn run(vendor: ApiVendor, app_dir: &str, request: &str) -> Result<u8> {
    let (key, source) = api_key::load(vendor).ok_or_else(|| {
        anyhow::anyhow!(
            "no {} API key. Add one in Studio's settings, or set {}.",
            vendor.label(),
            vendor.env_var()
        )
    })?;
    let api = Api::new(vendor, key);
    crate::report_progress_note(&format!("using {} ({})", api.model, source.describe()));

    let krate_bin = std::env::current_exe()
        .ok()
        .map(|p| p.to_string_lossy().into_owned())
        .unwrap_or_else(|| "krate".to_string());
    author_with(api, &krate_bin, app_dir, request)
}

/// The loop itself, with the API and the `krate` that checks the app given.
fn author_with(mut api: Api, krate_bin: &str, app_dir: &str, request: &str) -> Result<u8> {
    let vendor = api.vendor;
    let app_path = PathBuf::from(app_dir);

    // The same authoring prompt every CLI provider gets, so an app built
    // through the API is built to the same instructions as one built through
    // claude or codex. Inlined, because this path has no file-reading agent
    // to go and fetch the pack itself.
    let system = crate::claude_author_prompt_with(app_dir, request, krate_bin, true);

    let mut messages: Vec<serde_json::Value> = vec![serde_json::json!({
        "role": "user",
        "content": format!(
            "Build this app: {request}\n\nWrite the code with write_file, then call \
             check_app. Keep fixing what check_app reports until it passes. \
             When it passes, reply with the single word DONE.\n\n\
             Two habits that make this fast: (1) after the first write, fix \
             with edit_file -- the smallest unique snippet and its replacement \
             -- and rewrite a whole file only when most of it changes; (2) put \
             the write or edit AND check_app in the same reply, so each fix \
             costs one round, not two."
        )
    })];

    let budget = budget_usd();
    let mut spend = Spend::default();

    for round in 0..MAX_ROUNDS {
        // Reserve the worst the next call could cost BEFORE making it
        // (IC-636). The after-the-call check below is still the accounting of
        // record; this stops a call whose worst case cannot fit the budget
        // from starting at all -- a long conversation resent uncached is
        // dollars of input alone, and "overshoot by one round" stops being an
        // honest reading when one round is that round.
        let request_bytes = serde_json::to_string(&messages)
            .map(|body| body.len())
            .unwrap_or(0)
            + system.len();
        let worst = spend.worst_next_call(
            &api.model,
            request_bytes,
            reply_ceiling(vendor, &api.model, MAX_REPLY_TOKENS),
        );
        let so_far = spend.dollars(&api.model);
        if so_far + worst > budget {
            anyhow::bail!(
                "the next round could cost up to ${worst:.2} on top of the \
                 ${so_far:.2} already spent, which would pass the ${budget:.2} \
                 ceiling -- stopping before spending it. The request likely \
                 needs to be smaller or clearer.",
            );
        }

        let reply = api.call(&messages, &system)?;
        let model = api.model.clone();
        if !spend.add(vendor, &reply) {
            // A reply with no usage numbers cannot be priced, and pricing is
            // the only guard on the money. Stop before the next call rather
            // than count it as free (IC-764).
            anyhow::bail!(
                "{} returned a reply without usage counts, so this run can no \
                 longer be priced. Stopping before another call is made; \
                 ${:.2} was spent up to this point.",
                vendor.label(),
                spend.dollars(&model)
            );
        }

        // The running cost after every paid round, on the same line the end
        // of the run prints. The build service keeps the LAST such line, so
        // a run that is cut off (a stopped machine, a timeout, a kill) still
        // says what it spent instead of nothing: on 2026-10-06 three web
        // builds were killed mid-run and their cost appeared nowhere.
        announce_spend_detailed(
            spend.dollars(&model),
            &model,
            round + 1,
            spend.input,
            spend.output,
            spend.cache_write,
            spend.cache_read,
        );

        // Checked after the call that was already paid for as well: the
        // ceiling is about not STARTING more work once the build has clearly
        // stopped converging, and the round just spent must be admitted.
        let so_far = spend.dollars(&model);
        if so_far >= budget {
            announce_spend_detailed(
                so_far,
                &model,
                round + 1,
                spend.input,
                spend.output,
                spend.cache_write,
                spend.cache_read,
            );
            anyhow::bail!(
                "this app has taken more work than we allow for one build \
                 (${so_far:.2} of a ${budget:.2} ceiling, {n} rounds). It is \
                 usually a sign the request needs to be smaller or clearer. \
                 Nothing further was spent.",
                n = round + 1
            );
        }

        let (text, calls, stop) = parse_reply(vendor, &reply);

        if !text.trim().is_empty() {
            let first = text.trim().lines().next().unwrap_or("").to_string();
            if !first.is_empty() {
                crate::report_progress_note(&first);
            }
        }

        if calls.is_empty() {
            // No tools asked for: the model thinks it is finished. Trust
            // check-app rather than the model's word.
            let verdict = run_tool(
                &app_path,
                krate_bin,
                &ToolCall {
                    id: String::new(),
                    name: "check_app".to_string(),
                    input: serde_json::json!({}),
                },
            );
            if verdict.starts_with("check-app PASSED") {
                announce_spend_detailed(
                    spend.dollars(&model),
                    &model,
                    round + 1,
                    spend.input,
                    spend.output,
                    spend.cache_write,
                    spend.cache_read,
                );
                return Ok(0);
            }
            if round + 1 >= MAX_ROUNDS {
                anyhow::bail!("the model stopped before the app passed check-app");
            }
            match vendor {
                ApiVendor::Anthropic => {
                    messages.push(serde_json::json!({"role": "assistant", "content": text}));
                }
                ApiVendor::OpenAi => {
                    messages.extend(reply["output"].as_array().cloned().unwrap_or_default());
                }
            }
            messages.push(serde_json::json!({
                "role": "user",
                "content": format!("Not finished. {verdict}\n\nKeep going."),
            }));
            continue;
        }

        // Record what the model said, in the shape that vendor expects back.
        match vendor {
            ApiVendor::Anthropic => {
                messages.push(serde_json::json!({
                    "role": "assistant",
                    "content": reply["content"].clone(),
                }));
            }
            ApiVendor::OpenAi => {
                // Every item as it came, the thinking included: OpenAI
                // wants the thinking behind a tool call back with its result.
                messages.extend(reply["output"].as_array().cloned().unwrap_or_default());
            }
        }

        let mut results = Vec::new();
        let mut events = Vec::new();
        for call in &calls {
            let output = run_tool(&app_path, krate_bin, call);
            events.push((
                call.name.clone(),
                call.name == "check_app" && output.starts_with("check-app PASSED"),
            ));
            results.push((call.id.clone(), output));
        }

        // A pass only counts if nothing wrote after it (IC-767). The model
        // may batch its tool calls in any order it likes, and a reply of
        // [check_app, write_file] used to run the check, see it pass, run
        // the write -- mutating the tree the check had approved -- and
        // return success on code no check ever saw. Whether that ordering is
        // confusion or intent, the answer is the same: the verdict belongs
        // to the bytes on disk, and a later write takes it back.
        if batch_ends_verified(&events) {
            announce_spend_detailed(
                spend.dollars(&model),
                &model,
                round + 1,
                spend.input,
                spend.output,
                spend.cache_write,
                spend.cache_read,
            );
            return Ok(0);
        }

        match vendor {
            ApiVendor::Anthropic => {
                let blocks: Vec<serde_json::Value> = results
                    .iter()
                    .map(|(id, out)| {
                        serde_json::json!({
                            "type": "tool_result",
                            "tool_use_id": id,
                            "content": out,
                        })
                    })
                    .collect();
                messages.push(serde_json::json!({"role": "user", "content": blocks}));
            }
            ApiVendor::OpenAi => {
                for (id, out) in &results {
                    messages.push(serde_json::json!({
                        "type": "function_call_output",
                        "call_id": id,
                        "output": out,
                    }));
                }
            }
        }

        // A reply that ran out of room is not a reply.
        //
        // `stop_reason: "max_tokens"` means the model was cut off mid
        // sentence, and when that happens inside a `write_file` the tool
        // call still arrives, with `contents` truncated. It gets written to
        // disk looking like a real file, fails to compile, and the next
        // round is spent discovering that -- with no sign anywhere that the
        // cause was a ceiling rather than the model's own mistake. This was
        // being discarded (`let _ = stop`), so it had never once been seen.
        if stop == "max_tokens" {
            messages.push(serde_json::json!({
                "role": "user",
                "content": "Your last reply hit the length limit and was cut \
                            off, so the file you were writing in it is \
                            incomplete or missing. Write it again in parts: \
                            write_file with the first part (well under 1,200 \
                            lines), then append_file with each next part, one \
                            part per reply.",
            }));
            eprintln!(
                "  (!) the model hit its length limit; asking it to write that file again, shorter"
            );
        }
        let _ = std::io::stdout().flush();
    }

    anyhow::bail!("the app did not pass check-app within {MAX_ROUNDS} rounds")
}

#[cfg(test)]
mod tests {
    #[test]
    fn edit_file_replaces_one_exact_snippet_and_refuses_ambiguity() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(dir.path().join("src")).unwrap();
        std::fs::write(
            dir.path().join("src/lib.rs"),
            "fn a() {}\nfn b() {}\nfn a2() {}\n",
        )
        .unwrap();
        let call = |find: &str, replace: &str| super::ToolCall {
            id: String::new(),
            name: "edit_file".to_string(),
            input: serde_json::json!({ "path": "src/lib.rs", "find": find, "replace": replace }),
        };
        let out = super::run_tool(dir.path(), "krate", &call("fn b() {}", "fn b() { 1 }"));
        assert!(out.starts_with("edited src/lib.rs"), "{out}");
        assert_eq!(
            std::fs::read_to_string(dir.path().join("src/lib.rs")).unwrap(),
            "fn a() {}\nfn b() { 1 }\nfn a2() {}\n"
        );
        let out = super::run_tool(dir.path(), "krate", &call("fn a", "fn z"));
        assert!(out.starts_with("2 matches"), "{out}");
        let out = super::run_tool(dir.path(), "krate", &call("fn q() {}", "x"));
        assert!(out.starts_with("no match"), "{out}");
        let out = super::run_tool(dir.path(), "krate", &call("", "x"));
        assert!(out.starts_with("refused"), "{out}");
        assert!(super::run_tool(dir.path(), "krate", &call("fn z", "y")).starts_with("no match"));
    }

    /// K-1365: a file too long for one reply goes in parts, and the parts
    /// join exactly; an empty part and a path outside the app are refused.
    #[test]
    fn append_file_writes_a_long_file_in_parts() {
        let dir = tempfile::tempdir().unwrap();
        let call = |name: &str, path: &str, contents: &str| super::ToolCall {
            id: String::new(),
            name: name.to_string(),
            input: serde_json::json!({ "path": path, "contents": contents }),
        };
        let out = super::run_tool(
            dir.path(),
            "krate",
            &call("append_file", "src/lib.rs", "fn a() {}\n"),
        );
        assert!(out.starts_with("appended to src/lib.rs"), "{out}");
        let out = super::run_tool(
            dir.path(),
            "krate",
            &call("append_file", "src/lib.rs", "fn b() {}\n"),
        );
        assert!(out.contains("2 lines"), "{out}");
        assert_eq!(
            std::fs::read_to_string(dir.path().join("src/lib.rs")).unwrap(),
            "fn a() {}\nfn b() {}\n"
        );
        let out = super::run_tool(
            dir.path(),
            "krate",
            &call("write_file", "src/lib.rs", "fn c() {}\n"),
        );
        assert!(out.starts_with("wrote src/lib.rs"), "{out}");
        let out = super::run_tool(
            dir.path(),
            "krate",
            &call("append_file", "src/lib.rs", "fn d() {}\n"),
        );
        assert!(out.starts_with("appended"), "{out}");
        assert_eq!(
            std::fs::read_to_string(dir.path().join("src/lib.rs")).unwrap(),
            "fn c() {}\nfn d() {}\n"
        );
        let out = super::run_tool(dir.path(), "krate", &call("append_file", "src/lib.rs", ""));
        assert!(out.starts_with("refused"), "{out}");
        let out = super::run_tool(
            dir.path(),
            "krate",
            &call("append_file", "../escape.rs", "x"),
        );
        assert!(out.starts_with("refused"), "{out}");
        assert!(!dir.path().parent().unwrap().join("escape.rs").exists());
        // The model is told the tool exists, for both vendors.
        for vendor in [ApiVendor::Anthropic, ApiVendor::OpenAi] {
            assert!(
                tool_schema(vendor).to_string().contains("append_file"),
                "{vendor:?}"
            );
        }
    }

    use super::*;

    /// K-862: a plan asks for a short answer and sends no tool schema; the
    /// build loop keeps its full allowance and its tools.
    #[test]
    fn a_plan_asks_for_a_short_answer_and_sends_no_tools() {
        let messages = vec![serde_json::json!({"role": "user", "content": "a timer"})];
        for vendor in [ApiVendor::Anthropic, ApiVendor::OpenAi] {
            let plan = request_body(vendor, "m", &messages, "", PLAN_REPLY_TOKENS, false);
            assert!(
                plan.get("tools").is_none(),
                "{vendor:?}: no tools on a plan"
            );
            let cap = plan
                .get("max_tokens")
                .or_else(|| plan.get("max_output_tokens"))
                .and_then(|v| v.as_u64());
            assert_eq!(cap, Some(PLAN_REPLY_TOKENS), "{vendor:?}: capped");
            assert!(
                plan.get("system").is_none(),
                "{vendor:?}: no empty system block"
            );

            let build = request_body(vendor, "m", &messages, "pack", MAX_REPLY_TOKENS, true);
            assert!(
                build.get("tools").is_some(),
                "{vendor:?}: the build keeps its tools"
            );
        }
        const {
            assert!(
                PLAN_REPLY_TOKENS * 8 <= MAX_REPLY_TOKENS,
                "a plan is a small fraction of a round"
            )
        };
    }

    /// The containment check is the whole sandbox for this provider, since
    /// it has no general command tool. A model that asks for `../` or an
    /// absolute path must be refused rather than trusted.
    #[test]
    fn paths_outside_the_app_are_refused() {
        let dir = std::env::temp_dir().join("krate-api-author-test");
        let _ = std::fs::create_dir_all(&dir);
        assert!(resolve_in_app(&dir, "../escape.rs").is_err());
        assert!(resolve_in_app(&dir, "src/../../escape.rs").is_err());
        assert!(resolve_in_app(&dir, "/etc/passwd").is_err());
        assert!(resolve_in_app(&dir, "src/lib.rs").is_ok());
        assert!(resolve_in_app(&dir, "./src/app.rs").is_ok());
    }

    /// A symlink inside the app must not carry a read or a write outside it
    /// (IC-768). The model cannot make a symlink through write_file, but
    /// check_app runs a full cargo build in the app directory, and anything
    /// that build executes can drop one -- after which the lexical check
    /// passes and the escape is one ordinary tool call away.
    #[cfg(unix)]
    #[test]
    fn a_symlink_inside_the_app_cannot_reach_outside_it() {
        let outside = tempfile::tempdir().expect("outside");
        let secret = outside.path().join("secret.txt");
        std::fs::write(&secret, "the host's file").expect("seed");

        let app = tempfile::tempdir().expect("app");
        std::os::unix::fs::symlink(&secret, app.path().join("link.rs")).expect("file link");
        std::os::unix::fs::symlink(outside.path(), app.path().join("dir")).expect("dir link");

        let read = run_tool(
            app.path(),
            "krate-not-used",
            &ToolCall {
                id: "t1".into(),
                name: "read_file".into(),
                input: serde_json::json!({"path": "link.rs"}),
            },
        );
        assert!(
            !read.contains("the host's file"),
            "read_file followed a symlink out of the app: {read}"
        );

        let write = run_tool(
            app.path(),
            "krate-not-used",
            &ToolCall {
                id: "t2".into(),
                name: "write_file".into(),
                input: serde_json::json!({"path": "link.rs", "contents": "overwritten"}),
            },
        );
        assert_eq!(
            std::fs::read_to_string(&secret).expect("outside file"),
            "the host's file",
            "write_file reached through a symlink and changed a file outside the app: {write}"
        );

        // And through a symlinked directory: the final component is an
        // ordinary name, the escape is in the middle.
        let via_dir = run_tool(
            app.path(),
            "krate-not-used",
            &ToolCall {
                id: "t3".into(),
                name: "write_file".into(),
                input: serde_json::json!({"path": "dir/planted.txt", "contents": "outside"}),
            },
        );
        assert!(
            !outside.path().join("planted.txt").exists(),
            "write_file planted a file outside the app through a linked directory: {via_dir}"
        );
    }

    /// The transcript is cached, not just the pack.
    ///
    /// The system prompt carried the only `cache_control` in the codebase,
    /// so the messages -- which are resent in full every round and only
    /// grow -- were re-read at full price each time. That term grows with
    /// the square of the round count and is what actually makes a long
    /// build expensive.
    ///
    /// Both content shapes must be handled: the loop pushes a plain string
    /// for its own nudges and an array of blocks for a model reply, and a
    /// string cannot carry `cache_control` at all.
    #[test]
    fn the_conversation_tail_is_marked_cacheable() {
        // Array-of-blocks content: the mark goes on the last block.
        let blocks = vec![
            serde_json::json!({"role": "user", "content": "make a thing"}),
            serde_json::json!({"role": "assistant", "content": [
                {"type": "text", "text": "here"},
                {"type": "tool_use", "id": "t1", "name": "write_file", "input": {}}
            ]}),
        ];
        let out = cached_tail(&blocks);
        assert_eq!(out.len(), blocks.len(), "nothing is added or dropped");
        assert_eq!(
            out[1]["content"][1]["cache_control"]["type"], "ephemeral",
            "the last block of the last message is the breakpoint"
        );
        assert!(
            out[0]["content"].as_str().is_some(),
            "earlier messages are left exactly as they were"
        );
        assert!(
            out[1]["content"][0].get("cache_control").is_none(),
            "only ONE breakpoint is set, not one per block"
        );

        // String content: widened into a block so it can carry the mark.
        let plain = vec![serde_json::json!({"role": "user", "content": "keep going"})];
        let out = cached_tail(&plain);
        assert_eq!(out[0]["content"][0]["type"], "text");
        assert_eq!(out[0]["content"][0]["text"], "keep going");
        assert_eq!(out[0]["content"][0]["cache_control"]["type"], "ephemeral");

        // An empty conversation must not panic.
        assert!(cached_tail(&[]).is_empty());

        // And the request must actually USE it. A correct helper that
        // nothing calls saves nothing, and the tests above would still be
        // green. Scoped to the Anthropic arm's body, because OpenAI caches
        // on its own and passes its messages straight through.
        // The request is built in request_body since K-862 gave the plan
        // its own shape; scope to that function's Anthropic arm.
        let src = include_str!("api_author.rs");
        let builder = src
            .split("fn request_body(")
            .nth(1)
            .expect("request_body is there");
        let anthropic = builder
            .split("ApiVendor::Anthropic => {")
            .nth(1)
            .expect("the Anthropic request arm is there");
        let body = &anthropic[..anthropic
            .find("ApiVendor::OpenAi")
            .unwrap_or(anthropic.len())];
        assert!(
            body.contains("\"messages\": cached_tail(messages)"),
            "the Anthropic request must send the cache-marked conversation"
        );
    }

    /// A write lands whole or not at all, leaves no staging litter, and the
    /// reply records the digest of what was written -- so the transcript says
    /// what went into the file, not just how big it was (IC-768, test 1628's
    /// shape: interruption can leave the old file or the complete new one,
    /// never a torn half, because the bytes travel via a renamed sibling).
    #[test]
    fn a_write_is_atomic_recorded_and_leaves_no_litter() {
        let app = tempfile::tempdir().expect("app");
        let reply = run_tool(
            app.path(),
            "krate-not-used",
            &ToolCall {
                id: "t1".into(),
                name: "write_file".into(),
                input: serde_json::json!({"path": "src/lib.rs", "contents": "fn main() {}"}),
            },
        );
        assert!(
            reply.contains("sha256:"),
            "the reply must carry a digest: {reply}"
        );
        assert_eq!(
            std::fs::read_to_string(app.path().join("src/lib.rs")).expect("written"),
            "fn main() {}"
        );
        let litter: Vec<_> = std::fs::read_dir(app.path().join("src"))
            .expect("list")
            .filter_map(|e| e.ok())
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .filter(|name| name.ends_with(".tmp"))
            .collect();
        assert!(litter.is_empty(), "staging litter left behind: {litter:?}");
    }

    /// Test 1611's shape: the defaults come from the reviewed catalog, and
    /// every default has its own row in the price table -- an unknown-model
    /// fallback price on the default itself would mean the budget ceiling is
    /// enforced against guessed numbers on every ordinary run.
    #[test]
    fn the_default_models_are_current_and_priced() {
        // The retired default this replaces. If it ever comes back, the exact
        // failure IC-762 records comes back with it: months of raw 404s.
        for (_, model, validated) in MODEL_DEFAULTS {
            assert_ne!(
                *model, "claude-sonnet-4-20250514",
                "the retired default returned"
            );
            assert!(
                validated.starts_with("validated 20"),
                "{model} has no validation date -- nobody can tell how stale it is"
            );
        }
        assert_eq!(default_model(ApiVendor::Anthropic), "claude-opus-5");
        // OpenAI switches gpt-4o off on 2027-01-14 (K-1628).
        assert_eq!(default_model(ApiVendor::OpenAi), "gpt-6.2-sol");
        let (rates, known) = prices(default_model(ApiVendor::OpenAi));
        assert!(known, "OpenAI's default has its own rate-card row");
        assert_eq!(rates, (2.00, 10.00, 2.50, 0.10));
        // The default is priced from its own rate-card row, not through the
        // unknown-model fallback: a default whose price is a guess would mean
        // the budget ceiling runs on guessed numbers for every ordinary run.
        let (rates, known) = prices(default_model(ApiVendor::Anthropic));
        assert!(known, "the default model must have its own rate-card row");
        assert_eq!(rates, (5.00, 25.00, 6.25, 0.50));
    }

    /// Test 1612's shape: a simulated retirement is told apart from other API
    /// failures, in both spellings the vendors use, and ordinary errors are
    /// not misread as one.
    #[test]
    fn a_retired_model_is_recognised_not_guessed_at() {
        assert!(looks_like_unknown_model(
            404,
            "not_found_error",
            "claude-opus-5"
        ));
        assert!(looks_like_unknown_model(
            400,
            r#"{"error":{"message":"model: claude-opus-5 is not a valid model"}}"#,
            "claude-opus-5"
        ));
        // OpenAI's own words for it, and its 403 for a key without access.
        assert!(looks_like_unknown_model(
            403,
            r#"{"error":{"code":"model_not_found","message":"no access"}}"#,
            "gpt-6.2-sol"
        ));
        assert!(!looks_like_unknown_model(403, "bad key", "gpt-6.2-sol"));
        // A 400 that names the model but blames a setting is ours to see.
        assert!(!looks_like_unknown_model(
            400,
            "Function tools with reasoning_effort are not supported for gpt-6.2-sol in \
             /v1/chat/completions.",
            "gpt-6.2-sol"
        ));
        // A 400 about something else entirely is not a retirement.
        assert!(!looks_like_unknown_model(
            400,
            r#"{"error":{"message":"max_tokens is too large"}}"#,
            "claude-opus-5"
        ));
        assert!(!looks_like_unknown_model(
            500,
            "server error",
            "claude-opus-5"
        ));
    }

    /// Test 1630's shape: a reply that batches a passing check with a later
    /// write cannot conclude the run (IC-767). Whether the ordering is model
    /// confusion or intent, a verdict about a tree that a later write
    /// replaced is not a verdict about the app.
    #[test]
    fn a_pass_followed_by_a_write_does_not_conclude_the_run() {
        let ev = |name: &str, pass: bool| (name.to_string(), pass);

        // The attack/confusion shape: check passes, then a write lands.
        assert!(!batch_ends_verified(&[
            ev("check_app", true),
            ev("write_file", false)
        ]));
        // Write first, then the check: the check saw the final tree.
        assert!(batch_ends_verified(&[
            ev("write_file", false),
            ev("check_app", true)
        ]));
        // A pass with a later read is fine -- reads mutate nothing.
        assert!(batch_ends_verified(&[
            ev("check_app", true),
            ev("read_file", false)
        ]));
        // Pass, write, pass again: the second check re-verified the tree.
        assert!(batch_ends_verified(&[
            ev("check_app", true),
            ev("write_file", false),
            ev("check_app", true),
        ]));
        // A failing check concludes nothing, and neither does no check.
        assert!(!batch_ends_verified(&[ev("check_app", false)]));
        assert!(!batch_ends_verified(&[ev("write_file", false)]));
        assert!(!batch_ends_verified(&[]));
    }

    /// K-1628: the request for OpenAI's default model holds only what its
    /// documentation says that model takes, and the ceiling has room for the
    /// thinking that counts against it. An older model is not sent the
    /// settings it refuses.
    #[test]
    fn openai_is_sent_what_the_model_takes() {
        let messages = vec![serde_json::json!({"role": "user", "content": "a timer"})];
        let model = default_model(ApiVendor::OpenAi);
        let build = request_body(
            ApiVendor::OpenAi,
            model,
            &messages,
            "pack",
            MAX_REPLY_TOKENS,
            true,
        );
        assert_eq!(build["instructions"], "pack");
        assert_eq!(build["store"], false, "OpenAI keeps nothing");
        assert!(build["max_output_tokens"].as_u64().unwrap() >= 25_000);
        assert_eq!(build["include"][0], "reasoning.encrypted_content");
        for old in [
            "messages",
            "max_tokens",
            "max_completion_tokens",
            "temperature",
        ] {
            assert!(build.get(old).is_none(), "{old} is not for this model");
        }
        let plan = request_body(
            ApiVendor::OpenAi,
            model,
            &messages,
            "",
            PLAN_REPLY_TOKENS,
            false,
        );
        assert_eq!(plan["reasoning"]["effort"], "low");
        assert!(plan["max_output_tokens"].as_u64().unwrap() > PLAN_REPLY_TOKENS);

        let older = request_body(
            ApiVendor::OpenAi,
            "gpt-4o",
            &messages,
            "",
            PLAN_REPLY_TOKENS,
            false,
        );
        assert!(older.get("reasoning").is_none() && older.get("include").is_none());
        assert_eq!(older["max_output_tokens"], PLAN_REPLY_TOKENS);
        for (name, thinks) in [
            ("gpt-5.4", true),
            ("gpt-6-luna", true),
            ("o4-mini", true),
            ("gpt-4.1-mini", false),
            ("omni", false),
        ] {
            assert_eq!(openai_thinks(name), thinks, "{name}");
        }
    }

    /// K-1628: from a vendor's own list, the newest model of the kind that
    /// suits writing an app -- never one that does something else, one past
    /// its last day, or one that already said no.
    #[test]
    fn the_best_listed_model_is_one_that_writes_apps() {
        let list = serde_json::json!({"data": [
            {"id": "gpt-realtime-2.1", "shutdown_date": null},
            {"id": "gpt-6.3-astra", "shutdown_date": null},
            {"id": "gpt-5.6-sol", "shutdown_date": null},
            {"id": "gpt-6.4-sol", "shutdown_date": "2028-03-01"},
            {"id": "gpt-6.10-terra", "shutdown_date": null},
            {"id": "gpt-7-sol", "shutdown_date": "2028-01-31"},
            {"id": "gpt-6-luna"},
            {"id": "text-embedding-3-large"}
        ]});
        let best = |refused: &[&str]| {
            let refused: Vec<String> = refused.iter().map(|r| r.to_string()).collect();
            best_listed(ApiVendor::OpenAi, &list, &refused, "2028-02-01")
        };
        assert_eq!(best(&[]).as_deref(), Some("gpt-6.4-sol"));
        assert_eq!(best(&["gpt-6.4-sol"]).as_deref(), Some("gpt-5.6-sol"));
        assert_eq!(
            best(&["gpt-6.4-sol", "gpt-5.6-sol"]).as_deref(),
            Some("gpt-6.10-terra")
        );
        let claude = serde_json::json!({"data": [
            {"id": "claude-haiku-5-5"}, {"id": "claude-opus-4-5-20251101"},
            {"id": "claude-opus-5-5"}, {"id": "claude-opus-5"}, {"id": "claude-sonnet-5-6"}
        ]});
        assert_eq!(
            best_listed(ApiVendor::Anthropic, &claude, &[], "2028-02-01").as_deref(),
            Some("claude-opus-5-5")
        );
        let none = serde_json::json!({"data": [{"id": "whisper-1"}]});
        assert_eq!(
            best_listed(ApiVendor::OpenAi, &none, &[], "2028-02-01"),
            None
        );
    }

    /// The word a moved build leaves is a model's name or nothing, is read
    /// once, and is not read through a link.
    #[test]
    fn only_a_models_name_is_taken_from_the_apps_folder() {
        let dir = tempfile::tempdir().unwrap();
        let note = dir.path().join(MOVED_FILE);
        std::fs::write(&note, "gpt-6.1-terra").unwrap();
        assert_eq!(moved_model_in(dir.path()).as_deref(), Some("gpt-6.1-terra"));
        assert!(!note.exists());
        assert_eq!(moved_model_in(dir.path()), None);
        std::fs::write(&note, "sk-something-private").unwrap();
        assert_eq!(moved_model_in(dir.path()), None);
        #[cfg(unix)]
        {
            let real = dir.path().join("elsewhere");
            std::fs::write(&real, "gpt-6.1-terra").unwrap();
            std::os::unix::fs::symlink(&real, &note).unwrap();
            assert_eq!(moved_model_in(dir.path()), None);
        }
    }

    /// OpenAI's input count includes the cached tokens, which cost a
    /// twentieth: each token is counted once, at its own rate. A reply cut
    /// off at the ceiling is read as one.
    #[test]
    fn openai_usage_and_a_cut_off_reply_are_read() {
        let reply = serde_json::json!({
            "status": "incomplete",
            "incomplete_details": {"reason": "max_output_tokens"},
            "output": [{"type": "message", "role": "assistant",
                "content": [{"type": "output_text", "text": "I was"}]}],
            "usage": {
                "input_tokens": 12_000, "output_tokens": 1_000,
                "input_tokens_details": {"cached_tokens": 4_000, "cache_write_tokens": 7_000}
            }
        });
        let mut spend = Spend::default();
        assert!(spend.add(ApiVendor::OpenAi, &reply));
        // 1,000 x $2 + 4,000 x $0.10 + 7,000 x $2.50 + 1,000 x $10, per million.
        assert!((spend.dollars("gpt-6.2-sol") - 0.0299).abs() < 1e-9);
        let (text, _, stop) = parse_reply(ApiVendor::OpenAi, &reply);
        assert_eq!((text.as_str(), stop.as_str()), ("I was", "max_tokens"));
    }

    /// Each vendor wants a different tool envelope; sending Anthropic's
    /// shape to OpenAI is a 400 that reads as "the model refused".
    #[test]
    fn each_vendor_gets_its_own_tool_shape() {
        let anthropic = tool_schema(ApiVendor::Anthropic);
        assert_eq!(anthropic[0]["name"], "write_file");
        assert!(anthropic[0]["input_schema"].is_object());

        let openai = tool_schema(ApiVendor::OpenAi);
        assert_eq!(openai[0]["type"], "function");
        assert_eq!(openai[0]["name"], "write_file");
        assert!(openai[0]["parameters"].is_object());
    }

    /// An OpenAI tool call carries its arguments as a JSON string, and a
    /// parser that assumes an object silently gets empty input for every
    /// call: the model appears to write empty files.
    #[test]
    fn openai_tool_arguments_arrive_as_a_string_and_are_parsed() {
        let reply = serde_json::json!({
            "status": "completed",
            "output": [
                {"type": "reasoning", "id": "rs_1", "summary": [], "encrypted_content": "x"},
                {
                    "type": "function_call",
                    "id": "fc_1",
                    "call_id": "call_1",
                    "name": "write_file",
                    "arguments": "{\"path\":\"src/lib.rs\",\"contents\":\"fn main() {}\"}"
                }
            ]
        });
        let (_, calls, stop) = parse_reply(ApiVendor::OpenAi, &reply);
        assert_eq!(stop, "completed");
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].id, "call_1", "the result goes back under call_id");
        assert_eq!(calls[0].input["path"], "src/lib.rs");
        assert_eq!(calls[0].input["contents"], "fn main() {}");
    }

    /// Anthropic returns content blocks; text and tool_use are interleaved.
    #[test]
    fn anthropic_blocks_split_into_text_and_calls() {
        let reply = serde_json::json!({
            "stop_reason": "tool_use",
            "content": [
                {"type": "text", "text": "Writing the app now."},
                {"type": "tool_use", "id": "tu_1", "name": "write_file",
                 "input": {"path": "src/lib.rs", "contents": "code"}}
            ]
        });
        let (text, calls, stop) = parse_reply(ApiVendor::Anthropic, &reply);
        assert_eq!(stop, "tool_use");
        assert_eq!(text, "Writing the app now.");
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].name, "write_file");
        assert_eq!(calls[0].input["path"], "src/lib.rs");
    }

    #[test]
    fn spend_is_read_from_the_api_not_guessed() {
        // The four numbers Anthropic returns, including both cache fields --
        // a build that only counted input and output would under-report and
        // the ceiling would sit higher than it says.
        let reply = serde_json::json!({
            "usage": {
                "input_tokens": 1_000,
                "output_tokens": 2_000,
                "cache_creation_input_tokens": 21_000,
                "cache_read_input_tokens": 100_000,
            }
        });
        let mut spend = Spend::default();
        spend.add(ApiVendor::Anthropic, &reply);
        spend.add(ApiVendor::Anthropic, &reply);

        // Opus prices, doubled for two replies:
        //   input  2,000 * $5.00   = $0.010
        //   output 4,000 * $25.00  = $0.100
        //   write 42,000 * $6.25   = $0.2625
        //   read 200,000 * $0.50   = $0.100
        let dollars = spend.dollars("claude-opus-5");
        assert!(
            (dollars - 0.4725).abs() < 1e-6,
            "expected $0.4725, got ${dollars}"
        );

        // A cheaper model costs less for the very same tokens.
        assert!(spend.dollars("claude-haiku-4-5") < dollars);
    }

    #[test]
    fn an_unknown_model_is_priced_as_the_dearest_one() {
        // Guessing low on a model we do not recognise would quietly raise the
        // real ceiling on exactly the runs we understand least -- and the
        // caller is told it was a guess, so evidence never presents the
        // fallback as the vendor's own rate.
        let (unknown_rates, known) = prices("something-new-we-have-not-seen");
        assert!(!known, "an unrecognised model must be reported as a guess");
        let (opus_rates, opus_known) = prices("claude-opus-5");
        assert!(opus_known);
        assert_eq!(unknown_rates, opus_rates);
    }

    /// A reply that cannot be priced must say so, not count as free
    /// (IC-764). The old behaviour treated missing usage as zero, which
    /// meant a vendor renaming the usage block made every later call cost
    /// $0.00 in our arithmetic while real money left -- the ceiling never
    /// fires on numbers that never move.
    #[test]
    fn a_reply_without_usage_is_unpriceable_not_free() {
        let mut spend = Spend::default();
        assert!(
            !spend.add(ApiVendor::Anthropic, &serde_json::json!({})),
            "no usage block at all must be reported unpriceable"
        );
        assert!(
            !spend.add(
                ApiVendor::Anthropic,
                &serde_json::json!({"usage": {"renamed_tokens": 5}})
            ),
            "a usage block with none of the known fields is the renamed-field shape"
        );
        // And a real reply still prices.
        assert!(spend.add(
            ApiVendor::Anthropic,
            &serde_json::json!({"usage": {"input_tokens": 10, "output_tokens": 5}})
        ));
        assert!(spend.dollars("claude-opus-5") > 0.0);
    }

    /// The reservation stops a call whose worst case cannot fit the budget,
    /// and overstates on purpose: a long conversation resent uncached is
    /// dollars of input alone (IC-636).
    #[test]
    fn the_worst_case_of_the_next_call_is_reserved_before_it() {
        let spend = Spend::default();
        // A 3 MB conversation at 3 bytes/token is ~1M input tokens: $5 on
        // Opus input alone, plus the full output allowance.
        let worst = spend.worst_next_call("claude-opus-5", 3_000_000, 8192);
        assert!(
            worst > 5.0,
            "a huge request must reserve past the default ceiling, got ${worst:.2}"
        );
        // A small first round fits comfortably.
        let small = spend.worst_next_call("claude-opus-5", 30_000, 8192);
        assert!(
            small < 1.0,
            "an ordinary round must not be blocked by the reservation, got ${small:.2}"
        );
    }

    /// The money ceiling is the only thing bounding what one build can cost,
    /// and nothing tested it.
    ///
    /// It matters more than it looks. The founder will not switch on a paid
    /// key until the worst case is known, and the derived numbers say a
    /// typical Opus build is ~$1.40 with a realistic range of $0.50-$3.00 --
    /// so DEFAULT_BUDGET_USD at $3.50 is the difference between "volume x
    /// $1.40" and an unbounded bill on a build that will not converge.
    ///
    /// This asserts the reservation is CONSERVATIVE: it prices input at the
    /// full uncached rate, so it over-reserves and stops early rather than
    /// discovering the overrun afterwards.
    #[test]
    fn the_budget_reservation_stops_before_it_spends_not_after() {
        let spend = Spend::default();
        let model = "claude-opus-5";

        // A large conversation: 400 KB of messages, the shape a long build
        // reaches. The reservation must be big enough to matter.
        let worst = spend.worst_next_call(model, 400_000, MAX_REPLY_TOKENS);
        assert!(
            worst > 0.5,
            "a 400 KB round must reserve real money, got ${worst:.4}"
        );

        // And it must price input at the FULL rate, not the cache-read rate.
        // Reserving at $0.50/M instead of $5.00/M would under-reserve by 10x
        // on exactly the rounds that are about to overrun.
        let ((inp, out, _cw, cr), known) = prices(model);
        assert!(
            known,
            "opus must be priced from its own row, not the fallback"
        );
        let at_full = (400_000.0 / 3.0 * inp + MAX_REPLY_TOKENS as f64 * out) / 1e6;
        let at_cached = (400_000.0 / 3.0 * cr + MAX_REPLY_TOKENS as f64 * out) / 1e6;
        assert!(
            (worst - at_full).abs() < 1e-9,
            "the reservation must use the full input rate: got ${worst:.4}, \
             full ${at_full:.4}, cached ${at_cached:.4}"
        );
        assert!(
            at_full > at_cached,
            "this test is meaningless if the two rates are the same"
        );

        // The ceiling itself: the default is what fly.toml also sets, so the
        // deployed cap and the code's cap cannot silently diverge.
        assert!(
            (DEFAULT_BUDGET_USD - 3.50).abs() < 1e-9,
            "the default ceiling moved: cloud/builder/fly.toml sets 3.50 and \
             the two must agree, or the deployed cap is not the one here"
        );

        // An unknown model must NOT be cheap. Falling back to a low rate
        // would under-reserve on the model we understand least.
        let ((u_inp, u_out, _, _), u_known) = prices("some-model-we-have-never-seen");
        assert!(!u_known, "an unknown model must be reported as a guess");
        assert!(
            u_inp >= inp && u_out >= out,
            "an unknown model must be priced at least as high as Opus, got \
             {u_inp}/{u_out} against {inp}/{out}"
        );
    }
}
