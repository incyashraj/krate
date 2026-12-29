# MarkText versus Krate: reproducible macOS benchmark

How the numbers in the Krate README were measured, and how to measure them
yourself. The published run is
[25 August 2026 on an Apple M4](runs/20260825T085644Z/analysis.md): opening the
same 50,000-line document, Krate used 178.5 MiB of memory where MarkText used
2,299.4 MiB, and was on screen in 237.1 ms where MarkText took 611.5 ms.

Both apps open the same file on the same Mac, both built for ARM64, timed by tools
outside either app. MarkText is a full editor. The Krate app was written for this
test and does the part being measured: list, open, edit, scroll and save. A run
counts when `scripts/audit.py` prints `PASS`.

## What is measured

The controlled workload is:

- one notes list and editor;
- local persistence;
- the same generated Markdown document;
- either 5,000 or 50,000 content lines;
- warm launch, settled idle, memory footprint, and controlled scrolling.

This is macOS only. The size of an app and the size of the runtime every app
shares are reported separately.

## Required inputs

- Apple-silicon Mac. The default protocol refuses an x86_64 MarkText binary on
  this machine so Rosetta cannot quietly distort the result.
- MarkText 0.17.1 ARM64 from its official GitHub release.
- The exact `mark-replica.krate` bundle used for the Krate leg.
- A release Krate CLI/runtime.
- Xcode Command Line Tools (`swiftc`) and Python 3.
- Accessibility permission for Terminal only for the automated scroll test.
- Screen Recording permission for Terminal, for the content check: before any
  timing is used, `scripts/content_probe.swift` reads the document's own lines
  off each app's window with the system's text recognition, and again before
  and after the scroll. A pair whose document is not on screen, or whose
  scroll did not move it, contributes no number (profile
  `P-NOTES-BATTERY-MACOS-V2`, IC-822 tests 1744-1746).
- `sudo` only for the optional energy run (`powermetrics`).

Copy `config.example.env` to `config.env` and set the three local paths. Do not
commit `config.env`; run outputs record canonical paths, hashes, versions, and
architectures instead.

## Run

```bash
cd evidence/benchmarks/marktext-vs-krate
cp config.example.env config.env
# edit config.env

./scripts/prepare.sh
./scripts/run-suite.sh
```

`prepare.sh` performs no application launch. It:

- generates byte-identical 5,000- and 50,000-line workloads;
- compiles the two small Swift measurement tools;
- verifies artifact hashes and native architecture;
- writes a machine and input manifest.

`run-suite.sh` creates a timestamped directory under `runs/`, uses an alternating
ABBA schedule, and retains every TSV, JSON, log, and configuration snapshot.
The default is ten warm-start samples per app and workload, plus one settled
resource sample and one controlled-scroll sample per leg.

For a non-invasive check of the kit itself:

```bash
./scripts/self-test.sh
```

## Fresh-profile runs

The old phrase “first-ever open” is not sufficiently precise. Gatekeeper,
quarantine, OS caches, display wake, and application profiles all affect it.
This kit calls such a run `fresh_profile`, creates a new profile/home for each
leg, and records it separately from `warm` runs:

```bash
BENCH_START_MODE=fresh_profile ./scripts/run-suite.sh
```

Do not combine fresh-profile and warm results in one average.

## Publication checklist

Before quoting a result publicly:

- [ ] `scripts/audit.py RUN_DIR` prints `PASS`.
- [ ] MarkText and Krate ran the same host architecture.
- [ ] Both apps used the same fixture SHA-256.
- [ ] At least ten startup samples exist for each app/workload.
- [ ] Median and p95 are reported; no cherry-picked fastest run is used.
- [ ] The process count and whole process tree were measured.
- [ ] The exact Krate bundle is included or downloadable by its recorded hash.
- [ ] Raw outputs are committed with the analysis.
- [ ] Any rejected sample remains visible with a rejection reason.
- [ ] The shared Krate Studio/runtime size is disclosed beside per-app size.
- [ ] The comparison says what was built: the same app, rebuilt in Krate to the
      same spec, doing the same work on the same document.
- [ ] A second person reproduces the run on a different Apple-silicon Mac.

## Independent reproduction

An outside tester should receive only this directory and artifact links. They
should not receive a prepared results table. Ask them to:

1. verify the hashes;
2. run `prepare.sh`, `self-test.sh`, and `run-suite.sh`;
3. publish the untouched run directory and `git rev-parse HEAD`;
4. report failures as failures rather than editing samples.

Two matching independent runs are substantially stronger proof than a screen
recording. A continuous screen recording is still useful to show the setup,
architecture check, test execution, and final audit without cuts.

## Current evidence status

The ARM64 run on an Apple M4 on 25 August 2026,
[`runs/20260825T085644Z/`](runs/20260825T085644Z/analysis.md), passed
`scripts/audit.py` ([`audit.txt`](runs/20260825T085644Z/audit.txt): PASS)
and is the source of every figure in the repository README and in
`evidence/claims/performance.json`. The repository carries its analysis, audit,
seal and a public machine summary. The raw samples stay on the measuring Mac
because they carry local paths and the machine's name; each of the 274 files
in the run is listed by SHA-256 in
[`seal.sha256`](runs/20260825T085644Z/seal.sha256).

The 271 MiB figure in the older lab notes one directory up is MarkText's
**x86_64** package and is superseded by this run's ARM64 measurement
(284.6 MiB).
