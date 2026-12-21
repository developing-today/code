# PR Series Manifest — `developing-today/code` (`feat/id-multiplatform-suite`)

- **Schema Version:** `1`
- **Repository:** `developing-today/code`
- **Central Branch:** `feat/id-multiplatform-suite`
- **Base Ref / SHA:** `main` (`708b8e6f836017510bdb24dda5c1f058c08c5bab`)
- **Head SHA:** `SELF` (final manifest-only commit `#37`)
- **Total Commits:** `37` (`0001`..`0037`)
- **Total PRs:** `23` (`PR-01`..`PR-23`)
- **Google Drive Archive:** `https://drive.google.com/drive/folders/1ZNKbOdDAIMMA8cX3-NmCjXIwvJKca3Za` (`drive_root_id`: `1ZNKbOdDAIMMA8cX3-NmCjXIwvJKca3Za`)
- **Companion Fleet Branch:** `developing-today/fleet` → `feat/lane-operating-rules`

## Clean Merge / Rebase Apply Instructions

To cleanly reproduce or merge any prefix (or the entire series) from the numbered Google Drive patch folder:

```bash
git checkout -b feat/id-multiplatform-suite 708b8e6f836017510bdb24dda5c1f058c08c5bab
git am --3way patches/0001-*.patch patches/0002-*.patch ... patches/0037-*.patch
# Or apply the entire numbered patch directory in order:
git am --3way patches/*.patch
```

## PR Sequence & Dependency DAG

| PR        | Branch Slug                                         | Patches        | Dependencies               | Title                                                                             | Issues                                                                                                                    |
| --------- | --------------------------------------------------- | -------------- | -------------------------- | --------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------- |
| **PR-01** | `pr-01-roc-web-wasm-platform-and-embed`             | `0001`..`0003` | none                       | feat(id): standalone roc-web-wasm platform, embed element, and fleet lane rules   | Refs #14861, Refs #14862, Refs #14938                                                                                     |
| **PR-02** | `pr-02-pure-roc-libs-and-roc-stdio`                 | `0004`..`0005` | PR-01                      | feat(id): pure Roc Ui/Line/Layout/Qr/Pdf libs, platform-pure, and roc-stdio       | Refs #14056, Refs #14861                                                                                                  |
| **PR-03** | `pr-03-purity-permissions-and-id-core-layout-qr`    | `0006`..`0007` | PR-02                      | feat(id): purity algebra, Embed vs Integrate caps, layout engine, and QR helpers  | Refs #5956, Refs #5994, Refs #10405, Refs #12640, Refs #12921, Refs #14050                                                |
| **PR-04** | `pr-04-semantic-surface-lowerers-d1-idbundle`       | `0008`         | PR-03                      | feat(id): WorldSurface::Semantic, id-render lowerers, D1 URI v2, and IDBUNDLE v1  | Refs #5679, Refs #5849, Refs #13880, Refs #13889                                                                          |
| **PR-05** | `pr-05-standalone-protocol-platforms`               | `0009`         | PR-04                      | feat(id): standalone html, gopher, gemini, telnet, ssh platforms and transport    | Refs #5902, Refs #10392, Refs #13926, Refs #13929                                                                         |
| **PR-06** | `pr-06-upgrade-existing-four-games`                 | `0010`         | PR-04                      | feat(id): upgrade chess, checkers, space-invaders, tic-tac-toe with stdio/results | Refs #2053, Refs #13240, Refs #14861, Refs #14862, Refs #14938                                                            |
| **PR-07** | `pr-07-new-eight-multiplatform-games`               | `0011`         | PR-06                      | feat(id): add asteroids, pacifism, burrow, colony, orbit, cells, territory, chip8 | Refs #2053, Refs #2054, Refs #13240, Refs #13603, Refs #13605, Refs #13606                                                |
| **PR-08** | `pr-08-viewers-sheets-notebooks-explorer-qr`        | `0012`         | PR-04                      | feat(id): add docs, decks, image, media, sheets, notebook, file, graph, qr apps   | Refs #5970, Refs #5971, Refs #10235, Refs #13888                                                                          |
| **PR-09** | `pr-09-protocol-viewers-qotd-recs-and-pure-layout`  | `0013`         | PR-05, PR-08               | feat(id): add protocol viewers, qotd, recommendations, and pure layout meta-app   | Refs #5732, Refs #5902, Refs #9140, Refs #13926, Refs #13929                                                              |
| **PR-10** | `pr-10-social-and-communications-apps`              | `0014`         | PR-04                      | feat(id): add irc, phpbb, twitter, instagram, and sticky-didit apps               | Refs #2031, Refs #2049, Refs #2051, Refs #2054, Refs #3790, Refs #9128, Refs #13096, Refs #13787                          |
| **PR-11** | `pr-11-knowledge-and-productivity-apps`             | `0015`         | PR-04                      | feat(id): add notion, obsidian, jira, core-graph, mind-map, and sketch apps       | Refs #2048, Refs #3424, Refs #5678, Refs #5845, Refs #6436, Refs #6513, Refs #9201, Refs #13608, Refs #13609, Refs #14037 |
| **PR-12** | `pr-12-default-view-app-tui-and-wasm-launcher`      | `0016`         | PR-07, PR-09, PR-10, PR-11 | feat(id): add default-view app, TUI default view, and unified WASM launcher       | Refs #1071, Refs #12821                                                                                                   |
| **PR-13** | `pr-13-default-id-home-web-apis-and-bugfixes`       | `0017`         | PR-12                      | feat(web): Default id Layout View, multi-platform APIs, and #176/#17070 fixes     | Fixes #176, Fixes #17070, Refs #2037, Refs #2038, Refs #2039, Refs #5834, Refs #7849                                      |
| **PR-14** | `pr-14-lounge-app-manifest-alignment-and-e2e-suite` | `0018`..`0020` | PR-13                      | test(e2e): add lounge app, manifest alignment, layout fix, and 4-tier E2E suite   | Refs #13926, Refs #14056                                                                                                  |
| **PR-15** | `pr-15-authoritative-pr-series-manifest`            | `0021`         | PR-14                      | docs(repo): add authoritative PR_SERIES_MANIFEST for clean 15-PR merge series     | Refs #11967                                                                                                               |
| **PR-16** | `pr-16-default-home-acid-persistence`               | `0022`         | PR-13                      | feat(web): persist DefaultHomeState to ACID id-store redb and blobs               | Refs #176, Refs #2037, Refs #2038, Refs #2039                                                                             |
| **PR-17** | `pr-17-tui-worldhub-wasm-multiplexing`              | `0023`         | PR-12                      | feat(id): wire live WorldHub WASM pane multiplexing in id-tui-shell               | Refs #1071, Refs #12821                                                                                                   |
| **PR-18** | `pr-18-id-serve-multi-protocol-listeners`           | `0024`         | PR-05                      | feat(id): wire html, gopher, gemini, and telnet listeners in id serve             | Refs #5902, Refs #10392, Refs #13926, Refs #13929                                                                         |
| **PR-19** | `pr-19-e2e-branch-probes-and-stdio-display`         | `0025`         | PR-14                      | fix(e2e): fix Drive branch detection, E2E probes, and roc-stdio ID_DISPLAY        | Refs #14056, Refs #14861                                                                                                  |
| **PR-20** | `pr-20-id-web-canonical-multiapp-http-surface`      | `0026`         | PR-16                      | feat(web): port multi-app, viewers, layout, and caps HTTP surface into id-web     | Refs #176, Refs #2054, Refs #5678, Refs #13888, Refs #13889, Refs #17070                                                  |
| **PR-21** | `pr-21-live-multi-protocol-e2e-bootstrap-and-cdp`   | `0027`..`0029` | PR-18, PR-19, PR-20        | feat(e2e): bootstrap live multi-protocol id serve and harden CDP/PDF checks       | Refs #2053, Refs #2054, Refs #13889, Refs #13926, Refs #14861                                                             |
| **PR-22** | `pr-22-tier5-stdio-utf8-and-web-hardening`          | `0030`..`0036` | PR-19, PR-20, PR-21        | fix(id): enforce roc-stdio RFC 3629 UTF-8 and harden id-web/id-store              | Refs #176, Refs #14861                                                                                                    |
| **PR-23** | `pr-23-final-authoritative-pr-series-manifest`      | `0037`         | PR-15, PR-17, PR-22        | docs(repo): update authoritative PR_SERIES_MANIFEST for full 37-commit series     | Refs #11967                                                                                                               |

