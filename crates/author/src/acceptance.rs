//! Did the app we built actually do what was asked?
//!
//! Every step before this one is mechanical. The crate compiles, the imports
//! are `krate:*` only, the bundle packs, the app runs and exits zero, and it
//! refuses to run without its gating permission. All five can be true of an
//! app that has nothing to do with the request.
//!
//! That is not hypothetical. Asking the built-in maker for "a chess game that
//! enforces legal moves and detects checkmate" produces a checklist, and the
//! old transcript reported `"ok": true` and "authored a working,
//! permission-gated .krate". A todo list, reported as chess.
//!
//! So the verdicts are kept apart. Building is one claim, running is another,
//! and *serving the request* is a third that has to be earned on its own
//! evidence. A missing verdict is not a pass -- an unevaluated requirement
//! counts against the result, never for it. Overall success needs every
//! required verdict, and any one of them failing makes the whole result a
//! failure no matter how clean the build was.
//!
//! What this module does not do is judge quality. It reads the request for
//! the concrete nouns and behaviours it names, then looks for evidence of each
//! in the app that came out. That catches the failure that actually happens --
//! a starter shipped unchanged, or a template picked that has nothing to do
//! with what was asked -- without pretending to know whether the chess engine
//! is any good.

use serde::{Deserialize, Serialize};

/// One thing the request asked for, with a stable ID so a verdict can be
/// pinned to it across a revision.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Requirement {
    /// Stable identifier, e.g. `req-1`. Stable within one request: the same
    /// request always yields the same IDs in the same order.
    pub id: String,
    /// The words from the request this came from, so a person reading a
    /// failure can see what was expected without re-reading the request.
    pub text: String,
    /// The lowercase terms whose presence in the app is the evidence.
    pub terms: Vec<String>,
}

/// The verdict on one requirement. There is deliberately no `Unknown` that
/// reads as success: test 1638 -- missing is not pass.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Outcome {
    /// Evidence for this requirement was found in the authored app.
    Pass,
    /// The app was built and this requirement is not served by it.
    Fail,
    /// Not applicable to this request, and so not counted either way.
    Skip,
}

/// A requirement and what became of it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Verdict {
    /// Which requirement this answers.
    pub id: String,
    /// The requirement in the person's own words.
    pub text: String,
    /// Pass, fail or skip. Never absent.
    pub outcome: Outcome,
    /// Why, in one sentence, so a failure is actionable rather than a verdict
    /// the person has to take on faith.
    pub detail: String,
}

/// The whole request verdict: every requirement, and whether the app as a
/// whole serves the request.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Acceptance {
    /// One verdict per requirement, in requirement order.
    pub requirements: Vec<Verdict>,
    /// True only when every non-skipped requirement passed. Test 1640.
    pub accepted: bool,
    /// One sentence naming what is missing, when something is.
    pub summary: String,
}

impl Acceptance {
    /// The requirements that were not served, for a message that names them.
    pub fn failures(&self) -> Vec<&Verdict> {
        self.requirements
            .iter()
            .filter(|v| v.outcome == Outcome::Fail)
            .collect()
    }
}

/// Words that carry no evidence value: they appear in nearly every request
/// and finding them in an app proves nothing.
///
/// Three kinds are in here. Ordinary function words. Words that stand in for a
/// thing rather than naming one -- "the most frequent ones" says nothing an app
/// could implement under that word. And words for how the app presents itself:
/// a CLI "shows" by printing and a GUI by drawing, so the verb is never the
/// evidence, while the behaviour it introduces has its own terms in the clause.
///
/// "items" is deliberately absent. A checklist really does implement items, and
/// the word is the honest name for what it holds.
#[rustfmt::skip]
const NOISE: &[&str] = &[
    "a", "an", "the", "and", "or", "but", "for", "with", "that", "this", "it", "its", "is",
    "are", "be", "can", "will", "make", "makes", "made", "build", "builds", "create", "creates",
    "app", "application", "program", "me", "my", "i", "want", "need", "please", "simple",
    "small", "nice", "good", "some", "any", "all", "of", "to", "in", "on", "at", "by", "from",
    "as", "so", "then", "when", "if", "you", "your", "we", "us", "let", "lets", "should",
    "would", "could", "has", "have", "had", "do", "does", "did", "get", "gets", "use", "uses",
    "using", "new", "one", "two", "up", "down", "out", "into", "over", "each", "every", "also",
    "just", "like", "very", "which", "what", "where", "who", "how", "there", "their", "them",
    "they", "he", "she", "his", "her", "ones", "thing", "things", "stuff", "most", "least",
    "more", "less", "many", "much", "same", "other", "another", "both", "such", "own", "show",
    "shows", "showing", "display", "displays", "displaying", "see", "view", "look", "print",
    "prints", "output", "outputs", "give", "gives",
    // How people talk about an app, not what it contains: "simply tells me",
    // "write 'made for Hemja'" (the quoted words carry it). A correct time
    // converter was told it had "nothing about simply, tells" (2026-11-02).
    "simply", "tell", "tells", "telling", "told", "write", "writes", "writing", "written",
    "say", "says", "saying", "put", "puts", "really", "basically", "actually", "way",
    "kind", "able", "allow", "allows", "something", "know",
    // What the app does with a thing, not the thing: "track my menstruation
    // cycle" is a period tracker whose code says period, flow and cycle, and
    // it was judged "off-request" for never spelling "track" (K-1367). The
    // thing tracked or kept stays in the clause and carries it.
    "track", "tracks", "tracking", "keep", "keeps", "keeping", "manage", "manages",
    "managing", "help", "helps", "helping", "handle", "handles",
    // How it should feel, which the look step judges from the pixels and no
    // code spells: "a professional trading terminal in a dark theme, as
    // polished as Bloomberg", "a tiny sparkline", "a gentle random walk". A
    // terminal that drew all of it was "not what you asked for" (K-955).
    "professional", "polished", "beautiful", "clean", "modern", "sleek", "elegant",
    "gorgeous", "stunning", "pretty", "fancy", "great", "cool", "tiny", "large", "big",
    "huge", "careful", "carefully", "gentle", "realistic", "smooth", "minimal",
    "minimalist", "theme", "themed",
    // How people ask, not what they ask for: "try making a chess game",
    // "make something amazing", "hi lets make a simple tree" (K-1530).
    "try", "trying", "making", "building", "creating", "amazing", "awesome", "fun",
    "cute", "hi", "hello", "hey", "looks", "feels", "feel", "real",
];

/// Words that name a kind of app and not which one: in "a chess game" the
/// app is told apart by `chess`, and every other game also says `game`. A
/// clause that names something more specific is judged on that (K-1530).
const KIND_WORDS: &[&str] = &["game", "games", "tool", "tools", "utility", "gadget"];

/// Words in the code of most Krate apps whatever they do, because the
/// interface is built from them: a UI `tree` of `label`s and `box`es with
/// `text`, `size` and `color`. Measured over the reference apps (each is in
/// at least half of them; the test below holds that). A clause that names
/// something more specific is judged on that: "text, icons" by the icons,
/// and "a simple tree" still by the tree (K-1530).
#[rustfmt::skip]
const API_WORDS: &[&str] = &[
    "text", "value", "label", "size", "width", "height", "box", "window", "style", "node",
    "event", "events", "selected", "widget", "tree", "stack", "padding", "checked", "cursor",
    "line", "canvas", "draw", "color", "fill", "point", "left", "right", "top", "bottom",
    "rect", "round", "clear", "copy", "layout", "time", "name", "count", "corner", "row",
    "key", "pressed", "error", "first", "empty",
];

fn is_weak_term(term: &str) -> bool {
    KIND_WORDS.contains(&term) || API_WORDS.contains(&term)
}

/// The terms named after a "like" inside a clause: "a design tool like
/// Figma", "looks like road fighter nes game", "with mario like sprites".
/// What an app is compared with is evidence when the code names it and
/// proves nothing when it does not; no code spells Figma (K-1530).
///
/// Only a "like" that compares: "like a chess game", "like Figma", "looks
/// like road fighter". In "like I can input local SF time" it means "so
/// that", and the input is asked for.
fn compared_terms(text: &str) -> Vec<String> {
    let raw: Vec<String> = text
        .split_whitespace()
        .map(|w| {
            w.chars()
                .filter(|c| c.is_alphanumeric() || *c == '-')
                .collect::<String>()
        })
        .collect();
    let lower = |i: usize| raw.get(i).map(|w| w.to_lowercase()).unwrap_or_default();
    for at in 1..raw.len() {
        if lower(at) != "like" {
            continue;
        }
        let before = lower(at - 1);
        let next = raw.get(at + 1).cloned().unwrap_or_default();
        let article = matches!(lower(at + 1).as_str(), "a" | "an" | "the");
        let pronoun = matches!(
            lower(at + 1).as_str(),
            "i" | "you" | "we" | "they" | "he" | "she" | "it" | "this" | "that"
        );
        let named = next.chars().next().is_some_and(char::is_uppercase) && !pronoun;
        let looks = matches!(
            before.as_str(),
            "looks" | "look" | "feels" | "feel" | "sounds" | "plays" | "works"
        );
        if article || named || looks {
            return content_terms(&raw[at + 1..].join(" "));
        }
    }
    Vec::new()
}

