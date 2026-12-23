#!/usr/bin/env python3
"""The privacy page names everything the usage counter sends (K-1093).

krate.tech/privacy/ promises to say what Krate sends. The usage counter lives
in crates/cli/src/usage.rs and the hub's side of it in cloud/worker/src/index.js
(`async function usage`), and the page drifted from both: it listed three
actions when the code sent four, left out three fields and every way to turn
counting off but one, and said the first run "prints one line" when it asks a
question. Nobody noticed for two months, because nothing compared them.

This reads the code, not a list kept beside it:

- every action word `Action::as_str` sends is named in the page's usage
  section, and the hub accepts exactly that set;
- every field `record_with` writes into the JSON body has its wording on the
  page, and a field this check has no wording for fails until someone writes
  that wording (so a new field cannot ship unnamed);
- every failure reason `OpenFailure::as_str` sends is named, and the hub's
  closed list matches;
- every environment switch `opted_out` honours, `krate telemetry off|on`, and
  an organisation's `[usage] counting = false` are named;
- a first run that asks `[Y/n]` is described as asking, never as a notice;
- the first-run question itself (`QUESTION` in usage.rs) names every action
  and every field that is sent, so a person knows what they agree to (K-1539);
- what the hub adds (home or cloud network) is named, and anything the hub
  reads from the body that the CLI does not send stays unsent.

    python3 scripts/check-privacy-page.py
    python3 scripts/check-privacy-page.py --page /tmp/old-privacy.html
    python3 scripts/check-privacy-page.py --self-test
"""

import argparse
import html
import pathlib
import re
import sys
import tempfile

ROOT = pathlib.Path(__file__).resolve().parents[1]
PAGE = ROOT / "docs/landing/privacy/index.html"
USAGE = ROOT / "crates/cli/src/usage.rs"
HUB = ROOT / "cloud/worker/src/index.js"

# The words the page uses for each JSON field usage.rs sends. A field missing
# here is a failure on purpose: a new field needs wording before it ships.
FIELD_PHRASES = {
    "id": "random id",
    "version": "krate version",
    "os": "operating system",
    "action": "fixed set of actions",
    "ai": "whether an ai wrote",
    "ok": "whether it worked",
    "why": "one word for why",
}

# The words the first-run question uses for each field. Shorter than the
# page's, since it fits a terminal; a field missing here fails the same way.
QUESTION_PHRASES = {
    "id": "random id",
    "version": "the version",
    "os": "operating system",
    "action": "installs, makes, opens and publishes",
    "ai": "whether an ai wrote",
    "ok": "whether it worked",
    "why": "one word for why",
}

# Fields the hub reads from the body that no Krate client sends today. They
# need no wording while that stays true; the check fails the day usage.rs
# starts sending one.
HUB_READS_UNSENT = {"app"}


def block(src, start, opener="{", closer="}"):
    """The text of the brace block that begins at the first `opener` after
    `start`, or "" when `start` is not found."""
    at = src.find(start)
    if at < 0:
        return ""
    open_at = src.find(opener, at)
    if open_at < 0:
        return ""
    depth = 0
    for i in range(open_at, len(src)):
        if src[i] == opener:
            depth += 1
        elif src[i] == closer:
            depth -= 1
            if depth == 0:
                return src[open_at:i + 1]
    return src[open_at:]


def usage_facts(rs):
    """What usage.rs sends and honours, read from its source."""
    actions = re.findall(r'Action::\w+\s*=>\s*"([a-z-]+)"', block(rs, "impl Action"))
    reasons = re.findall(r'OpenFailure::\w+\s*=>\s*"([a-z-]+)"', block(rs, "impl OpenFailure"))
    # The JSON body is written in `event_body` (K-1539 moved it out of
    # `record_with` so a test can read it); either shape is read.
    body = block(rs, "fn event_body") or block(rs, "pub fn record_with")
    # Its format string's `{{` makes the braces uneven, so the block runs on
    # past the function; stop it at the next item, or a later json! (such as
    # `krate telemetry --json`) reads as fields that are sent.
    body = re.split(r"\n(?:pub )?(?:fn|const|struct|enum|impl) ", body)[0]
    fields = re.findall(r'"([a-z_]+)":', body)
    opted = block(rs, "fn opted_out")
    switches = re.findall(r'var_os\("([A-Z_]+)"\)', opted)
    telemetry = block(rs, "pub fn telemetry_command")
    # `krate telemetry` matches on the state twice (record, then say), so
    # each state is counted once.
    states = list(dict.fromkeys(re.findall(r'^\s*"([a-z]+)"\s*=>', telemetry, re.M)))
    return {
        "actions": actions,
        "reasons": reasons,
        "fields": list(dict.fromkeys(fields)),
        "switches": switches,
        "states": states,
        "org_switch": "counting_allowed" in opted,
        "question": question_text(rs),
        "asks": "[y/n]" in question_text(rs) or "[Y/n]" in block(rs, "fn announce_once"),
    }


