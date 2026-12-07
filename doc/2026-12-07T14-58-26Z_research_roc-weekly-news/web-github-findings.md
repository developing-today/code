# Roc weekly digest — web & GitHub findings

## Week: Nov 30 – Dec 7, 2026 (researched Dec 7, 2026, America/Chicago)

Method: `browser.search` / `browser.open` (text fetches, not live-browser visits),
Hacker News Algolia API via browser.open, GitHub web release/issue pages and
`api.github.com` via browser.open.
**gh CLI note (verified failure, not absence):** the local `gh` shim routes to
`fleet gh`, which timed out checking app installations (`github api transport
error: timeout: connect`, 30s timeouts, repeated), and the pristine `gh-orig`
binary also timed out on `api.github.com`. So GitHub facts below come from
github.com web pages and unauthenticated `api.github.com` JSON fetched through
browser.open — same underlying data, different route. No Zulip data is in this
file; that is a separate lane.

Paraphrased throughout; no long direct quotes.

---

## 1. Official

### 1.1 Roc 0.1.0 announcement — Richard Feldman, rtfeldman.com, Nov 30, 2026 — VERIFIED

Source: https://rtfeldman.com/roc-0.1.0 (fetched in full, 1,880 lines)

- First numbered release, after design started in 2018, first compiler commit
  in 2019, public talk in 2020, Strange Loop 2021. Feldman stresses 0.1.0 is
  not 1.0: no stability promise, though he says things are much more stable
  than during the long un-numbered period.