/// How code spells a word people write out (K-955): a trading terminal's
/// code says `pct`, `sma` and `pnl` where its request said percent, moving
/// averages and profit. Programmers' own short forms, never synonyms.
#[rustfmt::skip]
const CODE_SPELLINGS: &[(&str, &[&str])] = &[
    ("percent", &["pct"]), ("percentage", &["pct"]), ("average", &["avg", "sma", "ema", "mean"]),
    ("averages", &["avg", "sma", "ema", "mean"]), ("profit", &["pnl"]), ("loss", &["pnl"]),
    ("volume", &["vol"]), ("quantity", &["qty"]), ("number", &["num"]), ("numbers", &["num"]),
    ("message", &["msg"]), ("messages", &["msg"]), ("button", &["btn"]), ("buttons", &["btn"]),
    ("image", &["img"]), ("images", &["img"]), ("minimum", &["min"]), ("maximum", &["max"]),
    ("previous", &["prev"]), ("temperature", &["temp"]), ("position", &["pos"]),
    ("positions", &["pos"]), ("description", &["desc"]), ("information", &["info"]),
    ("settings", &["config", "cfg", "prefs"]), ("preferences", &["prefs"]),
    ("calculator", &["calc"]), ("coordinates", &["coord"]), ("seconds", &["sec"]),
    ("second", &["sec"]), ("amount", &["amt"]), ("account", &["acct"]), ("random", &["rand", "rng"]),
];

/// Words that point at a file the person attached rather than at anything the
/// app does (K-914).
const ATTACHMENT_WORDS: &[&str] = &[
    "attached",
    "attachment",
    "attachments",
    "uploaded",
    "enclosed",
];

/// Kinds of file, dropped only right after an attachment word: "my attached
/// CSV" is the input, while "exports a CSV" is still a real requirement.
#[rustfmt::skip]
const ATTACHED_FILE_KINDS: &[&str] = &[
    "file", "files", "csv", "pdf", "png", "jpg", "jpeg", "gif", "image", "images", "photo",
    "photos", "picture", "pictures", "screenshot", "screenshots", "spreadsheet", "document",
    "documents", "doc", "docx", "txt", "json", "xlsx", "data", "list", "sketch", "mockup",
];

/// Pull the concrete things a request asks for.
///
/// This is deliberately shallow. It takes the content words -- the nouns and
/// verbs that carry the request's meaning -- and groups them into
/// requirements, one per clause. It is not parsing English; it is picking out
/// the terms whose total absence from an app is proof the app is not the one
/// that was asked for.
pub fn requirements(request: &str) -> Vec<Requirement> {
    let mut out = Vec::new();
    // Clauses are the natural unit: "a chess game that enforces legal moves
    // and detects checkmate" is three things asked for, not one.
    for clause in split_clauses(request) {
        let terms = content_terms(&clause);
        if terms.is_empty() {
            continue;
        }
        out.push(Requirement {
            id: format!("req-{}", out.len() + 1),
            text: clause.trim().to_string(),
            terms,
        });
    }
    out
}

/// Break a request into the clauses that each ask for something.
fn split_clauses(request: &str) -> Vec<String> {
    let mut clauses = Vec::new();
    let mut current = String::new();
    // Splitting on words rather than characters keeps "and" inside a phrase
    // like "black and white" from starting a clause, since we only split when
    // the joiner stands between two runs that each have content of their own.
    for word in request.split_whitespace() {
        let bare: String = word
            .chars()
            .filter(|c| c.is_alphanumeric() || *c == '-')
            .collect::<String>()
            .to_lowercase();
        // A sentence end is a clause end: "...at the end. Show the countdown"
        // is two requests, and read as one it needed six of eight words
        // from two different things (K-880).
        let is_joiner = matches!(bare.as_str(), "and" | "that" | "which" | "then" | "plus")
            || word.ends_with(',')
            || word.ends_with(';')
            || ((word.ends_with('.') || word.ends_with('!') || word.ends_with('?'))
                && bare.len() > 1);
        if is_joiner && !content_terms(&current).is_empty() {
            if !bare.is_empty()
                && !matches!(bare.as_str(), "and" | "that" | "which" | "then" | "plus")
            {
                // A trailing comma or semicolon: the word itself belongs to
                // the clause that is ending, not to the next one.
                current.push(' ');
                current.push_str(word);
            }
            clauses.push(std::mem::take(&mut current));
            continue;
        }
        current.push(' ');
        current.push_str(word);
    }
    if !content_terms(&current).is_empty() {
        clauses.push(current);
    }
    if clauses.is_empty() && !request.trim().is_empty() {
        clauses.push(request.to_string());
    }
    clauses
}

/// The words in a clause that carry meaning worth looking for.
fn content_terms(clause: &str) -> Vec<String> {
    let mut terms: Vec<String> = Vec::new();
    let mut after_attachment_word = false;
    for word in clause.split_whitespace() {
        let bare: String = word
            .chars()
            .filter(|c| c.is_alphanumeric() || *c == '-')
            .collect::<String>()
            .to_lowercase();
        // "my attached CSV" names what the person handed over, not something
        // the app must contain. A correct budget app built FROM the attached
        // CSV has the categories in its code and never the word "csv", and
        // it was judged "not what you asked for" (K-914). The pointer word is
        // dropped, and so is the kind of file right after it; a noun after
        // it that the app should show ("the attached logo") stays.
        let points_at_attachment = ATTACHMENT_WORDS.contains(&bare.as_str());
        let names_the_file_kind =
            after_attachment_word && ATTACHED_FILE_KINDS.contains(&bare.as_str());
        after_attachment_word = points_at_attachment;
        if points_at_attachment || names_the_file_kind {
            continue;
        }
        // Two-letter words are almost all function words, and the few that
        // are not ("3d", "ai") survive because they contain a digit.
        if bare.len() < 3 && !bare.chars().any(|c| c.is_ascii_digit()) {
            continue;
        }
        if NOISE.contains(&bare.as_str()) {
            continue;
        }
        if !terms.contains(&bare) {
            terms.push(bare);
        }
    }
    terms
}

/// Whether a request asks only that a build or compile error be fixed. Narrow
/// on purpose: "fix the save button so it keeps the list" names behaviour and
/// is judged as any request is; "fix this build error in src/lib.rs at line
/// 1: ..." names the compiler's complaint and is judged by building.
pub fn is_repair_request(request: &str) -> bool {
    let text = request.trim().to_lowercase();
    let asks_to_fix = ["fix", "repair", "make it build", "make this build"]
        .iter()
        .any(|verb| text.starts_with(verb));
    let names_the_build = [
        "build error",
        "compile error",
        "compiler error",
        "compilation error",
        "build failure",
        "does not build",
        "doesn't build",
        "won't build",
        "fails to build",
        "does not compile",
        "doesn't compile",
        "error[e",
    ]
    .iter()
    .any(|phrase| text.contains(phrase));
    asks_to_fix && names_the_build
}