def question_text(rs):
    """The first-run question as one lowercase line of words: the
    `QUESTION` const's string pieces joined, terminal line breaks dropped."""
    m = re.search(r"const QUESTION: &str = (.*?);\n", rs, re.S)
    if not m:
        return ""
    pieces = re.findall(r'"((?:[^"\\]|\\.)*)"', m.group(1))
    text = " ".join(piece.replace("\\n", " ") for piece in pieces)
    return re.sub(r"\s+", " ", text).strip().lower()


def hub_facts(js):
    """What the hub's /usage handler accepts and adds."""
    body = block(js, "async function usage(")

    def words(name):
        m = re.search(r"const %s = \[([^\]]*)\]" % name, body)
        return re.findall(r'"([a-z-]+)"', m.group(1)) if m else []

    return {
        "actions": words("actions"),
        "reasons": words("reasons"),
        "reads": sorted(set(re.findall(r"event\.(\w+)", body))),
        "net": "netOf(request)" in body,
        "found": bool(body),
    }


def usage_section(page_html):
    """The page's usage section as plain lowercase text."""
    m = re.search(r'<h2 id="usage">(.*?)(?=<h2\b|</article>)', page_html, re.S)
    if not m:
        return ""
    text = re.sub(r"<[^>]+>", " ", m.group(1))
    return re.sub(r"\s+", " ", html.unescape(text)).strip().lower()


def named(text, word):
    return re.search(r"(?<![a-z0-9-])%s(?![a-z0-9-])" % re.escape(word.lower()), text) is not None


def sentence(text, phrase):
    """The sentence of `text` holding `phrase`, or "". A word counts as an
    action only where the page lists the actions: "your install" elsewhere in
    the section is the noun, and the page listed make, open and publish while
    using it that way (K-1093)."""
    at = text.find(phrase)
    if at < 0:
        return ""
    start = text.rfind(". ", 0, at)
    end = text.find(". ", at)
    return text[start + 2 if start >= 0 else 0:end if end >= 0 else len(text)]