- The compiler in 0.1.0 is the scratch rewrite begun in 2025 and completed
  earlier in 2026 — the Rust-to-Zig rewrite. Secondary coverage consistently
  puts the rewrite at 487 days / roughly 300,000 lines of Rust replaced, reaching
  feature parity in 2026 (e.g. https://reasoncore.dev/post/roc-010-ships-after-eight-years-and-a-compiler-rewritten-from-rust-to-zig ,
  https://thingshavehistory.com/posts/roc-2026/ , both Dec 1).
- What ships:
  - Compiles to standalone binaries with hot reloading out of the box, or to
    WebAssembly; cross-compiles to static binaries including libc-free Linux.
  - Hindley-Milner type inference plus purity inference and static dispatch.
    Effectful functions must end in `!` and can only be called from effectful
    functions; pure functions are evaluated at compile time when possible, so
    e.g. a malformed regex literal can fail at `roc check` time.
  - Platforms-and-applications model instead of a conventional FFI, so apps
    build on hosts written in lower-level languages without giving up Roc's
    guarantees. Supply-chain / purity guarantees are a linked part of this.
  - Language surface (from the post and the GitHub release notes for the new
    compiler line): sum types with pattern matching / exhaustiveness, structural
    records and anonymous sum types, no null / no any, optional annotations with
    principal decidable inference, opportunistic mutation, zero-allocation
    (heap) lambdas, inferred parsers/encoders, built-in testing / building /
    package management / formatting, shared build-and-test cache, tests cached.
  - Performance argument is made with community projects, not lab benchmarks:
    - roc-deflate (Niclas Åhdén) vs C libdeflate, 144 benchmarks: median
      slowdown 2.6% on M1 MacBook Pro, 8.9% on Ryzen 3900X.
    - roc-redis (Jared Ramirez) vs Rust redis-rs: about 91–96% of throughput
      across the listed sequential and pipelined operations.
    - roc-regex (Karl) vs Rust `regex` crate: faster on the listed patterns
      (37–98% of the crate's time), with Feldman's own caveat that its RE#-based
      algorithm makes this not apples-to-apples.
    - roux (Zak Kohler, on his Zig server fourneau) vs Rust axum, using Nov 28
      benchmarks: roughly at parity on echo / connection churn, ahead on SSE,
      plaintext, plaintext h2c and templates in the charts shown.
  - Build-speed argument: cold `roc check` under ~1s even on the largest
    sampled community codebase (lukewilliamboswell/roc-graph-layout, 66,168
    lines, 874 ms cold; most samples are far smaller). One outlier was left
    out of the charts: Rocco's village example (1s check / 3.5s dev build /
    7.5s test cold on an M5) hit a pathological large-literal edge case;
    a fix is slated for the release after 0.1.0.
- **What's next — there is no “0.2” section in the post:**
  - Next release will most likely be **0.1.1, sometime in December 2026**,
    bugfixes and performance improvements from issues already reported on
    0.1.0. Nightlies continue automatically from the previous day's `main`.
  - Exploring for 2027 and beyond: concurrency primitives in the standard
    library; improved test output, effect simulation / testing real effects,
    and property-based testing out of the box; a built-in debugger (DWARF info
    is already emitted for third-party debuggers); theorem-prover-inspired
    verification features; faster cold and optimized builds (dev rebuild speed
    was the 0.1.0 priority).
  - No 1.0 date, support period, or compatibility policy is given.
- Funding note in the post / on roc-lang.org: the Roc Programming Language
  Foundation is trying to raise $4,000/month to fund one longtime contributor
  full-time (also in §1.2).
- Showcase — one featured project per author in the post, paraphrased:
  Joy (Niclas Åhdén, full-stack web framework, Elm-style, WASM frontend, said
  to have been used in paid production for 2 years); native macOS/Windows app
  platforms using reactive signals (Luke Boswell); Rocco's experimental 3D
  game engine (Roc logic, Odin internals, browser tour); Roclet (Aurélien
  Geron, reactive browser notebooks, offline-capable); a micrograd/tinygrad-
  inspired neural-network package runnable in Roclet; Kite (Karl, native GUI
  platform, Elm Architecture + Tailwind-inspired styling, run on an e-ink
  tablet); roc-chat (Steve Howell, privately deployed chat with a custom Zig
  platform); a work-in-progress Game Boy Advance emulator using roc-ray (no
  sound yet); Bliss Writer (commercial screenwriting software, Roc for layout/
  pagination, custom Rust platform); Terrocotta (immediate-mode GUI on
  roc-ray, Clay-inspired layout); Roux (see above; typed HTML templates,
  compile-time-checked SQLite, SSE, live reload); a Godot/Redot/GDExtension
  bindings generator (Scott); Kai (Brandon, a friendly frontend wrapping Nix,
  optional Guix plugin); roc-redis (Jared Ramirez); Roxum (webserver platform,
  typed handlers / staged middleware, benchmarked at roughly 73–96% of axum
  on the listed tests); Raven (Jasper Woudenberg, “Roc Value Notation”
  data format) plus his Gregorian date/time package.
- Longer package list in the post — by author, paraphrased one-liners:
  - Niclas Åhdén: joy-html, roc-pg (PostgreSQL with compile-time-checked SQL),
    roc-deflate, roc-xlsx, roc-zip, roc-playwright, roc-spec, roc-vcr,
    roc-openapi, roc-sendgrid, roc-url, roc-database-url, roc-base64, roc-crc32,
    roc-hmac, roc-md5, roc-scram, roc-prng, roc-xml,
    roc-human-readable-file-size, roc-maybe, roc-non-zero.
  - Luke Boswell: roc-ray, roc-gui, roc-signals, plume (typed Plotly.js),
    roc-docx, roc-font, roc-graph-layout (incl. Mermaid), roc-parser (JSON,
    YAML, XML, Markdown, AsciiDoc, HTTP, Roc source), roc-pdf (PDF 2.0 /
    PDF/A-4), roc-time, weaver (clap-inspired CLI parsing), basic-ssg,
    roc-fuzz, Zig / Rust / Go platform templates, embed-roc-in-dotnet,
    roc-blueprint, roc-automation, roc-awesome.
  - Others named: roc-regex and roc-markdown (Karl), Safari Walk / a little
    Roc book / BASIC interpreter / Fast Track / Welcome to Roc (Steve Howell
    site, roc.lynrummy.com), roc-markdown (Steve's, separate from Karl's),
    Lyceum Study + Apo (Ancient Greek learning), roclet-display, Exercism's
    Roc track (Aurélien Geron et al., 139 exercises), Gregorian, goose-roc,
    roc-build, roc-platform-patcher, Trantor.
- Named contributors thanked in the post include Luke Boswell and Anton-4,
  described in secondary coverage of Feldman's pre-release report as the
  biggest contributors to the new compiler; Ayaz Hafiz is credited in that
  coverage with the architecture that finally got lambda sets right.

### 1.2 roc-lang.org — VERIFIED, no dated blog there

Source: https://www.roc-lang.org/ (fetched Dec 7)

- Homepage banner: “Roc 0.1.0 is out!” and a note that the full compiler can
  run in the browser with no backend server. No dated news/blog post on the
  site itself for this week — release news lives in the Feldman post above,
  consistent with the task brief.
- Sponsors shown: Lambda Class, ohne-makler, Martian (corporate); the
  $4,000/month fundraising goal for one full-time contributor is repeated,
  via GitHub Sponsors / Liberapay through the Roc Programming Language
  Foundation (US 501(c)(3)).

### 1.3 Luke Boswell's blog — NO verified new post in Nov 30–Dec 7

Sources: https://lukewilliamboswell.github.io/roc-native-android/ ,
https://lukewilliamboswell.github.io/roc-platforms-multi-entrypoint/

- Search-indexed posts are older or undated:
  - “Roc Platforms: Supporting multi-entrypoint hosts” — dated Aug 30, 2025
    in search results. Not this week.
  - “Roc platform for native Android apps” (roc-native-android) — fetched in
    full; **the page shows no publication date**. Paraphrase: Boswell says he
    had neglected the blog for a couple of years and is catching up; he ported
    the roc-signals reactive engine onto a Zig JNI bridge + Kotlin host so
    native Android apps can be built and packaged in Roc, with a companion
    `android.roc` CLI that scaffolds a starter app and builds an APK; tested
    only in an emulator on his MacBook; built, by his account, over a weekend
    with much implementation delegated to “Opus 5.5”. Because it is undated
    on the page, **do not date this post to this week** without a separate
    source.
  - A roc-signals docs page, “Effects and the Browser”, is also indexed and
    undated in the fetch.
- So: no Boswell blog post can be verified as published Nov 30–Dec 7, 2026.

### 1.4 Roc GitHub org / tracked releases in the window — VERIFIED via GitHub web + API JSON

| Repo                       | Latest release seen Dec 7                                                                                                                                                      | Date                                                                 | In window?                |
| -------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ | -------------------------------------------------------------------- | ------------------------- |
| roc-lang/roc               | **0.1.0** — https://github.com/roc-lang/roc/releases/tag/0.1.0                                                                                                                 | **Nov 30, 2026, 02:25 UTC, by rtfeldman, commit ee83568, 13 assets** | **Yes**                   |
| roc-lang/roc               | 0.1.0-rc2 (built from ee83568) and 0.1.0-rc1 (15177e9), pre-releases listed just below 0.1.0; secondary coverage dates the RCs Nov 25 and Nov 21                               | Nov 2026                                                             | No (before window)        |
| roc-lang/basic-cli         | 0.28.1 — https://github.com/roc-lang/basic-cli/releases/tag/0.28.1                                                                                                             | **Nov 13, 2026, 22:43 UTC** (API JSON)                               | No                        |
| roc-lang/basic-webserver   | 0.22.0 — https://github.com/roc-lang/basic-webserver/releases/tag/0.22.0                                                                                                       | **Nov 16, 2026, 13:53 UTC** (API JSON)                               | No                        |
| lukewilliamboswell/roc-ray | **0.14.0 (RocRay)** — https://github.com/lukewilliamboswell/roc-ray/releases                                                                                                   | **Dec 4, 2026, 09:20 UTC**                                           | **Yes**                   |
| roc-lang/nightlies         | Nightlies are linked from roc-lang/roc releases and from the announcement as automatically published; no individual nightly was separately verified for this week in this lane | —                                                                    | Not individually verified |

- roc 0.1.0 release page details: marked Latest, 40 reactions at fetch time,
  body is just the version line; all substance is in the rtfeldman.com post.
  Asset set per secondary coverage of the GitHub record: Linux arm64 and
  x86_64, macOS Apple Silicon and x86_64, Windows x86_64 archives, plus
  zstd-compressed WASM builds (echo, playground, repl) and source archives —
  https://reasoncore.dev/post/roc-010-ships-after-eight-years-and-a-compiler-rewritten-from-rust-to-zig
- basic-cli 0.28.1 (pre-window, but the version all this week's try-it posts
  pin): fixes duplicate-definition warnings for `Cmd`/`Path` on the new
  nightly, includes the Windows unwind-table fix from roc#12996, explicitly
  types `main!` args as `List(OsStr)`; requires nightly-2026-11-13 or later.
- basic-webserver 0.22.0 (pre-window): examples updated, benchmark invariant
  fix, nightly pin moved to nightly-2026-11-15.
- **RocRay 0.14.0 (Dec 4) — the one tracked platform release inside the
  window:** apps can request 4-sample MSAA anti-aliasing for directly drawn
  shapes/lines where the driver supports it, and can stream generated stereo
  PCM through a bounded, non-blocking audio queue. The release notes carry a
  long migration table: the old builder-style config (`App.default`,
  `with_title`, `with_size`, `with_msaa`, etc.) is replaced by a single
  `App.Config` record (`title:`, `size:`, `antialiasing: PreferMsaa4x`, …),
  and many APIs were renamed to fuller, typed-error forms (e.g. `io.args!` →
  `io.read_args!`, `Url.ParseErr` → `Url.ParseError`, `Sqlite.Db` →
  `Sqlite.Database`, timeouts become `Milliseconds(n)` / `NoDeadline`).
  Two content-addressed `roc-ray-link-inputs` releases were also published
  Dec 4 (05:22 and 04:52 UTC). Previous RocRay release was 0.13.1 on Nov 26.

---

## 2. GitHub — issues, PRs, new repos

### 2.1 Notable roc-lang/roc items named in the brief — all VERIFIED

- **#13636 — Issue, Dec 1, 2026, 13:11 UTC:** “REPL segfaults in boxy_lowering
  when interpolating a zero-argument function by name.”
  https://github.com/roc-lang/roc/issues/13636
  Paraphrase: defining `greeter = || "Hi"` in the REPL and then interpolating
  `"${greeter} John"` segfaults instead of reporting the type mismatch that
  `roc check` gives for the same code in a file. Seen on 0.1.0-RC2 and still
  on nightly-2026-11-30; only the zero-argument case crashes — a one-argument
  function correctly gets a type-mismatch report. Issue page notes it was
  authored by Claude Sonnet 5.5.
- **#13654 — Pull request by lukewilliamboswell:** “Fuzzing: compile what
  users compile, Debug lane, formatter meaning oracle, CI corpus replay,
  check-syntax target.”
  https://github.com/roc-lang/roc/issues/13654 (PR URL redirects to the
  issues path in the fetch; canonical: https://github.com/roc-lang/roc/pull/13654 )
  Paraphrase from the PR body/commits fetched: fuzz harnesses are reworked to
  draw their compiler configuration the way real CLI commands do (mirroring
  `roc build --no-cache`, `roc check`, `roc run`), a Debug fuzz lane is added
  so debug cross-checks (including the ARC certifier) run under AFL++, the
  formatter oracle is extended to arbitrary input with string-content and
  grouping checks, a CI corpus-replay job replays seeds plus past crash
  reproducers (58 inputs from closed issues, October dashboard samples, and
  PR #13630 programs), an AFL++ keyword dictionary is kept in sync with the
  tokenizer, and a new `fuzz-check-syntax` target generates modules and checks
  them crash-only. Several compiler crashes found by the new fuzzing were
  fixed inside the same PR (recursive binding-group generalization, rigid
  row-variable validation, `dbg` over erroneous operands, polymorphic
  top-level values). The fetched timeline shows merged sub-commits; the
  PR's final merge status/date was not cleanly readable in the text fetch,
  so treat “large fuzzing PR active this week, by Boswell” as verified and
  its exact closing date as not verified here.
- **#13631 — Issue, Dec 1, 2026, 01:15 UTC:** “Packaging (Jreleaser,
  goreleaser, et)”
  https://github.com/roc-lang/roc/issues/13631
  Paraphrase: a new user congratulates the team on 0.1, says they immediately
  tried to install via winget and found no package, and suggests JReleaser /
  GoReleaser-style tooling to get Roc into package managers with less manual
  effort, offering to research and open a PR if there is interest.
- Also surfaced: **#13603** (via goodfirstissue.org index) — a good-first-issue
  to reword the redundant-pattern diagnostic (“this pattern can never match…”)
  to say directly that earlier branches already handle every case; observed
  on 0.1.0-RC2. https://www.goodfirstissue.org/roc-lang/roc/issues/13603

### 2.2 New Roc repositories created since Nov 30 — VERIFIED via GitHub Search API JSON

Source: `api.github.com/search/repositories?q=language:roc+created:>2026-11-29`
fetched Dec 7: **total_count = 60** repositories with primary language Roc
created in the window — too many, and mostly small Advent-of-Code repos, to
list exhaustively. A text search (`q=roc language created:>2026-11-29`,
total 8, of which 4 were false positives — “Rocket”, ROC-AUC, a C game)
surfaced these genuine ones:

- **enpassant/restful** — created Nov 30, 2026, 15:36 UTC; pushed Dec 6.
  “RESTful Roc language library with HATEOAS.” Language: Roc.
  https://github.com/enpassant/restful
- **gepheum/skir-roc-example** — created Dec 5, 2026, 20:27 UTC; 1 star.
  Example showing how to use Skir's Roc code generator in a project.
  https://github.com/gepheum/skir-roc-example
- **Karakatiza666/roc-reify-squealbee** — created Nov 30, 2026, 20:11 UTC;
  updated/pushed Dec 6; 1 star. A SQL query builder for the “reify” fork of
  Roc: PostgreSQL, SQLite, DuckDB, MySQL, SQL Server.
  https://github.com/Karakatiza666/roc-reify-squealbee
- **possdog/LSP-roc** — created Dec 6, 2026, 06:50 UTC. Sublime Text tooling
  for Roc (mirror; primary language listed as Python).
  https://github.com/possdog/LSP-roc
- Advent of Code 2026 in Roc (representative, not exhaustive):
  **braedenfoster/adventofcode** (created Dec 2), **mcherm/aoc-2026-roc**
  (created Dec 2, “my first attempt with the language”, still pushed Dec 7).
  https://github.com/braedenfoster/adventofcode ,
  https://github.com/mcherm/aoc-2026-roc

No new release was found in this lane for basic-cli, basic-webserver, Joy,
roc-gui, roc-signals, roc-cloudflare-workers, or roc-native-android inside
Nov 30–Dec 7 beyond the roc-ray item above — with the caveat that the gh CLI
route failed (see Method) and the check was done via release web pages /
API JSON for the four named repos, plus search, for the others.

---

## 3. Community web

### 3.1 Hacker News — VERIFIED via Algolia API

Source: `hn.algolia.com/api/v1/search` fetched Dec 7, and
https://news.ycombinator.com/item?id=50698834 (story id from Algolia)

- Story: “Roc version 0.1.0, eight years in the making” → rtfeldman.com/roc-0.1.0
- Submitted by **DrDeadCrash, Nov 30, 2026, 12:15:41 UTC**.
- **486 points, 134 comments** in the Algolia record as updated
  Dec 6, 2026, 15:12 UTC. (Earlier snapshots differ: DEV's Dec 1 post says
  it sat at #4 with 427 points “yesterday”; DevHunt's Dec 1 daily says
  460 points. Use 486 / 134 as the latest verified figures, the others as
  dated snapshots.)
- Discussion character, from secondary summaries of the thread (paraphrased,
  not a full thread read in this lane): mostly warm and congratulatory, with
  substantive threads on purity/function-colouring (a commenter worried about
  effect “colours”; Feldman replied), the Rocq (formerly Coq) name collision,
  whether LLMs make new languages more or less viable, and a field report
  from the Bliss Writer developer saying Roc's design lets naive code run
  fast and has made their beta reliable. HN commenter grayrest is quoted in
  DEV coverage noting breaking changes had landed most weeks for months
  pre-0.1.0, and that concurrency primitives are a 2027 item.

### 3.2 Lobsters — submission VERIFIED via mirrors; direct site NOT fetched

- Direct fetch of lobste.rs search returned an Anubis “Access Denied” page
  on Dec 7 — that is a bot-wall on this fetcher, not evidence about the story.
- Mirrors/aggregators consistently record a Lobsters submission of the same
  rtfeldman.com post **on Nov 30, 2026, by rtfeldman** (one mirror timestamps
  it Nov 30, 20:52, and rates the story 7.0/10):
  https://news.e-ink.me/en/archive/2026-12-01/article/roc-version-0-1-0-eight-years-in-the-making ,
  https://retroweb.n9taxretrolab.net/r/eba37f589e
- Comment-count / score on lobste.rs itself: **not verified** in this lane.

### 3.3 Reddit — NOT FOUND (with a tooling caveat)

- Direct reddit.com fetching is blocked in this browser tool (policy block
  on Dec 7), so r/roc_lang could not be read directly.
- Web search for r/roc_lang, r/programminglanguages, and general “Reddit Roc
  0.1.0” queries returned **no specific Reddit post** about 0.1.0 — only
  aggregators quoting HN/Lobsters. Record this as “no Reddit post found via
  search; subreddit not directly checked”, not as “there was no post”.

### 3.4 Tildes — NOT FOUND

- Search for Tildes + Roc 0.1.0 returned no Tildes post; results were the
  same announcement coverage elsewhere. No Tildes item verified.

### 3.5 Ziggit (Zig forum) — VERIFIED via search result

- “The Roc Programming Language reached 0.1”, Dec 2, 2026 — an appreciation
  post from a Zig reader who says they have been reading Roc (and Ghostty)
  to learn how large Zig codebases are structured, praising its collections
  code in particular. https://ziggit.dev/t/the-roc-programming-language-reached-0-1/18675

### 3.6 Blogs and posts about Roc 0.1.0 this week — VERIFIED (dates as published)

Independent / editorial (not pure aggregator rewrites):

- **DEV, Dec 1, 19:00 UTC — Ian Wieds:** “Roc's standard library can't open a
  file. Eight years in, that's the feature.” Paraphrase: a hands-on argument
  that the platform model is the interesting part — Roc's own stdlib has no
  file I/O at all; all effects come from the platform in the app header
  (basic-cli 0.28.1 in the example, which provides files, HTTP, SQLite, TCP,
  subprocesses). Notes the single-executable distribution (93 MB download /
  290 MB binary on Apple Silicon, in his telling) and first-check cost of
  downloading basic-cli.
  http://dev.to/ianwieds/rocs-standard-library-cant-open-a-file-eight-years-in-thats-the-feature-220m
- **DEV, Dec 1, 00:46 UTC — Frank Chu:** “772ms: Roc 0.1.0 runs as fast as
  Rust on my loop.” Paraphrase: his own 100-million-iteration checksum loop
  ran in 772 ms under `--opt=speed`, essentially tied with Rust in his runs;
  `roc check` 19–61 ms and a dev build under 0.1s on his file; Roc's optimized
  binary was 23 KB (static musl) vs Go 2.4 MB / Rust 4.5 MB in his test; he
  explicitly did not re-run the announcement's community benchmarks.
  https://dev.to/frankchu/772ms-roc-010-runs-as-fast-as-rust-on-my-loop-47jf
- **DEV, Dec 1, 18:10 UTC — Seth Caleb Weeks:** “Advent of Code #1 (in Roc)” —
  chose Roc for AoC 2026 because 0.1.0 made it feel like a good, more stable
  time to try it. https://dev.to/sethcalebweeks/advent-of-code-1-in-roc-2hd6
- **ruivieira.dev, Dec 1–4 — Rui Vieira:** an Advent of Code 2026 series
  solving each day in both Roc and Raku, with running commentary on where
  Roc 0.1.0's design bites (e.g. strings not being the place you look things
  up, the bundled platform exposing only an echo effect, so inputs are
  embedded in source). Index: https://ruivieira.dev/adventofcode/2026.html ;
  Day 3: https://ruivieira.dev/blog/2026-12-04.html