/// Judge an authored app against the request that asked for it.
///
/// `source` is the app's own source text -- what the authoring step actually
/// wrote. A term counts as served when it appears in the code: an app that
/// serves "checkmate" will contain the word somewhere in the code that
/// implements it, and an app that does not, will not.
///
/// `name` is taken for the record but is deliberately *not* evidence. The name
/// is derived from the request, so a checklist built for a chess request is
/// called `chess-game` and would vouch for itself. Only the code counts.
///
/// A term also counts as served when a close relative of it appears, so that
/// "moves" is satisfied by `fn apply_move`. That is a stem match, not a
/// synonym table -- being generous here is right, because a false failure
/// wastes a person's build and a false pass is the bug this exists to stop.
pub fn judge(request: &str, _name: &str, source: &str) -> Acceptance {
    // A request to repair a build is served by an app that builds, and
    // nothing reaches the judge without building. Its words are the
    // compiler's -- "expected one of `!` or `::`, found `is`" -- which no
    // repaired code spells, so judging them failed every "Fix with AI" in
    // Studio as "not what you asked for" (K-1320).
    if is_repair_request(request) {
        return Acceptance {
            requirements: Vec::new(),
            accepted: true,
            summary: "a repair is judged by the build, and the app builds".to_string(),
        };
    }
    let reqs = requirements(request);
    // Comments are stripped first. A no-op edit that adds
    // `// an image editor with layers and undo` above an untouched starter
    // changes the bytes and mentions every term, and it must not pass. Only
    // code counts as evidence that the app does something.
    let haystack = code_words(&strip_comments(source));

    let mut verdicts = Vec::new();
    // Per clause: whether every term it named was found. Only a behaviour
    // found in full can vouch for a subject the code never names.
    let mut whole = Vec::new();
    for req in &reqs {
        // A clause is served when the app shows evidence of what it named.
        // Requiring every term would fail on wording ("a game of chess" vs
        // "chess game"); requiring one would pass anything. Requiring most of
        // them tracks whether the app is about this subject at all.
        // "as polished as Bloomberg or TradingView" compares the app with
        // others; no code names what it is compared with (K-955).
        if is_comparison_clause(&req.text) {
            verdicts.push(Verdict {
                id: req.id.clone(),
                text: req.text.clone(),
                outcome: Outcome::Skip,
                detail: "how it compares with other apps is checked by using it".to_string(),
            });
            continue;
        }
        let found: Vec<&String> = req
            .terms
            .iter()
            .filter(|term| mentions(&haystack, term))
            .collect();
        // A word in another script is evidence when the app shows it, and
        // proves nothing when it does not: "калькулятор" is `calculator` in
        // the code and "арифметическими" is an inflection no code spells. A
        // working Russian calculator was told "the app does not do this"
        // with the person's own sentence read back (K-1500). Such a word is
        // set aside unless it was found, and a clause of nothing else is
        // judged by using the app.
        let readable: Vec<&String> = req
            .terms
            .iter()
            .filter(|term| term.is_ascii() || found.contains(term))
            .collect();
        // "a chess game" is told apart by chess: every game says `game`,
        // and every Krate app says `text` and `tree`. Such words count only
        // in a clause of nothing else (K-1530).
        let specific: Vec<&String> = readable
            .iter()
            .copied()
            .filter(|term| !is_weak_term(term))
            .collect();
        let named = if specific.is_empty() {
            readable.clone()
        } else {
            specific
        };
        let compared = compared_terms(&req.text);
        let terms: Vec<&String> = named
            .iter()
            .copied()
            .filter(|term| !compared.contains(term) || found.contains(term))
            .collect();
        if terms.is_empty() {
            let detail = if readable.is_empty() {
                UNREADABLE
            } else {
                "how it compares with other apps is checked by using it"
            };
            verdicts.push(Verdict {
                id: req.id.clone(),
                text: req.text.clone(),
                outcome: Outcome::Skip,
                detail: detail.to_string(),
            });
            continue;
        }
        let found: Vec<&String> = found
            .iter()
            .copied()
            .filter(|term| terms.contains(term))
            .collect();
        let needed = required_hits(terms.len());
        let outcome = if found.len() >= needed {
            Outcome::Pass
        } else {
            Outcome::Fail
        };
        let missing: Vec<&str> = terms
            .iter()
            .filter(|t| !found.contains(t))
            .map(|t| t.as_str())
            .collect();
        let detail = match outcome {
            // Served, and a word or two not seen: worth a look, not a fault.
            Outcome::Pass if !missing.is_empty() => format!(
                "the app has {} of {}; worth checking: {}",
                found.len(),
                terms.len(),
                missing.join(", ")
            ),
            Outcome::Pass => format!("the app has {} of {}", found.len(), terms.len()),
            // Most of it found: name what seems missing, not an accusation
            // over the whole request. Almost nothing found: the app is about
            // something else, and that is said plainly.
            Outcome::Fail if !found.is_empty() && found.len() * 3 >= terms.len() => {
                format!("it may be missing: {}", missing.join(", "))
            }
            Outcome::Fail => format!("the app has nothing about {}", missing.join(", ")),
            Outcome::Skip => "not applicable".to_string(),
        };
        // Found in full, and more than one word: "reset" alone is in any
        // app with a button, and vouched for "a countdown timer" in a chess
        // game (K-1562).
        whole.push(missing.is_empty() && found.len() >= 2);
        verdicts.push(Verdict {
            id: req.id.clone(),
            text: req.text.clone(),
            outcome,
            detail,
        });
    }

    // A subject clause that failed is set aside when the behaviour clauses
    // all passed: an app that enforces legal moves and detects checkmate is a
    // chess game whether or not its code ever says "chess". This never rescues
    // an app that failed a behaviour clause, and never applies when the
    // subject is the only thing the request said.
    let behaviours: Vec<usize> = (0..verdicts.len())
        .filter(|&i| !is_subject_clause(&reqs[i]))
        .collect();
    let behaviours_all_pass = !behaviours.is_empty()
        && behaviours
            .iter()
            .all(|&i| verdicts[i].outcome == Outcome::Pass && whole[i]);
    // "splits the bill" half-found (a checklist calls Rust's `.split()`)
    // vouched for "a tip calculator" the code never names, and an unchanged
    // checklist starter passed as the tip calculator asked for.
    if behaviours_all_pass {
        for (i, req) in reqs.iter().enumerate() {
            if is_subject_clause(req) && verdicts[i].outcome == Outcome::Fail {
                verdicts[i].outcome = Outcome::Skip;
                verdicts[i].detail =
                    "the app does what this asked for, under its own names".to_string();
            }
        }
    }

    // A clause about presentation -- "show the countdown big on screen" --
    // is set aside on the same terms: only when every other clause passed.
    // How a thing is shown is what the look step checks, from the pixels;
    // the code rarely spells it, and a correct timer was called "not what you
    // asked for" over it (K-880). An app that fails any other clause is never
    // rescued, so a checklist built for a chess request still fails.
    let others_pass = |skip: usize| {
        let mut any = false;
        for (i, v) in verdicts.iter().enumerate() {
            if i == skip || is_presentation_clause(&reqs[i].text) {
                continue;
            }
            if v.outcome == Outcome::Fail {
                return false;
            }
            any |= v.outcome == Outcome::Pass;
        }
        any
    };
    let set_aside: Vec<usize> = (0..verdicts.len())
        .filter(|&i| {
            is_presentation_clause(&reqs[i].text)
                && verdicts[i].outcome == Outcome::Fail
                && others_pass(i)
        })
        .collect();
    for i in set_aside {
        verdicts[i].outcome = Outcome::Skip;
        verdicts[i].detail = "how it is shown is checked by looking, not by reading".to_string();
    }

    // An empty requirement list means the request had no content words to go
    // on. That is not evidence of success, so it is not accepted -- but the
    // caller decides whether such a request should have been built at all.
    let judged: Vec<&Verdict> = verdicts
        .iter()
        .filter(|v| v.outcome != Outcome::Skip)
        .collect();
    // Most of the request, not every word of it (K-916). Requiring every
    // clause failed three real builds in a row on 2026-09-28, each over a
    // clause of ordinary words the code never spells: "see all the others
    // at once" (a converter that shows every unit together), "my attached
    // CSV", "asks before deleting everything". What this check exists to
    // stop -- a checklist handed over for a chess request, an untouched
    // starter -- misses nearly every clause, not one. So an app is accepted
    // when it serves at least two thirds of the clauses, and at least two
    // of them; a request of one or two clauses must be served whole.
    let passed = judged.iter().filter(|v| v.outcome == Outcome::Pass).count();
    let all_pass = !judged.is_empty() && passed == judged.len();
    let most_pass = judged.len() >= 3 && passed >= 2 && passed * 3 >= judged.len() * 2;
    let accepted = all_pass || most_pass;

    // Nothing the word check can read: a request in another script. That is
    // not evidence against the app, and the person is not told it failed.
    let unreadable = judged.is_empty() && verdicts.iter().any(|v| v.detail == UNREADABLE);
    // "make a amazing app" names nothing an app could be held to, so no
    // app is wrong for it; using it is the check (K-1530). An app judged
    // empty because every clause compared it with others ("something like
    // a chess game", no chess in it) is not let through by this.
    let vague = reqs.is_empty();
    let accepted = accepted || unreadable || vague;

    let summary = if all_pass {
        "the app serves everything the request asked for".to_string()
    } else if unreadable || vague {
        // Before "serves most": nothing was judged, so there is no part to
        // name, and that branch printed "check this part by using it: "
        // with nothing after it.
        "the request is checked by using the app".to_string()
    } else if accepted {
        let unsure: Vec<&str> = verdicts
            .iter()
            .filter(|v| v.outcome == Outcome::Fail)
            .map(|v| v.text.as_str())
            .collect();
        format!(
            "the app serves most of the request; check this part by using it: {}",
            unsure.join("; ")
        )
    } else if judged.is_empty() {
        "the request named nothing specific enough to check".to_string()
    } else {
        let fails: Vec<&Verdict> = verdicts
            .iter()
            .filter(|v| v.outcome == Outcome::Fail)
            .collect();
        let partial: Vec<&str> = fails
            .iter()
            .filter_map(|v| v.detail.strip_prefix("it may be missing: "))
            .collect();
        if !fails.is_empty() && partial.len() == fails.len() {
            // Most of it is there: name only what seems missing, never the
            // person's own sentence read back to them.
            format!(
                "part of what you asked for may be missing: {}",
                partial.join(", ")
            )
        } else {
            let missing: Vec<&str> = fails.iter().map(|v| v.text.as_str()).collect();
            format!("the app does not do this: {}", missing.join("; "))
        }
    };

    Acceptance {
        requirements: verdicts,
        accepted,
        summary,
    }
}