def check(page_path=PAGE, usage_path=USAGE, hub_path=HUB):
    """Every way the page and the counter disagree, as sentences."""
    problems = []
    rs = pathlib.Path(usage_path).read_text(encoding="utf-8")
    js = pathlib.Path(hub_path).read_text(encoding="utf-8")
    text = usage_section(pathlib.Path(page_path).read_text(encoding="utf-8"))
    cli = usage_facts(rs)
    hub = hub_facts(js)

    if not text:
        return ['the privacy page has no <h2 id="usage"> section']
    if not cli["actions"] or not cli["fields"]:
        return ["could not read the actions or fields from %s: did usage.rs change shape?" % usage_path]
    if not hub["found"]:
        return ["could not find `async function usage(` in %s" % hub_path]

    actions_said = sentence(text, FIELD_PHRASES["action"])
    for word in cli["actions"]:
        if not named(actions_said, word):
            problems.append(f"usage.rs sends the action `{word}`, which the page's list of actions does not name")
    for field in cli["fields"]:
        phrase = FIELD_PHRASES.get(field)
        if phrase is None:
            problems.append(
                f"usage.rs sends the field `{field}`, which this check has no wording for: "
                f"say on the privacy page what it is, then add it to FIELD_PHRASES")
        elif phrase not in text:
            problems.append(f"usage.rs sends `{field}`; the page should say \"{phrase}\"")
    reasons_said = sentence(text, FIELD_PHRASES["why"])
    for word in cli["reasons"]:
        if not named(reasons_said, word):
            problems.append(f"usage.rs sends the failure reason `{word}`, which the page does not name")
    for name in cli["switches"]:
        if name not in text.upper():
            problems.append(f"usage.rs honours `{name}`, which the page does not name")
    for state in cli["states"]:
        if f"krate telemetry {state}" not in text:
            problems.append(f"`krate telemetry {state}` works, and the page does not name it")
    if cli["org_switch"] and "[usage] counting = false" not in text:
        problems.append("an organisation's `[usage] counting = false` is honoured and not named")
    question = cli["question"]
    if not question:
        problems.append("could not find `const QUESTION` in usage.rs: the first-run question cannot be checked")
    else:
        for word in cli["actions"]:
            if not named(question, word) and word not in question:
                problems.append(f"usage.rs sends the action `{word}`, which the first-run question does not name")
        for field in cli["fields"]:
            phrase = QUESTION_PHRASES.get(field)
            if phrase is None:
                problems.append(
                    f"usage.rs sends the field `{field}`, which the first-run question has no words for: "
                    f"say it in QUESTION, then add it to QUESTION_PHRASES")
            elif phrase not in question:
                problems.append(f"usage.rs sends `{field}`; the first-run question should say \"{phrase}\"")
        if "krate telemetry off" not in question:
            problems.append("the first-run question does not say how to turn counting off (`krate telemetry off`)")
    if cli["asks"]:
        if "prints one line" in text or not re.search(r"\basks\b", text):
            problems.append("the first run asks [Y/n]; the page must say it asks, not that it prints a line")

    if sorted(hub["actions"]) != sorted(cli["actions"]):
        problems.append(f"the hub accepts actions {hub['actions']} and usage.rs sends {cli['actions']}")
    if sorted(hub["reasons"]) != sorted(cli["reasons"]):
        problems.append(f"the hub accepts reasons {hub['reasons']} and usage.rs sends {cli['reasons']}")
    for read in hub["reads"]:
        if read in FIELD_PHRASES or read in cli["fields"]:
            continue
        if read in HUB_READS_UNSENT:
            continue
        problems.append(f"the hub stores `{read}` from the body; name it on the page or add it to HUB_READS_UNSENT")
    for read in HUB_READS_UNSENT:
        if read in cli["fields"] and read not in FIELD_PHRASES:
            problems.append(f"usage.rs now sends `{read}`; it is no longer unsent")
    if hub["net"] and "cloud network" not in text:
        problems.append("the hub adds home or cloud network to each event, and the page does not say so")
    return problems


