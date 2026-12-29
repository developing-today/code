# Archivist's Conspiracy (`archivist`)

> Canonical per-game specification for `#28437` and `#28315`.

## Metadata

| Field                  | Value                                                                                          |
| ---------------------- | ---------------------------------------------------------------------------------------------- |
| **Slug**               | `archivist`                                                                                    |
| **Title**              | Archivist's Conspiracy                                                                         |
| **Status**             | `implemented-on-main`                                                                          |
| **Type**               | `game`                                                                                         |
| **Genre / Tags / Era** | Forensic deduction / investigation puzzle; narrative, graph-evidence, pure; indie-deduction    |
| **Catalog Issue(s)**   | #28437, #28453 (Set 8), #28454 (Set 9)                                                         |
| **Program Issue(s)**   | #28319 (Modern Indie Strategy, Rule-Mutation & Forensic Deduction)                             |
| **Code Location**      | `pkgs/id/packages/id-archivists-conspiracy/ and pkgs/id/examples/archivists-conspiracy-stdio/` |
| **Drive Provenance**   | ROC Arcade Program dossier `02-steam-itch-aptoide-genre-taxonomy.md` & `#28319`.               |
| **Last Verified**      | `2026-12-20` (inspected against `main` @ `94319ed2` and branch `55089d57d0`)                   |

## Core Concept

Forensic archival deduction game built on a pure Roc package (`id-archivists-conspiracy`). Cross-reference records, identify contradictions, reconstruct timelines, and submit provable conclusions without relying on luck or twitch reflexes.

## Mechanics

- **Document Cross-Referencing:** Inspect artifacts, timestamps, and witness testimonies; link corroborating or contradicting claims.
- **Deduction Verification:** Submit hypothesis tuples checked deterministically against ground-truth graph relations.

## Features

- **Natural ID-Graph Fit:** Clues and contradictions mirror graph triples and immutable revisions.
- **Multi-Host Ready:** Text-native design makes it a prime candidate for BBS/telnet/SSH/Gopher/Gemini parity (`#28318`).

## Tech & Protocol Contracts

- **`app.toml` Targets:** host-native (see Code Location)
- **Default Surface / Line Mode:** `canvas/web` / `n/a`
- **Web Route / Wasm Bundle:** `n/a` / `n/a`
- **Purity & Permissions:** `host-managed` · permissions: `see source`
- **Graph Schema:** `id.archivists-conspiracy/v1` (target schema for clue graph, submitted deductions, and replay log)
- **Determinism & Replay Contract:** Runs record canonical inputs, seed, and exact validator object ID so any client or verifier can replay them side-effect-free (mocking impure inputs on the originating tick) at full CPU speed (`#28438`, `#28444`).
- **Iroh Signing & P2P:** Verified online runs carry signatures checkable against official Launchpad keys (or the hosting peer server's chain) and are discoverable via Iroh/DHT (`#28444`).
- **Offline Audit Flag:** Any run produced offline or without live server verification MUST carry an explicit offline/unverified flag and sort transparently against server-verified entries.

## Numeric Values & Tuning Targets

| Field                  | Value / Target                                   |
| ---------------------- | ------------------------------------------------ |
| Package location       | `pkgs/id/packages/id-archivists-conspiracy/`     |
| Current runner         | `pkgs/id/examples/archivists-conspiracy-stdio/`  |
| Protocol parity target | telnet / SSH / Gopher / Gemini / HTML (`#28318`) |

## UX & Accessibility Rules

- Keyboard-driven search/filter over discovered clues.
- Accessible high-contrast typography and persistent notebook summary.

## Code, Tests & Assets Links

- Source: `pkgs/id/packages/id-archivists-conspiracy/ and pkgs/id/examples/archivists-conspiracy-stdio/`
- Manifest: no standalone `pkgs/id/apps/<slug>/app.toml` on `main` (see code path above)
- Template: [`TEMPLATE.md`](TEMPLATE.md)
- Master Index: [`INDEX.md`](INDEX.md)
- Program Status: [`../STATUS.md`](../STATUS.md)
- Gaps & Issues: [`../GAPS_AND_ISSUES.md`](../GAPS_AND_ISSUES.md)