/// Judge an app against the person's words, and, when those miss, against
/// the plan they agreed to before the build (K-1367).
///
/// The person's sentence comes first: it is what they asked for. But people
/// ask in their own words and the plan says the same thing in the app's:
/// "track my menstruation cycle" was agreed as "a calendar of logged days,
/// mark period start and end, flow and symptoms", and the app built from it
/// spells the plan, never "menstruation". A working app was recorded as not
/// what was asked. So an app the person's words cannot vouch for is accepted
/// when it serves the plan they agreed to; it is never refused by the plan.
/// A plan's own sentences are never read back to the person as missing
/// (K-833): when both miss, the verdict is the person's.
pub fn judge_agreed(request: &str, plan: Option<&str>, name: &str, source: &str) -> Acceptance {
    let first = judge(request, name, source);
    if first.accepted {
        return first;
    }
    let Some(plan) = plan.map(str::trim).filter(|p| !p.is_empty()) else {
        return first;
    };
    let agreed = judge(plan, name, source);
    let judged = agreed
        .requirements
        .iter()
        .filter(|v| v.outcome != Outcome::Skip)
        .count();
    // A plan of one or two vague lines vouches for nothing: it must name at
    // least three things, and the app must serve them.
    if agreed.accepted && judged >= 3 {
        return Acceptance {
            requirements: first.requirements,
            accepted: true,
            summary: "the app serves the plan agreed before the build, in its own words"
                .to_string(),
        };
    }
    first
}

/// Does this clause compare the app with others ("as polished as X", "like
/// TradingView", "in the style of Y")?
fn is_comparison_clause(text: &str) -> bool {
    let words: Vec<String> = text
        .split_whitespace()
        .map(|w| {
            w.chars()
                .filter(|c| c.is_alphanumeric())
                .collect::<String>()
                .to_lowercase()
        })
        .collect();
    match words.first().map(String::as_str) {
        // "as soon as", "as long as", "as well as" are not comparisons.
        Some("as") => {
            !words.get(1).is_some_and(|w| {
                matches!(
                    w.as_str(),
                    "soon" | "long" | "well" | "much" | "many" | "far" | "often"
                )
            }) && words.iter().skip(2).any(|w| w == "as")
        }
        Some("like") => true,
        Some("in") => {
            words.get(1).is_some_and(|w| w == "the") && words.get(2).is_some_and(|w| w == "style")
        }
        _ => false,
    }
}

/// Is this clause about how something is shown rather than what the app does?
/// It leads with a presentation verb: "show the countdown big", "display the
/// total in large type".
fn is_presentation_clause(text: &str) -> bool {
    let first = text
        .split_whitespace()
        .next()
        .map(|w| {
            w.chars()
                .filter(|c| c.is_alphanumeric())
                .collect::<String>()
                .to_lowercase()
        })
        .unwrap_or_default();
    matches!(
        first.as_str(),
        "show" | "shows" | "showing" | "display" | "displays" | "displaying"
    )
}

/// How many of a clause's terms must appear for the clause to count as served.
///
/// A bare majority is not enough. "a maze game you can walk through with arrow
/// keys" has six terms, and the generated checklist matched three of them --
/// `key` from its own store key, and two other incidental words -- which under
/// a half threshold read as a pass. A clause has to be mostly present, so the
/// bar is two thirds, and a long clause cannot ride in on scattered hits.
fn required_hits(total: usize) -> usize {
    match total {
        0 => 0,
        1..=2 => 1,
        // Two thirds, rounded up: 3->2, 4->3, 6->4, 9->6.
        n => (n * 2).div_ceil(3),
    }
}

/// Is this clause naming the subject rather than a behaviour?
///
/// "a chess game" names what the app is; "enforces legal moves" names what it
/// does. The distinction matters because correct code often never says its own
/// subject -- a real chess engine talks about pawns, boards and squares, and
/// may never contain the word "chess" -- while it must contain the substance
/// of every behaviour it implements.
///
/// So a subject clause is evidence when it is found and is not held against
/// the app when it is missing, *provided* the behaviour clauses passed. An app
/// with no behaviour clauses has nothing else to be judged on, so there the
/// subject is all there is and must be found.
fn is_subject_clause(req: &Requirement) -> bool {
    // A behaviour clause has a verb in it. Rather than tag parts of speech,
    // use the shape the request actually takes: a subject clause is the one
    // the request opens with, and it is short.
    req.id == "req-1" && req.terms.len() <= 3
}

/// An app whose MANIFEST cannot serve the request it was built for.
///
/// `judge` reads the source and looks for evidence of the subject. That is
/// blind to the one thing that can make an app impossible before a line of
/// it runs: the capabilities it declared. A sandbox app reaches only what
/// its manifest names, so a manifest is not documentation, it is the limit.
///
/// Measured on a real user's build. He asked for "an API playground: set a
/// URL, method, headers and body, send the request, and show the status,
/// timing and pretty-printed response". The source said url, method, headers
/// and body, so every requirement passed and the build reported success. The
/// manifest said:
///
/// ```text
/// cap = "net.connect:127.0.0.1:*"
/// ```
///
/// Localhost only. An API playground that cannot reach an API, called
/// finished (K-759).
///
/// Deliberately narrow. It reports ONE thing -- a request that plainly means
/// the internet, built with network access confined to the local machine --
/// because a broad "does the manifest match the request?" check would guess,
/// and a wrong guess here blocks a good app. Returns the sentence to show,
/// or None when there is nothing to say.
pub fn manifest_cannot_serve(request: &str, manifest: &str) -> Option<String> {
    let caps: Vec<&str> = manifest
        .lines()
        .map(str::trim)
        .filter(|l| l.starts_with("cap ="))
        .collect();
    let net: Vec<&&str> = caps.iter().filter(|l| l.contains("net.connect")).collect();
    if net.is_empty() {
        // No network at all is a different situation: the app may simply not
        // need any, and saying so on every calculator would be noise.
        return None;
    }
    // Every declared host is local. `localhost`, the loopback address, and
    // the IPv6 form are the three ways to write the same confinement.
    let all_local = net.iter().all(|l| {
        let low = l.to_lowercase();
        low.contains("127.0.0.1") || low.contains("localhost") || low.contains("[::1]")
    });
    if !all_local {
        return None;
    }
    // Does the request plainly mean the wider internet? Only words that
    // cannot reasonably describe a local-only tool count here.
    let low = request.to_lowercase();
    const OUTWARD: [&str; 8] = [
        "api",
        "internet",
        "website",
        "web page",
        "http request",
        "rest",
        "endpoint",
        "online",
    ];
    // "localhost:3000" in the request means they told us it IS local, and
    // that is the one case where a local-only manifest is exactly right.
    if low.contains("localhost") || low.contains("127.0.0.1") {
        return None;
    }
    if !OUTWARD.iter().any(|w| low.contains(w)) {
        return None;
    }
    Some(format!(
        "it can only reach your own computer: the app declared {} and \
         nothing else, so it cannot reach a server on the internet. Say \
         which host it should reach (for example api.github.com:443) and \
         build again.",
        net.iter()
            .map(|l| l.trim_start_matches("cap =").trim().trim_matches('"'))
            .collect::<Vec<_>>()
            .join(", ")
    ))
}