def self_test():
    """Run the real check on real files, then on copies with one hazard
    each, and insist each copy is caught for the reason it carries."""
    real = check()
    assert real == [], f"the real page should pass: {real}"

    rs = USAGE.read_text(encoding="utf-8")
    js = HUB.read_text(encoding="utf-8")
    page = PAGE.read_text(encoding="utf-8")

    # The page as it stood before K-1093 was fixed: three actions, no ai/ok/
    # why, only KRATE_NO_USAGE, and "prints one line".
    old_section = (
        '<h2 id="usage">Anonymous usage counting</h2><p>The Krate tool counts how many '
        "people use it. What is sent: a random id generated on your machine, the Krate "
        "version, the operating system name, and which of a fixed set of actions happened "
        "(make, open, publish). Deleting the file makes your install a new anonymous one. "
        "The first run prints one line explaining this. Our server "
        "also notes a home connection or a cloud network. Turn it off with "
        "<code>KRATE_NO_USAGE=1</code>.</p><h2 id=\"next\">x</h2>")

    with tempfile.TemporaryDirectory() as tmp:
        tmp = pathlib.Path(tmp)

        def run(page_text=page, rs_text=rs, js_text=js):
            p, u, h = tmp / "page.html", tmp / "usage.rs", tmp / "index.js"
            p.write_text(page_text, encoding="utf-8")
            u.write_text(rs_text, encoding="utf-8")
            h.write_text(js_text, encoding="utf-8")
            return check(p, u, h)

        def caught(problems, needle, why):
            assert any(needle in p for p in problems), f"{why}: expected `{needle}` in {problems}"

        old = run(page_text=old_section)
        for needle in ("`install`", "`ai`", "`ok`", "`why`", "`refused`", "`DO_NOT_TRACK`",
                       "krate telemetry off", "counting = false", "asks [Y/n]"):
            caught(old, needle, "the pre-K-1093 page")

        # A new action in usage.rs, unnamed on the page and unknown to the hub.
        assert 'Action::Publish => "publish",' in rs, "fixture anchor moved"
        more = rs.replace('Action::Publish => "publish",',
                          'Action::Publish => "publish",\n            Action::Share => "share",', 1)
        new_action = run(rs_text=more)
        caught(new_action, "action `share`", "a new action")
        caught(new_action, "the hub accepts actions", "a new action the hub drops")

        # The question as it stood before K-1539: make/open/publish only,
        # no ai, ok or why, and no way to turn it off.
        q_anchor = "  Krate counts installs, makes, opens and publishes. Each sends a random id,\\n"
        assert q_anchor in rs, "question fixture anchor moved"
        old_q = rs.replace(q_anchor, "  Krate counts which of make/open/publish happened,\\n", 1)
        old_q = old_q.replace("whether an AI wrote the app, whether", "and", 1)
        old_q = old_q.replace("it worked, and if not, one word for why.", "nothing else.", 1)
        old_q = old_q.replace("Turn it off any time with `krate telemetry off`. ", "", 1)
        asked = run(rs_text=old_q)
        for needle in ("first-run question does not name", "should say \"whether an ai wrote\"",
                       "should say \"whether it worked\"", "should say \"one word for why\"",
                       "how to turn counting off"):
            caught(asked, needle, "the pre-K-1539 question")

        # A new field in the body: no wording exists, so it must fail.
        anchor = 'body.push(\'}\');'
        assert anchor in rs, "fixture anchor moved"
        field = rs.replace(anchor, 'body.push_str(r#","app":"x""#);\n    ' + anchor, 1)
        new_field = run(rs_text=field)
        caught(new_field, "field `app`", "a new field")
        caught(new_field, "first-run question has no words", "a new field the question does not name")
        caught(new_field, "no longer unsent", "the hub-only field starting to be sent")

        # The hub starts storing something new from the body.
        hub_anchor = "const version = String(event.version"
        assert hub_anchor in js, "hub fixture anchor moved"
        stores = js.replace(hub_anchor, "const where = String(event.where || '');\n  " + hub_anchor, 1)
        caught(run(js_text=stores), "stores `where`", "a new hub field")

        # A reason added on one side only.
        assert '"app-failed",' in js
        caught(run(js_text=js.replace('"app-failed",', '"app-failed",\n    "slow",', 1)),
               "the hub accepts reasons", "reason lists drifting apart")

        # Negative fixture: a word inside a longer word is not a naming.
        # "opening" must not count as naming `open`.
        sneaky = re.sub(r"(?<![a-z-])open(?![a-z-])", "opening", usage_section(page))
        assert not named(sneaky, "open"), "`opening` was taken for `open`"
        assert named("make, open or publish", "open")
        # The noun "install" outside the list of actions is not naming it.
        assert "your install" in old_section, "fixture lost its hazard"
        caught(old, "action `install`", "the noun `install` taken for the action")
    print("check-privacy-page self-test: ok (real page passes; 8 hazards caught)")


def main():
    ap = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    ap.add_argument("--page", default=str(PAGE))
    ap.add_argument("--usage", default=str(USAGE))
    ap.add_argument("--hub", default=str(HUB))
    ap.add_argument("--self-test", action="store_true")
    args = ap.parse_args()
    if args.self_test:
        self_test()
        return 0
    problems = check(args.page, args.usage, args.hub)
    for p in problems:
        print(f"privacy page: {p}")
    if problems:
        print(f"{len(problems)} problem(s): the privacy page does not match what Krate sends")
        return 1
    print("privacy page names everything the usage counter sends")
    return 0


if __name__ == "__main__":
    sys.exit(main())