## Detailed PR Specifications

### PR-01: feat(id): standalone roc-web-wasm platform, embed element, and fleet lane rules

- **Branch Slug:** `pr-01-roc-web-wasm-platform-and-embed`
- **Patch Range:** `0001`..`0003`
- **Labels:** `area/id`, `platform/wasm`, `enhancement`
- **Dependencies:** none
- **Issues:** none | Refs #14861, Refs #14862, Refs #14938

Introduces the standalone import-free roc-web-wasm browser platform, extracts chess/checkers/space-invaders/tic-tac-toe into pure generic game packages, fixes renderer.mjs style-span handling, adds <roc-wasm-app> with isolated CapBridge/WasmSessionPool, and codifies direct GitHub fallback and multi-blocker DAG rules.

**Commits & Numbered Patches:**

- `0001` — `703f02d5` (`703f02d5945c1eb00b2e64a7a0e722ccc0ca1c0c`) — `0001-feat-id-add-standalone-roc-web-wasm-platform-and-gen.patch` — feat(id): add standalone roc-web-wasm platform and generic Roc game packages
- `0002` — `1ac079ad` (`1ac079ad4625f65fd8b8cb2ddd110cec4ad02c63`) — `0002-docs-repo-codify-direct-GitHub-fallback-parallel-DAG.patch` — docs(repo): codify direct GitHub fallback, parallel DAGs, and fresh-lane fleet rules
- `0003` — `fa243048` (`fa2430487ba7167f25407d79bf9c287b458b7c0b`) — `0003-fix-id-fix-roc-web-wasm-style-spans-and-add-embed-cu.patch` — fix(id): fix roc-web-wasm style spans and add embed custom element

**Apply Commands:**

```bash
git checkout -b pr-01-roc-web-wasm-platform-and-embed main
git am --3way patches/0001-feat-id-add-standalone-roc-web-wasm-platform-and-gen.patch patches/0002-docs-repo-codify-direct-GitHub-fallback-parallel-DAG.patch patches/0003-fix-id-fix-roc-web-wasm-style-spans-and-add-embed-cu.patch
```

**Verification Commands:**

```bash
node pkgs/id/examples/roc-web-wasm/test/renderer.test.mjs
node pkgs/id/examples/roc-web-wasm/test/smoke.mjs
```

### PR-02: feat(id): pure Roc Ui/Line/Layout/Qr/Pdf libs, platform-pure, and roc-stdio

- **Branch Slug:** `pr-02-pure-roc-libs-and-roc-stdio`
- **Patch Range:** `0004`..`0005`
- **Labels:** `area/id`, `platform/stdio`, `roc`
- **Dependencies:** PR-01
- **Issues:** none | Refs #14056, Refs #14861

Adds pure platform-agnostic Roc libraries (Ui.roc, Line.roc, id-layout Layout.roc, id-qr Qr.roc, id-pdf Pdf.roc), compile-time capability-free platform-pure.roc, standalone x64musl line-oriented roc-stdio platform (zero 0x1B ESC bytes), and OP_LAYOUT support in native_worker.zig and world_native.rs.

**Commits & Numbered Patches:**

- `0004` — `4b24ae8f` (`4b24ae8f752ec07ca26ca25ebce857ab4f43ad2e`) — `0004-feat-id-add-pure-Roc-Ui-Line-Layout-Qr-Pdf-libraries.patch` — feat(id): add pure Roc Ui, Line, Layout, Qr, Pdf libraries and platform-pure
- `0005` — `2c059d54` (`2c059d54f866f6f87e33663c3ce224ede6d027ef`) — `0005-feat-id-add-roc-stdio-x64musl-platform-and-OP_LAYOUT.patch` — feat(id): add roc-stdio x64musl platform and OP_LAYOUT native worker support

**Apply Commands:**

```bash
git checkout -b pr-02-pure-roc-libs-and-roc-stdio main
git am --3way patches/0004-feat-id-add-pure-Roc-Ui-Line-Layout-Qr-Pdf-libraries.patch patches/0005-feat-id-add-roc-stdio-x64musl-platform-and-OP_LAYOUT.patch
```

**Verification Commands:**

```bash
bash pkgs/id/examples/roc-world/test-platform-pure.sh
bash pkgs/id/examples/roc-stdio/test/smoke.sh
```