- **Things Have History, Dec 1:** “Roc 0.1.0, or eight years to earn a small
  number” — a reflective essay framing the tiny version number as deliberate
  honesty about how much remains; includes a 4:43 listen-along audio file
  (see Media). https://thingshavehistory.com/posts/roc-2026/
- **ReasonCore, Dec 1:** news-style write-up emphasising the Rust→Zig rewrite,
  the five OS/arch release archives, and GitHub marking 0.1.0 as a full
  (non-prerelease) release.
  https://reasoncore.dev/post/roc-010-ships-after-eight-years-and-a-compiler-rewritten-from-rust-to-zig
- **grep.tips, Nov 30 / updated Dec 1:** “Roc 0.1.0: eight years in, a
  functional language that runs nearly as fast as Rust.”
  https://www.grep.tips/articles/roc-0-1-0-eight-years-in-the-making
- **Howably, Nov 30–Dec 1:** explainer with timeline (RC1 Nov 21, RC2 Nov 25,
  0.1.0 Nov 30), the $4,000/month fundraising note, and the large-literal
  outlier. https://howably.com/updates/roc-0-1-0-first-release-programming-language
- **QuadMeUp blog, Dec 1:** short release notice.
  https://blog.quadmeup.com/2026/12/01/roc-0-1-0-released-after-eight-years-of-development/