/// Remove Rust comments, so prose about the app is not mistaken for the app.
///
/// String literals are kept: an app whose UI says "Checkmate!" really does
/// mention checkmate to the person using it, which is evidence. A comment is
/// only a note to the next reader, and the no-op edit E4 caught hid in one.
/// Rust source with its comments removed and whitespace collapsed: what the
/// code does, without what anyone wrote about it. A revision is compared by
/// this, so a comment-only edit is not a change (K-915).
pub fn code_without_comments(source: &str) -> String {
    strip_comments(source)
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

fn strip_comments(source: &str) -> String {
    let mut out = String::with_capacity(source.len());
    let bytes: Vec<char> = source.chars().collect();
    let mut i = 0;
    let mut in_string = false;
    let mut block_depth = 0usize;
    while i < bytes.len() {
        let c = bytes[i];
        let next = bytes.get(i + 1).copied();
        if block_depth > 0 {
            if c == '*' && next == Some('/') {
                block_depth -= 1;
                i += 2;
                continue;
            }
            if c == '/' && next == Some('*') {
                block_depth += 1;
                i += 2;
                continue;
            }
            i += 1;
            continue;
        }
        if in_string {
            // A backslash escape cannot end the string.
            if c == '\\' {
                out.push(c);
                if let Some(n) = next {
                    out.push(n);
                }
                i += 2;
                continue;
            }
            if c == '"' {
                in_string = false;
            }
            out.push(c);
            i += 1;
            continue;
        }
        if c == '"' {
            in_string = true;
            out.push(c);
            i += 1;
            continue;
        }
        if c == '/' && next == Some('/') {
            while i < bytes.len() && bytes[i] != '\n' {
                i += 1;
            }
            continue;
        }
        if c == '/' && next == Some('*') {
            block_depth = 1;
            i += 2;
            continue;
        }
        out.push(c);
        i += 1;
    }
    out
}

/// Why a clause was set aside: its words are in a script code never spells.
const UNREADABLE: &str = "written in words the code does not spell; checked by using the app";

/// Is this term present in the app, allowing for the endings code puts on it?
///
/// `checkmate` matches `checkmate`, `is_checkmate` and `CHECKMATE`; `moves`
/// matches `move` and `apply_move`. Matching the stem rather than the exact
/// word is what keeps ordinary code from failing a requirement it serves.
/// The code as words: `CartoonFace`, `cartoon_face` and `CARTOON_FACE` all
/// read "cartoon face", lowercased. Names are split where a programmer
/// splits them, so a term is found as a word and not as the middle of
/// another one (K-1530).
fn code_words(code: &str) -> String {
    let chars: Vec<char> = code.chars().collect();
    let mut out = String::with_capacity(code.len() + code.len() / 8);
    for (i, &c) in chars.iter().enumerate() {
        if i > 0 && c.is_alphanumeric() {
            let prev = chars[i - 1];
            let next = chars.get(i + 1).copied().unwrap_or(' ');
            let camel = c.is_uppercase()
                && (prev.is_lowercase() || (prev.is_uppercase() && next.is_lowercase()));
            let digits = c.is_ascii_digit() != prev.is_ascii_digit() && prev.is_alphanumeric();
            if camel || digits {
                out.push(' ');
            }
        }
        if c == '_' {
            out.push(' ');
        } else {
            out.extend(c.to_lowercase());
        }
    }
    out
}

/// Whether `word` begins a word of the code: "face" in `face_x` and
/// `faces`, never in `interface`; "tree" never in `street`.
fn starts_a_word(haystack: &str, word: &str) -> bool {
    if word.is_empty() {
        return false;
    }
    haystack.match_indices(word).any(|(at, _)| {
        haystack[..at]
            .chars()
            .next_back()
            .is_none_or(|c| !c.is_alphanumeric())
    })
}

fn mentions(haystack: &str, term: &str) -> bool {
    if starts_a_word(haystack, term) {
        return true;
    }
    // Try the singular: "moves" -> "move", "boxes" -> "box".
    if let Some(stem) = term.strip_suffix("es") {
        if stem.len() >= 3 && starts_a_word(haystack, stem) {
            return true;
        }
    }
    if let Some(stem) = term.strip_suffix('s') {
        if stem.len() >= 3 && starts_a_word(haystack, stem) {
            return true;
        }
    }
    // And the verb endings: "enforces"/"enforcing"/"enforced" -> "enforc".
    for suffix in ["ing", "ed", "er", "ion"] {
        if let Some(stem) = term.strip_suffix(suffix) {
            if stem.len() >= 4 && starts_a_word(haystack, stem) {
                return true;
            }
        }
    }
    // The programmer's short form (K-955).
    if let Some((_, short)) = CODE_SPELLINGS.iter().find(|(word, _)| *word == term) {
        if short.iter().any(|s| names_whole(haystack, s)) {
            return true;
        }
    }
    // A long compound named by its first part: `Candle` for candlestick,
    // `spark_x` for sparkline. Only as a whole name in the code, so the
    // `check` inside `checklist` never stands for checkmate.
    if term.len() >= 8 && term.is_ascii() {
        let shortest = 5.max(term.len().div_ceil(2));
        for end in shortest..term.len() {
            if names_whole(haystack, &term[..end]) {
                return true;
            }
        }
    }
    false
}

/// Whether `word` appears as a whole name, or one part of a snake_case
/// name, a plural allowed: `spark_x`, `candles`, `fn pct(` -- not `checklist`
/// for `check`, nor `volatility` for `vol`.
fn names_whole(haystack: &str, word: &str) -> bool {
    let bytes = haystack.as_bytes();
    let edge = |b: u8| !b.is_ascii_alphanumeric() || b == b'_';
    let mut from = 0;
    while let Some(at) = haystack[from..].find(word) {
        let start = from + at;
        let end = start + word.len();
        let before = start == 0 || edge(bytes[start - 1]);
        let after = end >= bytes.len()
            || edge(bytes[end])
            || (bytes[end] == b's' && (end + 1 >= bytes.len() || edge(bytes[end + 1])));
        if before && after {
            return true;
        }
        from = start + 1;
    }
    false
}

#[cfg(test)]
mod tests {

    /// K-1500: a real Russian request, and a working calculator whose code
    /// is English. It must not be read back as "the app does not do this".
    #[test]
    fn a_request_in_another_script_is_not_held_against_the_app() {
        let request = "сделай мне калькулятор со всеми главными арифметическими операциями, \
                       но сделай так, чтобы я мог перемещать кнопки калькулятора и поле \
                       для ввода как пожелаю, без привязок";
        let source = "fn add(a: f64, b: f64) -> f64 { a + b }\nstruct Calculator { buttons: Vec<Button> }\nfn drag_button() {}";
        let verdict = judge(request, "calc", source);
        assert!(verdict.accepted, "{}", verdict.summary);
        // A word in that script the app DOES show still counts for it.
        let shown = judge("калькулятор", "calc", "label(\"калькулятор\")");
        assert!(shown.accepted, "{}", shown.summary);
        // And English requests are judged exactly as before.
        let wrong = judge(
            "a chess game that enforces legal moves and detects checkmate",
            "chess",
            "struct Checklist { items: Vec<String> }",
        );
        assert!(!wrong.accepted);
    }

    /// K-1367: a period tracker is what "track my menstruation cycle" asked
    /// for, though its code says period and cycle; and an app the person's
    /// words miss passes on the plan they agreed to, never the other way.
    #[test]
    fn the_agreed_plan_vouches_for_an_app_the_persons_words_miss() {
        let source = "struct Day { date: Date, flow: Flow, symptoms: Vec<Symptom> }\n\
                      fn mark_period_start(day: &mut Day) {}\nfn mark_period_end(day: &mut Day) {}\n\
                      fn draw_calendar(days: &[Day]) {}\nfn predict_next_cycle(days: &[Day]) {}";
        let request = "track my menstruation cycle";
        assert!(
            judge(request, "cycle-log", source).accepted,
            "track is not a thing to spell"
        );

        let request = "an app for my monthly menstruation";
        let plan = "calendar view of logged days. mark period start and end, \
                    log flow and symptoms, predict the next cycle";
        assert!(
            !judge(request, "cycle-log", source).accepted,
            "the words alone miss"
        );
        let verdict = judge_agreed(request, Some(plan), "cycle-log", source);
        assert!(verdict.accepted, "{}", verdict.summary);
        assert!(verdict.summary.contains("plan"), "{}", verdict.summary);

        // The plan never rescues the wrong app, and never fails a right one.
        let checklist = "struct Checklist { items: Vec<String> }\nfn add_item() {}";
        let wrong = judge_agreed(request, Some(plan), "cycle-log", checklist);
        assert!(!wrong.accepted, "{}", wrong.summary);
        assert!(
            !wrong.summary.contains("calendar"),
            "the plan is not read back: {}",
            wrong.summary
        );
        let chess = "a chess game that enforces legal moves and detects checkmate";
        let right = "fn legal_moves() {}\nfn is_checkmate() -> bool { false }\nfn enforce() {}";
        assert!(judge_agreed(chess, Some("a vague plan"), "chess", right).accepted);
        // A plan of one line vouches for nothing.
        assert!(!judge_agreed(request, Some("a period calendar"), "cycle-log", source).accepted);
    }

    /// A behaviour found only in part never vouches for the subject: a
    /// checklist that calls `.split()` is not "a tip calculator that splits
    /// the bill".
    /// K-1562: one word found is not a behaviour served. "reset" is in any
    /// app with a button, so "a countdown timer with start and reset" was
    /// accepted for a chess game because its board resets.
    #[test]
    fn a_one_word_behaviour_never_vouches_for_the_subject() {
        let chess = "struct Board { squares: [Piece; 64] }\n\
                     fn reset(board: &mut Board) {}\nfn legal_moves(board: &Board) {}";
        let verdict = judge("a countdown timer with start and reset", "timer", chess);
        assert!(!verdict.accepted, "{verdict:?}");
        // A real timer is still accepted on the same words.
        let timer = "struct Countdown { left: Duration, running: bool }\n\
                     fn start(t: &mut Countdown) {}\nfn reset(t: &mut Countdown) {}\n\
                     fn draw_timer(t: &Countdown) {}";
        assert!(judge("a countdown timer with start and reset", "timer", timer).accepted);
    }

    #[test]
    fn a_half_found_behaviour_never_vouches_for_the_subject() {
        let request = "a tip calculator that splits the bill";
        let checklist =
            "fn draw_rows() {}\nfn add_item(text: &str) { for w in text.split(' ') {} }";
        assert!(!judge(request, "x", checklist).accepted);
        let right = "fn tip_percent() -> f64 { 0.15 }\nfn calculator() {}\nfn split_bill(bill: f64, people: u32) {}";
        assert!(judge(request, "x", right).accepted);
    }

    /// K-955: a trading terminal that draws everything asked for, in code
    /// that spells it the programmer's way, is the app that was asked for;
    /// and a checklist is still not a chess game.
    #[test]
    fn code_spellings_and_looks_do_not_fail_a_finished_app() {
        let request = "A professional trading terminal in a dark theme, as polished as \
                       Bloomberg or TradingView. Left: a watchlist of 12 tickers with price, \
                       daily change in percent, and a tiny sparkline each. Center: a large \
                       candlestick chart with volume bars underneath, two moving averages, \
                       and an open positions table with profit and loss in green and red.";
        let source = "struct Ticker { price: f64, change_pct: f64, history: Vec<f64> }\n\
                      struct Candle { open: f64, high: f64, low: f64, close: f64, vol: f64 }\n\
                      fn draw_spark_x(t: &Ticker) {}\nfn draw_chart(c: &[Candle]) { draw_bars(); }\n\
                      fn draw_bars() {}\nfn sma(n: usize) -> f64 { 0.0 }\nfn moving_line() {}\n\
                      struct Position { pnl: f64 }\nfn draw_watchlist() {}\nconst GREEN: u32 = 1;\n\
                      const RED: u32 = 2;\nfn draw_positions_table() {}\nfn open_trading_terminal() {}\n\
                      const DARK: u32 = 0; // tickers 12";
        let verdict = judge(request, "terminal", source);
        assert!(verdict.accepted, "{}", verdict.summary);
        assert!(names_whole("let spark_x = 1;", "spark"));
        assert!(names_whole("struct candles;", "candle"));
        assert!(!names_whole("struct checklist;", "check"));
        assert!(!names_whole("let volatility = 1;", "vol"));
        let wrong = judge(
            "a chess game that enforces legal moves and detects checkmate",
            "chess",
            "struct Checklist { items: Vec<String> }\nfn check_item() {}",
        );
        assert!(!wrong.accepted, "{}", wrong.summary);
        assert!(is_comparison_clause(
            "as polished as Bloomberg or TradingView."
        ));
        assert!(!is_comparison_clause("as soon as the timer ends, ring"));
    }

    /// K-1320: Studio's "Fix with AI" sends the compiler's own words; a
    /// repaired app that builds is accepted, whatever those words were.
    #[test]
    fn a_build_repair_is_judged_by_the_build_not_the_compilers_words() {
        let request =
            "Fix this build error in src/lib.rs at line 1: expected one of `!` or `::`, found `is`";
        assert!(is_repair_request(request));
        let verdict = judge(request, "bin-labels", "fn main() { let items = 3; }");
        assert!(verdict.accepted, "{}", verdict.summary);
        assert!(is_repair_request(
            "make it build again, error[E0425] in lib.rs"
        ));
    }

    /// Narrow: a fix that names behaviour is still judged by its words, so
    /// an untouched app does not pass a request for a change.
    #[test]
    fn a_behaviour_fix_is_still_judged_by_what_it_asks_for() {
        assert!(!is_repair_request(
            "Fix the save button so it remembers the shopping list"
        ));
        assert!(!is_repair_request("Add a build number to the footer"));
        let verdict = judge(
            "Fix the save button so it remembers the shopping list",
            "notes",
            "fn draw() { let title = 1; }",
        );
        assert!(!verdict.accepted, "{}", verdict.summary);
    }

    use super::*;

    /// A time converter that does almost everything asked but has no way to
    /// type a time is told exactly that -- "input" -- not accused over the
    /// whole sentence, and never over how the person talked ("simply",
    /// "tells", "write"). The words of a real Studio request (2026-11-02).
    #[test]
    fn a_near_miss_names_only_what_seems_missing() {
        let request = "make a nice app which simply tells me time convertion from SF local time \
                       to Mumbai local time with date write \"made for Asha\" like I can input \
                       local SF time";
        let steppers = "fn converter(local_time: Time) -> Time { mumbai(local_time) } \
                        fn draw_date(date: Date) {} const FOOTER: &str = \"made for Asha\";";
        // The app it built: converts, dates, the credit -- but no typed
        // input. Accepted, with the one thing worth checking named.
        let verdict = judge(request, "time", steppers);
        assert!(verdict.accepted, "{verdict:?}");
        let detail = &verdict.requirements[0].detail;
        assert!(detail.ends_with("worth checking: input"), "{verdict:?}");
        for word in ["simply", "tells", "write", "convertion"] {
            assert!(
                !detail.contains(word),
                "{word} is how it was asked, not what is missing: {verdict:?}"
            );
        }
        // With a typed input there is nothing to check.
        let typed = format!("{steppers} fn on_input(text: &str) {{}}");
        let served = judge(request, "time", &typed);
        assert!(
            served.accepted && !served.requirements[0].detail.contains("worth checking"),
            "{served:?}"
        );
        // Half of it: built, and said softly with only the missing words.
        let half = judge(
            request,
            "time",
            "fn mumbai_clock(local: Time) {} fn draw_time() {}",
        );
        assert!(!half.accepted, "{half:?}");
        assert!(
            half.summary
                .starts_with("part of what you asked for may be missing: "),
            "{half:?}"
        );
        assert!(!half.summary.contains("make a nice app"), "{half:?}");
        // And an app about something else is still called that.
        let other = judge(request, "time", "fn add_item(list: &mut Vec<String>) {}");
        assert!(
            other.summary.starts_with("the app does not do this"),
            "{other:?}"
        );
    }

    /// The E4 case, exactly: a chess request answered with a checklist. This
    /// is the false positive the whole module exists to stop, and it is the
    /// first thing tested. Test 1635.
    #[test]
    fn a_checklist_does_not_pass_as_a_chess_game() {
        // The real generated checklist source, in the shape that matters:
        // items, checkboxes, a saved list. No chess anywhere.
        let checklist = r#"
            struct Item { text: String, done: bool }
            fn toggle(items: &mut Vec<Item>, index: usize) { items[index].done = !items[index].done; }
            fn save(items: &[Item]) { store_kv_set("items", &encode(items)); }
        "#;
        let verdict = judge(
            "a chess game that enforces legal moves and detects checkmate",
            "chess-game",
            checklist,
        );
        assert!(
            !verdict.accepted,
            "a checklist was accepted as chess: {verdict:?}"
        );
        assert!(
            !verdict.failures().is_empty(),
            "the failure must name what is missing"
        );
        assert!(
            verdict.summary.contains("does not do this"),
            "summary must say what is missing, got: {}",
            verdict.summary
        );
    }

    /// K-880: a correct talking timer, written first-try by an agent, was
    /// called "not what you asked for" because a period did not end a clause
    /// and "show the countdown big on screen too" was judged as code. The
    /// fixture is that app's real source. A checklist answering the same
    /// request must still fail: the fix sets aside presentation, never
    /// behaviour.
    #[test]
    fn a_correct_timer_passes_and_a_checklist_still_fails_the_timer_request() {
        let request = "A kitchen timer that talks. Pick the minutes with plus and minus \
                       buttons, press Start, and it says out loud how many minutes are left \
                       each minute, then says Time is up at the end. Show the countdown big \
                       on screen too.";
        let timer = include_str!("../tests/fixtures/k880-talking-timer.rs");
        let verdict = judge(request, "kitchen-timer", timer);
        assert!(verdict.accepted, "the real timer: {verdict:?}");

        let checklist = r#"
            struct Item { text: String, done: bool }
            fn toggle(items: &mut Vec<Item>, index: usize) { items[index].done = !items[index].done; }
            fn save(items: &[Item]) { store_kv_set("items", &encode(items)); }
        "#;
        let verdict = judge(request, "kitchen-timer", checklist);
        assert!(!verdict.accepted, "a checklist is not a timer: {verdict:?}");
    }

    /// The starter that prints `replace me` cannot pass a dashboard request.
    /// Test 1634.
    #[test]
    fn an_unchanged_starter_does_not_pass_a_dashboard_request() {
        let starter = r#"
            fn main() { println!("replace me"); }
        "#;
        let verdict = judge(
            "a dashboard showing live stock prices with a chart",
            "stock-dashboard",
            starter,
        );
        assert!(
            !verdict.accepted,
            "the untouched starter was accepted: {verdict:?}"
        );
    }

    /// A comment-only edit changes the bytes and nothing else. It must not
    /// satisfy a functional request. Test 1625.
    #[test]
    fn a_comment_only_edit_does_not_satisfy_a_functional_request() {
        let before = r#"fn main() { println!("replace me"); }"#;
        let after = r#"
            // an image editor with layers and undo
            fn main() { println!("replace me"); }
        "#;
        let request = "an image editor with layers and undo";
        // The comment mentions the very words, so a naive text search passes
        // it. Comments are stripped before judging for exactly this reason.
        assert!(
            !judge(request, "image-editor", after).accepted,
            "a comment naming the feature must not count as implementing it"
        );
        assert!(!judge(request, "image-editor", before).accepted);
    }

    /// An app that really does serve the request passes. Without this the
    /// module could pass its other tests by always failing.
    #[test]
    fn a_real_word_counter_passes_a_word_counter_request() {
        let source = r#"
            fn count_words(text: &str) -> BTreeMap<String, usize> {
                let mut counts = BTreeMap::new();
                for word in text.split_whitespace() {
                    *counts.entry(word.to_lowercase()).or_insert(0) += 1;
                }
                counts
            }
            fn most_frequent(counts: &BTreeMap<String, usize>) -> Vec<(String, usize)> { .. }
        "#;
        let verdict = judge(
            "count the words in a file and show the most frequent ones",
            "word-counter",
            source,
        );
        assert!(
            verdict.accepted,
            "a real word counter was rejected: {verdict:?}"
        );
    }

    /// A real chess implementation passes the same request the checklist
    /// failed, which is what makes the first test a test of the app rather
    /// than of the request's wording.
    #[test]
    fn a_real_chess_game_passes_the_chess_request() {
        let source = r#"
            enum Piece { Pawn, Knight, Bishop, Rook, Queen, King }
            fn legal_moves(board: &Board, from: Square) -> Vec<Square> { .. }
            fn is_checkmate(board: &Board, side: Color) -> bool { .. }
            fn enforce(board: &mut Board, mv: Move) -> Result<(), Illegal> { .. }
        "#;
        let verdict = judge(
            "a chess game that enforces legal moves and detects checkmate",
            "chess-game",
            source,
        );
        assert!(verdict.accepted, "real chess was rejected: {verdict:?}");
    }

    /// Every requirement gets a verdict. Nothing is left absent and read as
    /// success. Test 1638.
    #[test]
    fn every_requirement_gets_a_verdict() {
        let request = "a timer that counts down and beeps when it finishes";
        let reqs = requirements(request);
        assert!(reqs.len() >= 2, "clauses should split: {reqs:?}");
        let verdict = judge(request, "timer", "fn main() {}");
        assert_eq!(
            verdict.requirements.len(),
            reqs.len(),
            "every requirement must carry a verdict"
        );
        for v in &verdict.requirements {
            assert_ne!(v.detail, "", "a verdict without a reason is not a verdict");
        }
    }

    /// Requirement IDs are stable: the same request yields the same IDs, so a
    /// revision's verdicts can be compared against the previous ones.
    #[test]
    fn requirement_ids_are_stable_for_the_same_request() {
        let request = "a notes app that saves to disk and searches by tag";
        let first = requirements(request);
        let second = requirements(request);
        assert_eq!(first, second);
        assert_eq!(first[0].id, "req-1");
    }

    /// The app's name is not evidence about the app. The name is derived from
    /// the request, so letting it count would mean a checklist called
    /// `chess-game` vouches for itself -- which is how the first requirement
    /// of the chess case passed before this was fixed.
    #[test]
    fn the_apps_name_is_not_evidence_of_what_it_does() {
        let checklist = "struct Item { text: String, done: bool }";
        let named = judge("a chess game", "chess-game", checklist);
        let unnamed = judge("a chess game", "app", checklist);
        assert_eq!(
            named.requirements[0].outcome, unnamed.requirements[0].outcome,
            "naming the app after the request must not change the verdict"
        );
        assert_eq!(named.requirements[0].outcome, Outcome::Fail);
    }

    /// The subject-clause rule must never rescue an app that failed a
    /// behaviour. It exists so correct code that never says its own subject
    /// still passes -- not so a wrong app passes on one matching word.
    #[test]
    fn the_subject_rule_never_rescues_a_failed_behaviour() {
        // Says "chess" and "game" everywhere, implements neither behaviour.
        let fake = r#"
            struct ChessGame { items: Vec<String> }
            fn game_name() -> &'static str { "chess game" }
        "#;
        let verdict = judge(
            "a chess game that enforces legal moves and detects checkmate",
            "chess-game",
            fake,
        );
        assert!(
            !verdict.accepted,
            "matching the subject must not carry the behaviours: {verdict:?}"
        );
    }

    /// When the subject is all the request said, it must be found. There is
    /// no behaviour clause to stand in for it.
    #[test]
    fn a_subject_only_request_must_match_the_subject() {
        let checklist = "struct Item { text: String, done: bool }";
        assert!(!judge("a chess game", "chess-game", checklist).accepted);
    }

    /// The real generated checklist, judged against a spread of requests.
    ///
    /// The hand-written fixtures above prove the rule; this proves it against
    /// the source the pipeline actually produces. It guards both directions at
    /// once: a request the checklist genuinely serves must pass, and every
    /// request it does not must fail. A checker that only ever said no would
    /// pass the false-positive tests and fail here.
    #[test]
    fn the_real_generated_checklist_is_judged_correctly() {
        let request = crate::AppRequest::checklist("list");
        let app = crate::generate(&request, "..").expect("generate");
        let source: String = app
            .files
            .iter()
            .filter(|f| f.path.ends_with(".rs") && !f.path.ends_with("bindings.rs"))
            .map(|f| f.contents.clone())
            .collect::<Vec<_>>()
            .join("\n");
        assert!(!source.is_empty(), "no source generated");

        // What a checklist really is. These must pass.
        for req in [
            "a checklist app where I can add items and check them off",
            "a todo list that saves my items",
        ] {
            let verdict = judge(req, "app", &source);
            assert!(
                verdict.accepted,
                "the checklist should serve {req:?}: {verdict:?}"
            );
        }

        // What it is not. These are the E4 false positives and their kin, and
        // every one of them must fail.
        for req in [
            "a chess game that enforces legal moves and detects checkmate",
            "a dashboard showing live stock prices with a chart",
            "an image editor with layers and undo",
            "a maze game you can walk through with arrow keys",
        ] {
            let verdict = judge(req, "app", &source);
            assert!(
                !verdict.accepted,
                "the checklist was accepted as {req:?}: {verdict:?}"
            );
        }
    }

    /// The noise list is hand-formatted (rustfmt is told to leave it alone, or
    /// it becomes one word per line), so nothing checks it for a slip. This
    /// does: every entry a single lowercase word, no duplicates, and none of
    /// the words an app really implements.
    #[test]
    fn the_noise_list_is_well_formed() {
        let mut seen = std::collections::BTreeSet::new();
        for word in NOISE {
            assert!(
                !word.contains(char::is_whitespace),
                "{word:?} is not a single word"
            );
            assert_eq!(*word, word.to_lowercase(), "{word:?} is not lowercase");
            assert!(seen.insert(*word), "{word:?} is in the list twice");
        }
        // Words a real app implements must never be discarded as noise, or an
        // app that does nothing would pass a request that named them.
        for real in [
            "items",
            "list",
            "chess",
            "checkmate",
            "undo",
            "layers",
            "chart",
        ] {
            assert!(
                !NOISE.contains(&real),
                "{real:?} is real behaviour, not noise"
            );
        }
    }

    /// A request with nothing concrete in it is not accepted by default --
    /// absence of evidence must not read as evidence.
    /// K-914, from a real Claude build: the app starts from the attached
    /// CSV's categories (baked into its code) and shows the attached logo.
    /// It was judged "the app has nothing about attached, csv".
    #[test]
    fn words_that_point_at_an_attachment_are_not_features() {
        let request = "a budget tracker that starts with the categories and budgets in my \
                       attached CSV, shows the attached logo at the top, lets me add expenses \
                       and shows how much is left in each category";
        let source = r#"
            const CATEGORIES: &[(&str, u32)] = &[("Rent", 1200), ("Groceries", 400)];
            struct Budget { category: String, limit: u32, spent: u32 }
            fn draw_logo(image: &Image) { .. }
            fn add_expense(budgets: &mut [Budget], category: usize, amount: u32) { .. }
            fn left(b: &Budget) -> i64 { b.limit as i64 - b.spent as i64 }
            fn start_tracker() { .. }
        "#;
        let verdict = judge(request, "budget-tracker", source);
        assert!(
            verdict.accepted,
            "a correct app built from the attachments failed: {verdict:?}"
        );
        // "CSV" as a feature, with no attachment word before it, is still asked for.
        let export = judge(
            "an expense list that exports a CSV",
            "x",
            "fn add_expense() {} fn list() {}",
        );
        assert!(
            !export.accepted,
            "an export request with no CSV anywhere in the app must still fail: {export:?}"
        );
    }

    /// K-916, from a real Codex build: a converter that shows every unit
    /// together, judged "the app has nothing about others, once".
    #[test]
    fn one_clause_of_ordinary_words_does_not_sink_a_correct_app() {
        let request = "a cooking converter: type an amount, pick from cups, tablespoons, \
                       teaspoons, grams and millilitres, and see all the others at once, with \
                       flour, sugar and butter as ingredient choices";
        let source = r#"
            enum Unit { Cups, Tablespoons, Teaspoons, Grams, Millilitres }
            enum Ingredient { Flour, Sugar, Butter }
            struct Converter { amount: f64, unit: Unit, ingredient: Ingredient }
            fn convert(c: &Converter, to: Unit) -> f64 { .. }
            fn cooking_amount_typed(text: &str) -> Option<f64> { .. }
        "#;
        let verdict = judge(request, "converter", source);
        assert!(verdict.accepted, "{verdict:?}");
        assert!(
            verdict.summary.contains("others at once"),
            "the unconfirmed part is still named, so the person knows what to try: {}",
            verdict.summary
        );
        // And a checklist is still not a cooking converter.
        let checklist = r#"
            struct Item { text: String, done: bool }
            fn toggle(items: &mut Vec<Item>, index: usize) { items[index].done = !items[index].done; }
            fn save(items: &[Item]) { store_kv_set("items", &encode(items)); }
        "#;
        assert!(!judge(request, "converter", checklist).accepted);
    }

    #[test]
    fn a_kind_of_app_is_told_apart_by_what_kind() {
        // Measured on the founder's own Studio builds: "make something like
        // a chess game" accepted 13 other apps, every game among them on
        // `game` alone (K-1530).
        let request = "make something like a chess game";
        let platformer = "struct GameState { player_x: f32 } fn draw_interface() {}";
        let chess = "struct Board { squares: [Piece; 64] } fn chess_move() {}";
        assert!(!judge(request, "x", platformer).accepted);
        assert!(judge(request, "x", chess).accepted);
        // A game request of nothing else is still served by a game.
        assert!(judge("make a game", "x", platformer).accepted);
    }

    #[test]
    fn a_term_is_found_as_a_word_not_inside_another() {
        // `face` was found inside `interface`, `tree` inside `street`.
        let request = "make a cartoon face";
        assert!(!judge(request, "x", "fn draw_interface() { let street = 1; }").accepted);
        assert!(judge(request, "x", "fn draw_cartoon(face: Face) {}").accepted);
        // CamelCase and SHOUTING names are split the way they are written.
        assert!(judge(request, "x", "struct CartoonFace; const FACE_W: u32 = 3;").accepted);
    }

    #[test]
    fn what_an_app_is_compared_with_proves_nothing_when_absent() {
        // No code spells Figma or road fighter; the code it was compared
        // with counts when present and is never read back as missing.
        let request = "make an app which looks like road fighter nes game, which I can play";
        let racer = "fn draw_road() {} fn play() {}";
        assert!(judge(request, "x", racer).accepted);
        // "like I can input" asks for the input; it compares with nothing.
        assert!(compared_terms("like I can input local SF time").is_empty());
        assert_eq!(
            compared_terms("A design tool like Figma"),
            vec!["figma".to_string()]
        );
    }

    #[test]
    fn every_interface_word_is_in_most_reference_apps() {
        // API_WORDS is a measurement, not a guess: each is in the code of
        // at least half the reference apps. Skipped where apps/ is absent.
        let apps = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../apps");
        let Ok(entries) = std::fs::read_dir(&apps) else {
            return;
        };
        let mut codes = Vec::new();
        for app in entries.flatten() {
            let mut code = String::new();
            let mut pending = vec![app.path().join("src")];
            while let Some(dir) = pending.pop() {
                for entry in std::fs::read_dir(&dir).into_iter().flatten().flatten() {
                    let path = entry.path();
                    if path.is_dir() {
                        pending.push(path);
                    } else if path.extension().is_some_and(|e| e == "rs")
                        && path.file_name().is_some_and(|n| n != "bindings.rs")
                    {
                        code.push_str(&std::fs::read_to_string(&path).unwrap_or_default());
                    }
                }
            }
            if !code.is_empty() {
                codes.push(code_words(&strip_comments(&code)));
            }
        }
        assert!(codes.len() >= 40, "only {} reference apps", codes.len());
        for word in API_WORDS {
            let with = codes.iter().filter(|c| mentions(c, word)).count();
            assert!(
                with * 2 >= codes.len(),
                "{word} is in {with} of {} reference apps",
                codes.len()
            );
        }
    }

    #[test]
    fn a_contentless_request_is_checked_by_using_the_app() {
        // "make a amazing app" names nothing an app could be held to, so
        // no app is wrong for it; refusing one told a real person their
        // app was not what they asked for (K-1530).
        let verdict = judge("make me an app", "thing", "fn main() {}");
        assert!(verdict.accepted, "{verdict:?}");
        assert_eq!(verdict.summary, "the request is checked by using the app");
        // A request that names something is still held to it.
        assert!(!judge("make me a chess game", "thing", "fn main() {}").accepted);
    }

    /// A manifest that makes the request impossible is not a finished build.
    ///
    /// The exact case from a real user's report: his request named an API,
    /// his source mentioned url/method/headers/body so every requirement
    /// passed, and the manifest confined the app to 127.0.0.1. The build
    /// reported success for an app that could never do the job (K-759).
    #[test]
    fn a_localhost_only_manifest_cannot_serve_a_request_about_an_api() {
        // His request and his manifest, verbatim from the report.
        let request = "an API playground: set a URL, method, headers and \
                       body, send the request, and show the status, timing \
                       and pretty-printed response";
        let manifest = r#"
[[capabilities]]
cap = "ui.window:create"
[[capabilities]]
cap = "net.connect:127.0.0.1:*"
"#;
        let said = manifest_cannot_serve(request, manifest)
            .expect("an API app locked to localhost must be reported");
        assert!(
            said.contains("only reach your own computer"),
            "it must say what is wrong in plain words: {said}"
        );
        assert!(
            said.contains("127.0.0.1"),
            "and name the capability that does it: {said}"
        );

        // A real host is fine, and must not be reported.
        let ok = manifest.replace("127.0.0.1:*", "api.github.com:443");
        assert_eq!(
            manifest_cannot_serve(request, &ok),
            None,
            "an app that declared a real host is not broken"
        );

        // Somebody who ASKED for localhost gets what they asked for.
        assert_eq!(
            manifest_cannot_serve("a tool that posts to localhost:3000", manifest),
            None,
            "a request that names localhost is served by a localhost manifest"
        );

        // An app with no network at all is a different thing entirely, and
        // saying this on every calculator would be noise nobody reads.
        assert_eq!(
            manifest_cannot_serve(request, "[[capabilities]]\ncap = \"ui.window:create\""),
            None,
            "no network declared is not the same as network confined"
        );

        // And a request with nothing outward about it is left alone even
        // when it is local-only, because that is a normal app.
        assert_eq!(
            manifest_cannot_serve("a timer that counts down", manifest),
            None,
            "a local app with a local manifest is correct, not a failure"
        );
    }
}