### PR-03: feat(id): purity algebra, Embed vs Integrate caps, layout engine, and QR helpers

- **Branch Slug:** `pr-03-purity-permissions-and-id-core-layout-qr`
- **Patch Range:** `0006`..`0007`
- **Labels:** `area/id`, `security/permissions`, `enhancement`
- **Dependencies:** PR-02
- **Issues:** none | Refs #5956, Refs #5994, Refs #10405, Refs #12640, Refs #12921, Refs #14050

Implements structural PurityClass (Pure vs Impure), Embed containment vs Integrate upsert-union composition algebra, Tier 0-3 layout introspection ladder in id-caps, Rust mirror layout engine (12 presets, deterministic solver, XL/LG/MD/SM), QR render/decode helpers in id-core, and 256 MiB MediaStream ceiling in id-store.

**Commits & Numbered Patches:**

- `0006` — `d40e83fc` (`d40e83fcabff5d3234d337b78956163ac8b25d60`) — `0006-feat-id-add-purity-algebra-composition-isolation-and.patch` — feat(id): add purity algebra, composition isolation, and Tier 0-3 caps in id-caps
- `0007` — `a93ca20a` (`a93ca20a4452230e5b82db1e8dfac91a69d250ad`) — `0007-feat-id-add-id-core-layout-engine-QR-render-decode-h.patch` — feat(id): add id-core layout engine, QR render/decode helpers, and harden media ceiling

**Apply Commands:**

```bash
git checkout -b pr-03-purity-permissions-and-id-core-layout-qr main
git am --3way patches/0006-feat-id-add-purity-algebra-composition-isolation-and.patch patches/0007-feat-id-add-id-core-layout-engine-QR-render-decode-h.patch
```

**Verification Commands:**

```bash
cargo test --manifest-path pkgs/id/Cargo.toml -p id-caps
cargo test --manifest-path pkgs/id/Cargo.toml -p id-core --features web,world --lib layout
cargo test --manifest-path pkgs/id/Cargo.toml -p id-store --lib media
```

### PR-04: feat(id): WorldSurface::Semantic, id-render lowerers, D1 URI v2, and IDBUNDLE v1

- **Branch Slug:** `pr-04-semantic-surface-lowerers-d1-idbundle`
- **Patch Range:** `0008`..`0008`
- **Labels:** `area/id`, `platform/html`, `enhancement`
- **Dependencies:** PR-03
- **Issues:** none | Refs #5679, Refs #5849, Refs #13880, Refs #13889

Adds WorldSurface::Semantic with escape-free text_projection, zero-dependency id-render lowerers for native zero-WASM HTML5 (+ <roc-wasm-app> WASM-in-HTML with <noscript>), ANSI/plain terminal, RFC 1436 Gopher, and Gemtext/Gemini, canonical D1 id:// v2 URI parser, IDBUNDLE/1 BLAKE3 codec, and validated app.toml [platforms].

**Commits & Numbered Patches:**

- `0008` — `35559c37` (`35559c37edf68a11bdc30dae48abdf9970892de9`) — `0008-feat-id-add-Semantic-surface-id-render-lowerers-D1-U.patch` — feat(id): add Semantic surface, id-render lowerers, D1 URI v2, and IDBUNDLE v1

**Apply Commands:**

```bash
git checkout -b pr-04-semantic-surface-lowerers-d1-idbundle main
git am --3way patches/0008-feat-id-add-Semantic-surface-id-render-lowerers-D1-U.patch
```

**Verification Commands:**

```bash
cargo test --manifest-path pkgs/id/Cargo.toml -p id-render
cargo test --manifest-path pkgs/id/Cargo.toml -p id-core --features web,world --lib semantic
cargo test --manifest-path pkgs/id/Cargo.toml -p id-core --features web,world --lib idbundle
```

### PR-05: feat(id): standalone html, gopher, gemini, telnet, ssh platforms and transport

- **Branch Slug:** `pr-05-standalone-protocol-platforms`
- **Patch Range:** `0009`..`0009`
- **Labels:** `area/id`, `protocols`, `enhancement`
- **Dependencies:** PR-04
- **Issues:** none | Refs #5902, Refs #10392, Refs #13926, Refs #13929