- Plus a long tail of aggregator/summary rewrites of the announcement on
  Dec 1 (DevHunt Daily, VoidBrief, PithWire, Bitdoze, Product Watch, and
  similar) — they add no new facts beyond the HN point counts noted above,
  so they are not itemised here.

---

## 4. Media — talks, videos, podcasts, demos, Nov 30 – Dec 7, 2026

**Headline finding: no genuinely new Roc talk, conference video, or podcast
episode published in Nov 30–Dec 7, 2026 was found.** Searches across YouTube /
video, conference channels, and podcast indexes returned only older items
being re-embedded in this week's coverage. Do not pad the catalogue with
these:

- NOT new (re-embedded in a Dec 1 aggregator article): a GOTO Conferences
  YouTube video of Feldman and Anjana Vakil discussing the compiler rewrite,
  and Feldman's August 2026 preview of Roc 0.1.0 — both predate the window.
  Cited at https://bitcoinversus.tech/2026/12/01/roc-010-first-numbered-release-zig-compiler-rewrite-november-2026/
- NOT new (embedded as showcase images/links in the Nov 30 announcement
  itself): Niclas Åhdén's Joy framework talk on YouTube and Luke Boswell's
  “Build native macOS apps using Roc” YouTube video; Rocco's engine demo
  video and the Roclet introduction video are likewise announcement
  embeds, with no separate publication date in the window verified.
