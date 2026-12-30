#!/usr/bin/env python3
"""Regression tests for public fact scope, bundle accounting and generation."""
import os
import hashlib
import re
from pathlib import Path
import subprocess
import tempfile
import tomllib
import unittest
from unittest.mock import patch
import zipfile

import public_facts as facts


class PublicFactsTests(unittest.TestCase):
    def test_sharing_guide_says_what_the_other_person_sees(self):
        guide = (facts.ROOT / "docs/book/src/create-and-share.md").read_text()
        normalized = " ".join(guide.split())
        for stale in ("does not need to trust you", "Nothing else on the machine is reachable",
                      "a broken app is caught, not shipped", "same file behaves identically"):
            self.assertNotIn(stale, normalized)
        # The person sending an app is told what the other person sees.
        self.assertIn("Krate shows what the app asks for, in plain words, before the app starts", normalized)

    def test_the_first_app_opens_with_one_command(self):
        # One command, the same in both places, and it opens a real app.
        readme = (facts.ROOT / "README.md").read_text()
        quickstart = (facts.ROOT / "docs/book/src/quickstart.md").read_text()
        for text in (readme, quickstart):
            self.assertIn("krate run hub.krate.tech/a/v5bb680ba590", text)
        self.assertIn("quickstart.html#open-an-app", readme)
        self.assertIn("## Open an app", quickstart)
        expected = "3d290c48f74936d5cdb45ceb0ee945bd0f7b5b0b21f87f79917bced3b4ca73c3"
        # A changed sample is noticed on purpose: open it by hand, then
        # update the hash.
        bundle = facts.ROOT / "evidence/ported/chart.krate"
        self.assertEqual(hashlib.sha256(bundle.read_bytes()).hexdigest(), expected)
        with zipfile.ZipFile(bundle) as archive:
            self.assertFalse(any(p.startswith("source/") for p in archive.namelist()))
            manifest = tomllib.loads(archive.read("manifest.toml").decode())
            capabilities = {row["cap"] for row in manifest["capabilities"]}
            self.assertEqual(capabilities, {"ui.window:create", "io.stdout", "io.args"})
            self.assertFalse(any(cap.startswith(("fs.", "net.")) for cap in capabilities))

    def test_people_are_shown_real_apps(self):
        # An app built to test one thing (a rainfall chart, a calculator) or
        # to be the smallest thing that works (a checklist, a habit tracker)
        # tells a stranger that is all Krate can do. The chart had become the
        # first app in the README and on five pages this way. Show Query,
        # Trace, Diff, Long Light or a team app.
        root = facts.ROOT
        pages = [root / "README.md", root / "docs/mcp-setup.md", root / "docs/landing/llms-full.txt",
                 *(root / "docs/pages").glob("*.html"), *(root / "docs/answers").glob("*.html"),
                 *(root / "docs/landing").glob("*.html"), *(root / "docs/landing").glob("*/index.html"),
                 *(root / "docs/book/src").glob("*.md"), *(root / "docs/book/src/blog").glob("*.md")]
        # The story of one early experiment names the apps it was about.
        pages = [p for p in pages if p.name != "0004-what-happens-when-an-ai-writes-a-desktop-app.md"]
        self.assertGreater(len(pages), 40)
        toy = re.compile(r"chart\.krate|krate-chart|Chart example|Chart sample|rainfall|habit tracker|tip calculator"
                         r"|regex tester|a checklist app|checklist\.krate|pomodoro|todo list|unit converter"
                         r"|calculator with|app-shots/(?:calc|todo|converter|pomodoro|maze|chart)\.")
        found = []
        self.maxDiff = None
        for page in pages:
            text = re.sub(r"(?m)^\s*//.*$", "", page.read_text())
            found += [f"{page.relative_to(root)}: {m.group(0)}" for m in toy.finditer(text)]
        self.assertEqual(found, [], "use a real app here")

    def test_search_entry_article_keeps_measured_claim_scope(self):
        article = (facts.ROOT / "docs/book/src/blog/0006-webassembly-outside-the-browser.md").read_text()
        for stale in ("15 to 40 KB", "tens of milliseconds", "no per-platform CI matrix",
                      "actively\nworks against a capability model"):
            self.assertNotIn(stale, article)
        for required in ("DesignPrinciples.md", "237.1 ms", "88.6 MiB", "../quickstart.md#get-krate",
                         "../porting.md", "2026-12-29"):
            self.assertIn(required, article)

    def test_llms_is_generated_and_scoped(self):
        rendered = facts.render_llms()
        self.assertEqual(rendered, (facts.ROOT / "docs/landing/llms.txt").read_text())
        # The founder's call (2026-10-06, P4 2026-11-07): the benchmark keeps
        # its numbers, its date and its machine line, without disclaimers.
        for phrase in ("they install Krate once", "on 25 August 2026", "Apple M4",
                       "Business Source License 1.1", "installed once and shared by every app",
                       "docs/threat-model.html"):
            self.assertIn(phrase, rendered)
        for phrase in ("15-40 KB", "guarantees", "cannot do anything", "80-200 MB"):
            self.assertNotIn(phrase, rendered)
        # Said the way a person would, since 2026-12-29.
        for stiff in ("Historical", "Scoped", "Source-bearing", "does not establish", "feature parity",
                      "/progress/", "app maker", "Grant only"):
            self.assertNotIn(stiff, rendered)

    def test_published_claims_use_same_audited_run(self):
        claims = facts.benchmark_claims()
        self.assertEqual(len(claims), 4)
        self.assertEqual(len({c["evidence_run"] for c in claims}), 1)
        self.assertEqual({c["measured_on"] for c in claims}, {"2026-08-25"})
        self.assertEqual(claims[1]["us"], "178.5 MiB, one process")
        self.assertEqual(claims[2]["us"], "237.1 ms median")
        self.assertEqual(claims[3]["us"], "62.0 MiB, one process")

    def test_the_release_is_the_changelogs_newest(self):
        version, date = facts.released_version()
        self.assertRegex(version, r"^\d+\.\d+\.\d+$")
        self.assertIn(f"## [{version}] - {date}", (facts.ROOT / "CHANGELOG.md").read_text())

    def test_a_comparison_number_must_be_a_sealed_measurement(self):
        real = facts.load_facts
        def tampered(root=facts.ROOT):
            f = real(root)
            f["compared"] = f["compared"] + ["Made up: 99.9 MiB against 999.9 MiB."]
            return f
        with patch.object(facts, "load_facts", tampered):
            with self.assertRaisesRegex(ValueError, "not a sealed measurement"):
                facts.render_llms()

    def test_missing_raw_samples_are_not_required_for_site_build(self):
        # The generated pages explain that public analysis != all retained raw data.
        for c in facts.benchmark_claims():
            self.assertTrue((facts.ROOT / c["source"]).is_file())

    def test_release_failure_does_not_promote_a_local_tag(self):
        with patch.dict(os.environ, {}, clear=True), patch("public_facts.subprocess.run", side_effect=OSError):
            self.assertIsNone(facts.published_release())

    def test_release_override_is_validated(self):
        with patch.dict(os.environ, {"KRATE_PUBLIC_RELEASE": "v0.5.0"}):
            self.assertEqual(facts.published_release(), "v0.5.0")
        with patch.dict(os.environ, {"KRATE_PUBLIC_RELEASE": '<script>alert(1)</script>'}):
            with self.assertRaises(ValueError):
                facts.published_release()

    def test_bundles_keep_same_named_artifacts_and_distinguish_payload(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            for shelf in ("ported", "store"):
                directory = root / "evidence" / shelf
                directory.mkdir(parents=True)
                with zipfile.ZipFile(directory / "example.krate", "w", zipfile.ZIP_DEFLATED) as z:
                    z.writestr("code.wasm", b"a" * 4096)
                    z.writestr("manifest.toml", "test")
                    if shelf == "store":
                        z.writestr("source/src/lib.rs", "test")
            rows = facts.bundle_inventory(root)
            self.assertEqual(len(rows), 2)
            self.assertEqual(len({r["path"] for r in rows}), 2)
            self.assertEqual({r["source"] for r in rows}, {True, False})
            self.assertTrue(all(r["code_bytes"] == 4096 for r in rows))
            self.assertTrue(all(r["bundle_bytes"] < r["code_bytes"] for r in rows))

    def test_the_measurements_page_reads_its_numbers_from_the_claims(self):
        with tempfile.TemporaryDirectory() as tmp:
            output = Path(tmp) / "reports.html"
            subprocess.run(["python3", str(facts.ROOT / "scripts/build-reports-page.py"),
                            "--output", str(output)], check=True, capture_output=True)
            html = output.read_text()
        self.assertIn('<link rel="canonical" href="https://krate.tech/reports/"', html)
        for figure in ("237.1 ms", "611.5 ms", "178.5 MiB", "2,299.4 MiB", "36.6 KiB", "284.6 MiB",
                       "88.6 MiB", "25 August 2026", "Apple M4", "MarkText 0.17.1"):
            self.assertIn(figure, html)
        self.assertIn("evidence/benchmarks/marktext-vs-krate/README.md", html)
        for stiff in ("does not run a new benchmark", "Historical", "payload", "inventory", "feature parity",
                      'class="eye"', "/progress/"):
            self.assertNotIn(stiff, html)

    def test_introduction_has_no_retired_product_state(self):
        intro = (facts.ROOT / "docs/book/src/introduction.md").read_text()
        for stale in ("v0.1.0-rc1", "Mobile hosts, bundles", "- A `.krate` bundle format.",
                      "full GUI surface", "first drawn-widget"):
            self.assertNotIn(stale, intro)
        for stiff in ("not a promise", "nor production hardening", "harmless"):
            self.assertNotIn(stiff, intro)
        self.assertIn("it gets only what you allow", " ".join(intro.split()))


if __name__ == "__main__":
    unittest.main()