Adds id-platform-html, id-platform-gopher (+ /compat/gopher gateway), id-platform-gemini (TLS + /compat/gemini gateway), id-worlds world_telnet (RFC 854/1073/1091 IAC + #13929 Q4 plaintext gate), multi_transport asymmetric carrier routing/revocation contract, ssh line: mode, and 5 Roc protocol platforms.

**Commits & Numbered Patches:**

- `0009` — `16cc01b2` (`16cc01b24745109c104c175a94f65d9f1082fa28`) — `0009-feat-id-add-standalone-html-gopher-gemini-telnet-and.patch` — feat(id): add standalone html, gopher, gemini, telnet, and ssh platforms

**Apply Commands:**

```bash
git checkout -b pr-05-standalone-protocol-platforms main
git am --3way patches/0009-feat-id-add-standalone-html-gopher-gemini-telnet-and.patch
```

**Verification Commands:**

```bash
cargo test --manifest-path pkgs/id/Cargo.toml -p id-platform-html -p id-platform-gopher -p id-platform-gemini
cargo test --manifest-path pkgs/id/Cargo.toml -p id-worlds --lib world_telnet
cargo test --manifest-path pkgs/id/Cargo.toml -p id-worlds --lib multi_transport
```

### PR-06: feat(id): upgrade chess, checkers, space-invaders, tic-tac-toe with stdio/results

- **Branch Slug:** `pr-06-upgrade-existing-four-games`
- **Patch Range:** `0010`..`0010`
- **Labels:** `area/id`, `apps/games`, `enhancement`
- **Dependencies:** PR-04
- **Issues:** none | Refs #2053, Refs #13240, Refs #14861, Refs #14862, Refs #14938

Upgrades chess, checkers, space-invaders, and tic-tac-toe with validated [platforms] manifests, generic app_result records emission for the global stream, escape-free roc-stdio line-mode shims, UTF-8-safe board handling, and total snapshot restore.

**Commits & Numbered Patches:**

- `0010` — `832320b8` (`832320b87eb831ff1d173f07a5e4d2e7f257210f`) — `0010-feat-id-upgrade-chess-checkers-space-invaders-tic-ta.patch` — feat(id): upgrade chess, checkers, space-invaders, tic-tac-toe for stdio and app_result

**Apply Commands:**

```bash
git checkout -b pr-06-upgrade-existing-four-games main
git am --3way patches/0010-feat-id-upgrade-chess-checkers-space-invaders-tic-ta.patch
```

**Verification Commands:**

```bash
roc test pkgs/id/apps/chess/game/main.roc
roc test pkgs/id/apps/checkers/game/main.roc
roc test pkgs/id/apps/space-invaders/game/main.roc
roc test pkgs/id/apps/tic-tac-toe/game/main.roc
```

### PR-07: feat(id): add asteroids, pacifism, burrow, colony, orbit, cells, territory, chip8

- **Branch Slug:** `pr-07-new-eight-multiplatform-games`
- **Patch Range:** `0011`..`0011`
- **Labels:** `area/id`, `apps/games`, `enhancement`
- **Dependencies:** PR-06
- **Issues:** none | Refs #2053, Refs #2054, Refs #13240, Refs #13603, Refs #13605, Refs #13606

Adds eight platform-agnostic Roc games (deterministic fixed-point asteroids and Geometry Wars pacifism/shepard, burrow, colony, orbit, Conway cells, 8-player territory, and CHIP-8 bytecode VM) with roc-world, roc-web-wasm, and roc-stdio shims, zero-import validated WASM modules, and generic app_result emission.

**Commits & Numbered Patches:**

- `0011` — `0c433595` (`0c433595596c50d3e745e3d35e39cd36308c365b`) — `0011-feat-id-add-asteroids-pacifism-burrow-colony-orbit-c.patch` — feat(id): add asteroids, pacifism, burrow, colony, orbit, cells, territory, chip8 games

**Apply Commands:**

```bash
git checkout -b pr-07-new-eight-multiplatform-games main
git am --3way patches/0011-feat-id-add-asteroids-pacifism-burrow-colony-orbit-c.patch
```

**Verification Commands:**

```bash
for g in asteroids pacifism burrow colony orbit cells territory chip8; do roc test pkgs/id/apps/$g/game/main.roc; done
```

### PR-08: feat(id): add docs, decks, image, media, sheets, notebook, file, graph, qr apps

- **Branch Slug:** `pr-08-viewers-sheets-notebooks-explorer-qr`
- **Patch Range:** `0012`..`0012`
- **Labels:** `area/id`, `apps/viewers`, `enhancement`
- **Dependencies:** PR-04
- **Issues:** none | Refs #5970, Refs #5971, Refs #10235, Refs #13888

Adds nine multi-platform Roc viewer/compute/data apps: docs-viewer (with id-pdf PDF 1.4 export), decks, image-viewer (magic-byte MIME & terminal ladder), media-viewer (WebVTT & 256 MiB ceiling), Python sheets (#CYCLE! & sandbox refusal), Jupyter/Roclet notebook, composable file-explorer, D5 polar graph-explorer, and qr.

**Commits & Numbered Patches:**

- `0012` — `9e387913` (`9e387913d5e9c423cdfc010648ac0f094199f94e`) — `0012-feat-id-add-docs-decks-image-media-sheets-notebook-f.patch` — feat(id): add docs, decks, image, media, sheets, notebook, file, graph, and qr apps

**Apply Commands:**

```bash
git checkout -b pr-08-viewers-sheets-notebooks-explorer-qr main
git am --3way patches/0012-feat-id-add-docs-decks-image-media-sheets-notebook-f.patch
```

**Verification Commands:**

```bash
for a in docs-viewer decks image-viewer media-viewer sheets notebook file-explorer graph-explorer qr; do roc test pkgs/id/apps/$a/core/main.roc; done
python3 pkgs/id/apps/sheets/core/eval_py.py --self-test
```

### PR-09: feat(id): add protocol viewers, qotd, recommendations, and pure layout meta-app

- **Branch Slug:** `pr-09-protocol-viewers-qotd-recs-and-pure-layout`
- **Patch Range:** `0013`..`0013`
- **Labels:** `area/id`, `apps/layout`, `protocols`
- **Dependencies:** PR-05, PR-08
- **Issues:** none | Refs #5732, Refs #5902, Refs #9140, Refs #13926, Refs #13929

Adds html-viewer (XSS-sanitized Lynx/w3m TUI + WASM embed), gopher-viewer, gemini-viewer (TLS TOFU + status codes), telnet-viewer (#13929 Q4 gate), ssh-viewer (#5902 PTY cap), qotd, recommendations, and the strictly pure platform-pure.roc Embed-only recursive layout meta-app (12 presets, BG sessions).

**Commits & Numbered Patches:**

- `0013` — `e006c418` (`e006c418999c82a995d309903c28bea318c0b0ff`) — `0013-feat-id-add-html-gopher-gemini-telnet-ssh-viewers-qo.patch` — feat(id): add html, gopher, gemini, telnet, ssh viewers, qotd, recs, and layout apps

**Apply Commands:**

```bash
git checkout -b pr-09-protocol-viewers-qotd-recs-and-pure-layout main
git am --3way patches/0013-feat-id-add-html-gopher-gemini-telnet-ssh-viewers-qo.patch
```

**Verification Commands:**

```bash
for a in html-viewer gopher-viewer gemini-viewer telnet-viewer ssh-viewer qotd recommendations layout; do roc test pkgs/id/apps/$a/core/main.roc; done
```

### PR-10: feat(id): add irc, phpbb, twitter, instagram, and sticky-didit apps

- **Branch Slug:** `pr-10-social-and-communications-apps`
- **Patch Range:** `0014`..`0014`
- **Labels:** `area/id`, `apps/social`, `enhancement`
- **Dependencies:** PR-04
- **Issues:** none | Refs #2031, Refs #2049, Refs #2051, Refs #2054, Refs #3790, Refs #9128, Refs #13096, Refs #13787

Adds five multi-platform social/communications Roc apps: irc (multi-channel with composable id-layout and D3 links), phpbb (depth<=32 nested boards/moderation), twitter (microblog + ATProto DID verification), instagram (BLAKE3 media & MIME checks), and sticky-didit (concurrent revision DAG & WriterSet trust).

**Commits & Numbered Patches:**

- `0014` — `041d6518` (`041d6518f616ac6522c81454974119046dbf4f33`) — `0014-feat-id-add-irc-phpbb-twitter-instagram-and-sticky-d.patch` — feat(id): add irc, phpbb, twitter, instagram, and sticky-didit multi-platform apps

**Apply Commands:**

```bash
git checkout -b pr-10-social-and-communications-apps main
git am --3way patches/0014-feat-id-add-irc-phpbb-twitter-instagram-and-sticky-d.patch
```

**Verification Commands:**

```bash
for a in irc phpbb twitter instagram sticky-didit; do roc test pkgs/id/apps/$a/core/main.roc; done
```

### PR-11: feat(id): add notion, obsidian, jira, core-graph, mind-map, and sketch apps

- **Branch Slug:** `pr-11-knowledge-and-productivity-apps`
- **Patch Range:** `0015`..`0015`
- **Labels:** `area/id`, `apps/knowledge`, `enhancement`
- **Dependencies:** PR-04
- **Issues:** none | Refs #2048, Refs #3424, Refs #5678, Refs #5845, Refs #6436, Refs #6513, Refs #9201, Refs #13608, Refs #13609, Refs #14037

Adds six multi-platform knowledge/productivity Roc apps: notion, obsidian (YAML frontmatter, wikilinks, backlinks, 3-pane id-layout), jira (Kanban + multi-blocker DAG cycle rejection), core-graph (Rummager + Cobweb transclusion), mind-map (stable-ID cycle-rejecting tree), and sketch (vector canvas with owner-scoped undo).

**Commits & Numbered Patches:**

- `0015` — `0e457ac5` (`0e457ac5d7d00573d5ed7a46abaf2f66c395c991`) — `0015-feat-id-add-notion-obsidian-jira-core-graph-mind-map.patch` — feat(id): add notion, obsidian, jira, core-graph, mind-map, and sketch apps

**Apply Commands:**

```bash
git checkout -b pr-11-knowledge-and-productivity-apps main
git am --3way patches/0015-feat-id-add-notion-obsidian-jira-core-graph-mind-map.patch
```

**Verification Commands:**

```bash
for a in notion obsidian jira core-graph mind-map sketch; do roc test pkgs/id/apps/$a/core/main.roc; done
```

### PR-12: feat(id): add default-view app, TUI default view, and unified WASM launcher

- **Branch Slug:** `pr-12-default-view-app-tui-and-wasm-launcher`
- **Patch Range:** `0016`..`0016`
- **Labels:** `area/id`, `ui/tui`, `platform/wasm`
- **Dependencies:** PR-07, PR-09, PR-10, PR-11
- **Issues:** none | Refs #1071, Refs #12821

Adds packaged pkgs/id/apps/default-view (roc-world, roc-web-wasm, roc-stdio with zero-ESC 5-page switching), id-tui-shell default_view module (XL/LG/MD/SM column breakpoints with restarts=0), and updates roc-web-wasm build-apps.sh and the categorized multi-app browser launcher with WasmSessionPool layout presets.

**Commits & Numbered Patches:**

- `0016` — `b9bfbc80` (`b9bfbc80570588728ada3aada1c8910aabea28e5`) — `0016-feat-id-add-default-view-app-TUI-default-view-and-un.patch` — feat(id): add default-view app, TUI default view, and unified multi-app WASM launcher

**Apply Commands:**

```bash
git checkout -b pr-12-default-view-app-tui-and-wasm-launcher main
git am --3way patches/0016-feat-id-add-default-view-app-TUI-default-view-and-un.patch
```

**Verification Commands:**

```bash
roc test pkgs/id/apps/default-view/core/main.roc
cargo test --manifest-path pkgs/id/Cargo.toml -p id-tui-shell
```

### PR-13: feat(web): Default id Layout View, multi-platform APIs, and #176/#17070 fixes

- **Branch Slug:** `pr-13-default-id-home-web-apis-and-bugfixes`
- **Patch Range:** `0017`..`0017`
- **Labels:** `area/web`, `area/home`, `bug`, `enhancement`
- **Dependencies:** PR-12
- **Issues:** Fixes #176, Fixes #17070 | Refs #2037, Refs #2038, Refs #2039, Refs #5834, Refs #7849

Upgrades GET / (and /default-home) in id-web with the 5-region responsive Default id Layout View (QOTD, XSS-safe global all-id stream, center Explorer+D5 Graph, merged Recent+Recs+Activity, Open/Background app tabs with contained <roc-wasm-app>), zero-JS /?mode=zero-js and /?view= 5-page switching, /native/{app}, /embed/{app}, /compat/{gopher,gemini}/*, scoped /hash/{hash} isolation (#176), and #17070 draft fix.

**Commits & Numbered Patches:**

- `0017` — `4575e3a0` (`4575e3a05428fbf1d7c921227ecfd87a7b607c5b`) — `0017-feat-web-add-Default-id-Layout-View-multi-platform-A.patch` — feat(web): add Default id Layout View, multi-platform APIs, and #176/#17070 fixes

**Apply Commands:**

```bash
git checkout -b pr-13-default-id-home-web-apis-and-bugfixes main
git am --3way patches/0017-feat-web-add-Default-id-Layout-View-multi-platform-A.patch
```

**Verification Commands:**

```bash
cargo test --manifest-path pkgs/id/Cargo.toml -p id-web --lib default_home
cargo test --manifest-path pkgs/id/Cargo.toml -p id-web --lib hash_redirect
cd pkgs/id/web && bun test src/draft-store.test.ts
```

### PR-14: test(e2e): add lounge app, manifest alignment, layout fix, and 4-tier E2E suite

- **Branch Slug:** `pr-14-lounge-app-manifest-alignment-and-e2e-suite`
- **Patch Range:** `0018`..`0020`
- **Labels:** `area/id`, `testing/e2e`, `bug`
- **Dependencies:** PR-13
- **Issues:** none | Refs #13926, Refs #14056

Packages lounge as the 42nd multi-platform app (UTF-8 Line.sanitize, web/plaza parity), adds validated purity/default_composition_mode fields to AppInfo with a 42-app discover_apps integration test, maps layout JSON recursion limit errors to MaxDepthExceeded, and adds the dependency-free 4-tier opaque-box E2E harness.

**Commits & Numbered Patches:**

- `0018` — `cbd30626` (`cbd30626056c20eb0517a1ccac78b79a9054a68c`) — `0018-feat-id-add-lounge-app-manifest-purity-mode-fields-a.patch` — feat(id): add lounge app, manifest purity/mode fields, and 42-app discovery test
- `0019` — `cf13259c` (`cf13259c38082403290b8ad8be08f71c4ba1cc51`) — `0019-test-e2e-add-opaque-box-4-tier-multiplatform-E2E-tes.patch` — test(e2e): add opaque-box 4-tier multiplatform E2E test harness
- `0020` — `13f96630` (`13f96630376c34beed6982a9b914a6c2964e4c3d`) — `0020-fix-id-map-JSON-recursion-limit-to-MaxDepthExceeded-.patch` — fix(id): map JSON recursion limit to MaxDepthExceeded and align E2E probes

**Apply Commands:**

```bash
git checkout -b pr-14-lounge-app-manifest-alignment-and-e2e-suite main
git am --3way patches/0018-feat-id-add-lounge-app-manifest-purity-mode-fields-a.patch patches/0019-test-e2e-add-opaque-box-4-tier-multiplatform-E2E-tes.patch patches/0020-fix-id-map-JSON-recursion-limit-to-MaxDepthExceeded-.patch
```

**Verification Commands:**

```bash
roc test pkgs/id/apps/lounge/core/main.roc
cargo test --manifest-path pkgs/id/Cargo.toml -p id-cli --lib app_manifest
node pkgs/id/tests/e2e_multiplatform/bin/run-e2e.mjs --tier 1,2 --suite permissions --target-repo . --fleet-repo ../fleet
```

### PR-15: docs(repo): add authoritative PR_SERIES_MANIFEST for clean 15-PR merge series

- **Branch Slug:** `pr-15-authoritative-pr-series-manifest`
- **Patch Range:** `0021`..`0021`
- **Labels:** `documentation`, `release/pr-series`
- **Dependencies:** PR-14
- **Issues:** none | Refs #11967

Publishes the single authoritative PR_SERIES_MANIFEST.json and PR_SERIES_MANIFEST.md mapping all 21 commits on feat/id-multiplatform-suite into 15 contiguous, DAG-ordered PRs synchronized 1:1 with the Google Drive antigravity-patches archive, including Feature #30 (#11967 Bedside & Away) out-of-scope triage.

**Commits & Numbered Patches:**

- `0021` — `2876dfe8` (`2876dfe88943bfecacfabf14e10ebf7d0f6e9e5b`) — `0021-docs-repo-add-PR_SERIES_MANIFEST.patch` — docs(repo): add PR_SERIES_MANIFEST

**Apply Commands:**

```bash
git checkout -b pr-15-authoritative-pr-series-manifest main
git am --3way patches/0021-docs-repo-add-PR_SERIES_MANIFEST.patch
```

**Verification Commands:**

```bash
node pkgs/id/tests/e2e_multiplatform/bin/run-e2e.mjs --suite pipeline --target-repo . --fleet-repo ../fleet --base-ref main --head-ref feat/id-multiplatform-suite --drive-mode live
```

### PR-16: feat(web): persist DefaultHomeState to ACID id-store redb and blobs

- **Branch Slug:** `pr-16-default-home-acid-persistence`
- **Patch Range:** `0022`..`0022`
- **Labels:** `area/web`, `area/storage`, `enhancement`
- **Dependencies:** PR-13
- **Issues:** none | Refs #176, Refs #2037, Refs #2038, Refs #2039

Persists id-web DefaultHomeState (global stream posts and replies, QOTD entries, live app sessions, and #176 scoped store) to ACID redb tables and content-addressed blobs via id-store so mutations survive server restarts cleanly.

**Commits & Numbered Patches:**

- `0022` — `f14cda67` (`f14cda677f9714221320f72868708adc29622bfb`) — `0022-feat-web-persist-DefaultHomeState-to-ACID-id-store-r.patch` — feat(web): persist DefaultHomeState to ACID id-store redb and blobs

**Apply Commands:**

```bash
git checkout -b pr-16-default-home-acid-persistence main
git am --3way patches/0022-feat-web-persist-DefaultHomeState-to-ACID-id-store-r.patch
```

**Verification Commands:**

```bash
cargo test --manifest-path pkgs/id/Cargo.toml -p id-store --lib default_home_store
cargo test --manifest-path pkgs/id/Cargo.toml -p id-web --all-features --lib default_home
```

### PR-17: feat(id): wire live WorldHub WASM pane multiplexing in id-tui-shell

- **Branch Slug:** `pr-17-tui-worldhub-wasm-multiplexing`
- **Patch Range:** `0023`..`0023`
- **Labels:** `area/id`, `ui/tui`, `platform/wasm`, `enhancement`
- **Dependencies:** PR-12
- **Issues:** none | Refs #1071, Refs #12821

Wires id-tui-shell default_view to dynamically launch and multiplex multiple concurrent child WorldHub WASM app panes inside recursive split-tree slots from the terminal Explorer while keeping backgrounded sessions alive across layout and page switches.

**Commits & Numbered Patches:**

- `0023` — `0f7061b4` (`0f7061b462dcc7b50dc2d2ff92174e1a1ee4b17a`) — `0023-feat-id-wire-live-WorldHub-WASM-pane-multiplexing-in.patch` — feat(id): wire live WorldHub WASM pane multiplexing in id-tui-shell

**Apply Commands:**

```bash
git checkout -b pr-17-tui-worldhub-wasm-multiplexing main
git am --3way patches/0023-feat-id-wire-live-WorldHub-WASM-pane-multiplexing-in.patch
```

**Verification Commands:**

```bash
cargo test --manifest-path pkgs/id/Cargo.toml -p id-tui-shell
cargo test --manifest-path pkgs/id/Cargo.toml -p id-worlds
```

### PR-18: feat(id): wire html, gopher, gemini, and telnet listeners in id serve

- **Branch Slug:** `pr-18-id-serve-multi-protocol-listeners`
- **Patch Range:** `0024`..`0024`
- **Labels:** `area/id`, `protocols`, `enhancement`
- **Dependencies:** PR-05
- **Issues:** none | Refs #5902, Refs #10392, Refs #13926, Refs #13929

Wires standalone id-platform-html, id-platform-gopher, id-platform-gemini, and id-worlds::world_telnet listeners into id serve CLI flags, enforcing each app [platforms].supported manifest declaration and the #13929 Q4 non-loopback plaintext Telnet gate.

**Commits & Numbered Patches:**

- `0024` — `688c17aa` (`688c17aa4f1a7717c6a74cbdd591e20a0ce5b8c1`) — `0024-feat-id-wire-html-gopher-gemini-and-telnet-listeners.patch` — feat(id): wire html, gopher, gemini, and telnet listeners in id serve

**Apply Commands:**

```bash
git checkout -b pr-18-id-serve-multi-protocol-listeners main
git am --3way patches/0024-feat-id-wire-html-gopher-gemini-and-telnet-listeners.patch
```

**Verification Commands:**

```bash
cargo test --manifest-path pkgs/id/Cargo.toml -p id-cli --features web,ssh
cargo test --manifest-path pkgs/id/Cargo.toml -p id-platform-html -p id-platform-gopher -p id-platform-gemini
```

### PR-19: fix(e2e): fix Drive branch detection, E2E probes, and roc-stdio ID_DISPLAY

- **Branch Slug:** `pr-19-e2e-branch-probes-and-stdio-display`
- **Patch Range:** `0025`..`0025`
- **Labels:** `area/id`, `testing/e2e`, `bug`
- **Dependencies:** PR-14
- **Issues:** none | Refs #14056, Refs #14861

Fixes Tier 3 and Tier 4 Drive branch name detection when --head-ref is HEAD, aligns E2E suite probes with canonical live endpoints, and enforces strict fail-closed ID_DISPLAY validation in the roc-stdio host.

**Commits & Numbered Patches:**

- `0025` — `ad309c80` (`ad309c807bb79ca5b16959f72cd7533e4e8ad7f3`) — `0025-fix-e2e-fix-T3-T4-Drive-branch-detection-suite-probe.patch` — fix(e2e): fix T3/T4 Drive branch detection, suite probes, and roc-stdio ID_DISPLAY

**Apply Commands:**

```bash
git checkout -b pr-19-e2e-branch-probes-and-stdio-display main
git am --3way patches/0025-fix-e2e-fix-T3-T4-Drive-branch-detection-suite-probe.patch
```

**Verification Commands:**

```bash
bash pkgs/id/examples/roc-stdio/test/smoke.sh
node pkgs/id/tests/e2e_multiplatform/bin/run-e2e.mjs --self-test
```

### PR-20: feat(web): port multi-app, viewers, layout, and caps HTTP surface into id-web

- **Branch Slug:** `pr-20-id-web-canonical-multiapp-http-surface`
- **Patch Range:** `0026`..`0026`
- **Labels:** `area/web`, `area/id`, `enhancement`
- **Dependencies:** PR-16
- **Issues:** none | Refs #176, Refs #2054, Refs #5678, Refs #13888, Refs #13889, Refs #17070

Ports the canonical multi-app, viewers (docs/PDF, decks, image, media, sheets, notebook, file-explorer, graph-explorer, qr), recursive layout, and purity/capabilities HTTP endpoints into id-web with persistent ACID id-store backing.

**Commits & Numbered Patches:**

- `0026` — `45c752eb` (`45c752ebebfbdb29136c4066fe24ea9fdbc06973`) — `0026-feat-web-port-multi-app-viewers-layout-and-caps-HTTP.patch` — feat(web): port multi-app, viewers, layout, and caps HTTP surface into id-web

**Apply Commands:**

```bash
git checkout -b pr-20-id-web-canonical-multiapp-http-surface main
git am --3way patches/0026-feat-web-port-multi-app-viewers-layout-and-caps-HTTP.patch
```

**Verification Commands:**

```bash
cargo test --manifest-path pkgs/id/Cargo.toml -p id-web --all-features --lib default_home
```

### PR-21: feat(e2e): bootstrap live multi-protocol id serve and harden CDP/PDF checks

- **Branch Slug:** `pr-21-live-multi-protocol-e2e-bootstrap-and-cdp`
- **Patch Range:** `0027`..`0029`
- **Labels:** `testing/e2e`, `protocols`, `bug`, `enhancement`
- **Dependencies:** PR-18, PR-19, PR-20
- **Issues:** none | Refs #2053, Refs #2054, Refs #13889, Refs #13926, Refs #14861

Adds live multi-protocol id serve bootstrap (HTTP, HTML, Gopher, Gemini, Telnet, SSH) to run-e2e.mjs, extracts PDF text during parse, hardens bootstrap teardown and CLI checks, and eliminates headless Chrome initial-tab CDP navigation races and crash hangs.

**Commits & Numbered Patches:**

- `0027` — `67c46778` (`67c4677857357f2a1122dfbd87715013f233f6ff`) — `0027-feat-e2e-bootstrap-live-multi-protocol-id-serve-and-.patch` — feat(e2e): bootstrap live multi-protocol id serve and pass all 143 live E2E tests
- `0028` — `3113e47a` (`3113e47a2c24516f0f5102cfe5e8c30c4dbf6a28`) — `0028-fix-e2e-extract-PDF-text-on-parse-harden-bootstrap-t.patch` — fix(e2e): extract PDF text on parse, harden bootstrap teardown, and tighten CLI checks
- `0029` — `665da890` (`665da89026ece3322c0607720a65f47313baf94a`) — `0029-fix-e2e-eliminate-Chrome-headless-initial-tab-CDP-na.patch` — fix(e2e): eliminate Chrome headless initial-tab CDP navigation race and crash hangs

**Apply Commands:**

```bash
git checkout -b pr-21-live-multi-protocol-e2e-bootstrap-and-cdp main
git am --3way patches/0027-feat-e2e-bootstrap-live-multi-protocol-id-serve-and-.patch patches/0028-fix-e2e-extract-PDF-text-on-parse-harden-bootstrap-t.patch patches/0029-fix-e2e-eliminate-Chrome-headless-initial-tab-CDP-na.patch
```

**Verification Commands:**

```bash
node pkgs/id/tests/e2e_multiplatform/bin/run-e2e.mjs --self-test
node pkgs/id/tests/e2e_multiplatform/bin/run-e2e.mjs --all --target-repo . --fleet-repo ../fleet --base-ref main --head-ref feat/id-multiplatform-suite --drive-mode live
```

### PR-22: fix(id): enforce roc-stdio RFC 3629 UTF-8 and harden id-web/id-store

- **Branch Slug:** `pr-22-tier5-stdio-utf8-and-web-hardening`
- **Patch Range:** `0030`..`0036`
- **Labels:** `area/id`, `area/web`, `security`, `bug`
- **Dependencies:** PR-19, PR-20, PR-21
- **Issues:** none | Refs #176, Refs #14861

Tier 5 security and DoS hardening across roc-stdio, id-store, id-platform-html, and id-web, plus final determinism, lint, and live WASM-in-HTML runtime remediation: enforces RFC 3629 UTF-8 validation and C1 CSI filtering in stdio_host.zig, splits default_home modules, fixes #176 alias overwrite, caps shared cumulative parser and sheets recursion depth, bounds evaluation ops with failed-depth memoization and lazy range iteration, neutralizes duplicate-cell and NameError fan-out bombs, aligns the tic-tac-toe determinism fixture hash with tracked tic-tac-toe.wasm, resolves clippy/doc warnings in id-store, id-web, and id-cli, serves allowlisted /static/roc-web-wasm/{embed,runtime,renderer}.mjs and styles.css in id-web and id-platform-html, adds data-app/data-mode/wasm-url/data-wasm attribute parity to <roc-wasm-app>, and hides .archive.N entries from /api/files/list.

**Commits & Numbered Patches:**

- `0030` — `616b57a3` (`616b57a32f188679a95e91e92bc229d5f15ae68e`) — `0030-fix-id-enforce-RFC-3629-UTF-8-and-C1-CSI-filtering-i.patch` — fix(id): enforce RFC 3629 UTF-8 and C1 CSI filtering in roc-stdio host
- `0031` — `bf0f229e` (`bf0f229ee4329d487c127414c25ec175a2f091ed`) — `0031-fix-web-split-default_home-cap-parser-recursion-and-.patch` — fix(web): split default_home, cap parser recursion, and fix #176 alias overwrite
- `0032` — `b831b40c` (`b831b40c1b5177665f2ad8314ddb5e46085d1c2f`) — `0032-fix-web-enforce-shared-cumulative-recursion-depth-in.patch` — fix(web): enforce shared cumulative recursion depth in sheets evaluator
- `0033` — `04ef2975` (`04ef2975c14c9dc37c8f03f55acb168b397ca4b3`) — `0033-fix-web-bound-sheet-eval-ops-memoize-failed-depth-an.patch` — fix(web): bound sheet eval ops, memoize failed depth, and iterate ranges lazily
- `0034` — `08ddfeaf` (`08ddfeafc8ac1b4416b6ac92f0a2db0722f1f891`) — `0034-fix-web-stop-duplicate-cell-and-NameError-fan-out-bo.patch` — fix(web): stop duplicate-cell and NameError fan-out bombs and pre-trim cells
- `0035` — `682eb0a2` (`682eb0a22cfffec9fb18d2b1f26434d73524b7aa`) — `0035-fix-id-align-tic-tac-toe-determinism-fixture-hash-an.patch` — fix(id): align tic-tac-toe determinism fixture hash and fix clippy warnings
- `0036` — `c532e556` (`c532e556958768cd71bec2ed31a0f2c886870f65`) — `0036-fix-web-serve-roc-web-wasm-embed-assets-and-support-.patch` — fix(web): serve roc-web-wasm embed assets and support data-* attributes

**Apply Commands:**

```bash
git checkout -b pr-22-tier5-stdio-utf8-and-web-hardening main
git am --3way patches/0030-fix-id-enforce-RFC-3629-UTF-8-and-C1-CSI-filtering-i.patch patches/0031-fix-web-split-default_home-cap-parser-recursion-and-.patch patches/0032-fix-web-enforce-shared-cumulative-recursion-depth-in.patch patches/0033-fix-web-bound-sheet-eval-ops-memoize-failed-depth-an.patch patches/0034-fix-web-stop-duplicate-cell-and-NameError-fan-out-bo.patch patches/0035-fix-id-align-tic-tac-toe-determinism-fixture-hash-an.patch patches/0036-fix-web-serve-roc-web-wasm-embed-assets-and-support-.patch
```

**Verification Commands:**

```bash
bash pkgs/id/examples/roc-stdio/test/smoke.sh
cargo test --manifest-path pkgs/id/Cargo.toml -p id-store --lib default_home_store
cargo test --manifest-path pkgs/id/Cargo.toml -p id-web --all-features --lib default_home
cargo test --manifest-path pkgs/id/Cargo.toml --features web,ssh --test cli_integration test_world_verify_rejects_agree_but_mismatch_header
cargo test --manifest-path pkgs/id/Cargo.toml -p id-platform-html
node pkgs/id/examples/roc-web-wasm/test/renderer.test.mjs
```

### PR-23: docs(repo): update authoritative PR_SERIES_MANIFEST for full 37-commit series

- **Branch Slug:** `pr-23-final-authoritative-pr-series-manifest`
- **Patch Range:** `0037`..`0037`
- **Labels:** `documentation`, `release/pr-series`
- **Dependencies:** PR-15, PR-17, PR-22
- **Issues:** none | Refs #11967

Publishes the final authoritative PR_SERIES_MANIFEST.json and PR_SERIES_MANIFEST.md mapping all 37 commits on feat/id-multiplatform-suite into 23 contiguous, DAG-ordered PRs synchronized 1:1 with the Google Drive antigravity-patches archive, including Feature #30 (#11967 Bedside & Away) out-of-scope triage.

**Commits & Numbered Patches:**

- `0037` — SELF — `0037-docs-repo-add-PR_SERIES_MANIFEST.patch` — docs(repo): add PR_SERIES_MANIFEST

**Apply Commands:**

```bash
git checkout -b pr-23-final-authoritative-pr-series-manifest main
git am --3way patches/0037-docs-repo-add-PR_SERIES_MANIFEST.patch
```

**Verification Commands:**

```bash
node pkgs/id/tests/e2e_multiplatform/bin/run-e2e.mjs --suite pipeline --target-repo . --fleet-repo ../fleet --base-ref main --head-ref feat/id-multiplatform-suite --drive-mode live
```

## Out-of-Scope Issue Triage

| Feature # | Title          | Issues | Disposition     | Rationale                                                                                                                                                                                                    |
| --------: | -------------- | ------ | --------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
|        30 | Bedside & Away | #11967 | `separate_repo` | Issue #11967 (Bedside & Away) is a separate standalone product epic tracked outside the core developing-today/code id multi-platform app suite and is intentionally triaged out of scope for this PR series. |