- Borderline / in-window, but not a talk: **Things Have History, Dec 1**
  ships a 4:43 MP3 narration (“Listen”) alongside its Roc 0.1.0 essay —
  an audio version of a blog post, at
  https://thingshavehistory.com/posts/roc-2026/ . Flag it as such if the
  parent digest wants a media-catalogue entry; it is not a podcast episode
  or a talk.
- In-window demos in the written record only: the announcement's showcase
  links a browser-playable “Welcome to Roc” animated welcome made for the
  release and Steve Howell's browser demos (Safari Walk, BASIC interpreter,
  Fast Track) — no standalone publication date in the window was verified
  for any of them in this lane, so they are recorded here as showcase links
  in the Nov 30 post, not as new media items.
- Podcast search results for Feldman (Changelog interview, GOTO podcast,
  Rock the JVM, Software Unscripted references) all resolve to episodes
  from earlier in 2026 or before — none dated Nov 30–Dec 7.

---

## 5. Explicit not-found / not-verified list

- No 0.1.1 (or any post-0.1.0 numbered roc release) published by Dec 7 —
  0.1.1 is only Feldman's “most likely sometime in December 2026” plan.
- No “0.2” roadmap section exists in the announcement; post-0.1.1 planning
  is the 2027 exploration list in §1.1.
- No new Luke Boswell blog post verifiably dated to this week (§1.3).
- No basic-cli or basic-webserver release in the window (§1.4).
- No Reddit post found via search; subreddit itself not directly readable
  with this tooling (§3.3). No Tildes post found (§3.4).
- Lobsters comment count/score not verified — direct site bot-walled the
  fetcher; submission itself is mirror-verified (§3.2).
- gh CLI route failed with transport timeouts; GitHub facts were verified
  through GitHub web pages and api.github.com JSON instead (see Method).
- No mention-of-Drew item appeared in any web/GitHub source in this lane
  (that check belongs primarily to the Zulip lane; nothing here contradicts
  the historical “posted nothing, mentioned nowhere” pattern).
