# Research-Inventory Triage — Clients & Shells Part 2: Accessibility, Audio, Native Shell, & Renderers

- **Snapshot commit**: `1fa949378b2941fc14ec377e250676f6400b8784`
- **Generated (UTC)**: `2026-12-09T23:31:13Z`
- **Tracking**: Refs #20788, Refs #18437, Refs #20785
- **Scope**: 10 un-issued `clients-and-shells` entries from `pkgs/id/book/research/idea-inventory.toml` (`IDEA-0345`, `IDEA-0346`, `IDEA-0347`, `IDEA-0352`, `IDEA-0354`, `IDEA-0355`, `IDEA-0357`, `IDEA-0546`, `IDEA-0640`, `IDEA-0642`).
- **Dedupe evidence**: Checked live open GitHub issues (`#21481`, `#21535`, `#21537`, `#194`) and `pkgs/id/book/research/idea-inventory.toml`.
- **Producer verification**: `compiled_by_producer: false` (`statically_audited_only`).

## 1. Entry Accounting Table (10 Entries)

| Entry ID    | Tier | Disposition                  | Target Packet / Existing Issue / Reason                                                                                                            |
| ----------- | ---- | ---------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------- |
| `IDEA-0345` | 3    | **Clustered -> Packet C2-C** | Wire a bold font asset in the native shell renderer so bold UI spans are visually distinct.                                                        |
| `IDEA-0346` | 3    | **Clustered -> Packet C2-E** | Burrow blocked-dig semantics distinguishing attempted moves from successful excavations in the oracle.                                             |
| `IDEA-0347` | 3    | **Clustered -> Packet C2-E** | Capture a real-client Keybase Seitan accept sample (`#194` capture blocker).                                                                       |
| `IDEA-0352` | 3    | **Clustered -> Packet C2-D** | Give `id-render` a fixture-based preview consumer comparing native and web action IDs and a11y roles.                                              |
| `IDEA-0354` | 3    | **Clustered -> Packet C2-C** | Native reference shell with a settled WIT/component-model boundary for hosted components.                                                          |
| `IDEA-0355` | 3    | **Clustered -> Packet C2-C** | One `id-shell` v1 contract across missing shells (Android, more-shells v2 completion rung, third-party).                                           |
| `IDEA-0357` | 3    | **Clustered -> Packet C2-D** | Semantic presentation: one tagged state consumed by many renderers with portable theme format.                                                     |
| `IDEA-0546` | 3    | **Deduped -> open `#21481`** | VRChat-style static Performance Rank budgets and trust-tiered safety shields is verbatim `#21481`.                                                 |
| `IDEA-0640` | 2    | **Clustered -> Packet C2-A** | WCAG 2.2 AA lowering, UAX #9 BiDi isolation + Trojan-Source stripping, and UAX #29/#11 cell widths in `id-render` and `id-tui-shell`.              |
| `IDEA-0642` | 2    | **Clustered -> Packet C2-B** | Declarative audio, music, spatial sound, and speech components (`audio-cue`, `music-score`, `ambient-loop`, `spatial-source`, `speech-utterance`). |

## 2. Issue-Ready Packets

### Packet C2-A: WCAG 2.2 AA lowering, UAX #9 BiDi / Trojan-Source stripping, and UAX #29/#11 cell widths

- **Proposed title**: `feat(id-render,id-tui-shell): implement WCAG 2.2 AA lowering, UAX #9 BiDi/Trojan-Source stripping, and UAX #29/#11 widths`
- **Covers**: `IDEA-0640`
- **Problem statement**: `id-render/src/lower_semantic.rs` and `id-tui-shell` lack dynamic `<html lang dir>`, WCAG 2.2 AA ARIA widgets/reduced-motion/forced-colors support, UAX #9 BiDi Trojan-Source stripping, and accurate UAX #29/#11 terminal cell widths.
- **Acceptance criteria**:
  1. Emit dynamic `lang`/`dir`, WCAG 2.2 AA focus/target/ARIA widgets, and strip Trojan-Source BiDi controls.
  2. Enforce UAX #29 grapheme / UAX #11 East Asian width calculations in `id-tui-shell`.

### Packet C2-B: Declarative audio, music, spatial sound, and speech primitives in `Ui.roc` and `id-render`

- **Proposed title**: `feat(id-ui,id-render): add declarative audio-cue, music-score, ambient-loop, spatial-source, and speech-utterance primitives`
- **Covers**: `IDEA-0642`
- **Problem statement**: Worlds cannot declare sound effects, MIDI/XM/MML music, ambient loops, spatial audio, or speech utterances portably across renderers.
- **Acceptance criteria**:
  1. Add the five pure declarative audio primitives to `Ui.roc` and `id-render` with graceful silent/caption degradations.

### Packet C2-C: Native reference shell (WIT boundary + bold font) and `id-shell` v1 multi-surface roadmap

- **Proposed title**: `feat(id-shell): settle native reference shell WIT boundary, wire bold font asset, and define Android/v2 shell contract targets`
- **Covers**: `IDEA-0354`, `IDEA-0355`, `IDEA-0345`
- **Problem statement**: The native reference shell needs a settled WIT/component-model host boundary and bold font rendering, while Android and third-party shells need the `id-shell` v1 conformance checklist.
- **Acceptance criteria**:
  1. Wire the bold font asset in the native shell renderer and publish the WIT/component-model boundary ADR.
  2. Document `id-shell` v1 conformance targets for Android and third-party shells.

### Packet C2-D: `id-render` fixture preview consumer and portable theme format

- **Proposed title**: `feat(id-render): add fixture-based native/web parity preview consumer and portable theme format`
- **Covers**: `IDEA-0352`, `IDEA-0357`
- **Problem statement**: `id-render` lacks a developer preview consumer verifying native vs web action IDs and accessibility roles, and semantic presentation lacks a portable theme format.
- **Acceptance criteria**:
  1. Add a fixture preview CLI comparing native and web action identities and accessibility roles.
  2. Define the portable theme schema consumed across renderers.

### Packet C2-E: Burrow blocked-dig oracle semantics and Keybase Seitan real-client accept sample (`#194`)

- **Proposed title**: `test(id-worlds,id-identity): add Burrow blocked-dig oracle test and capture real-client Seitan accept sample (#194)`
- **Covers**: `IDEA-0346`, `IDEA-0347`
- **Problem statement**: Burrow's oracle needs explicit blocked-dig rock vs soil assertions, and Keybase Seitan vectors lack a real-client accept signature sample (`#194`).
- **Acceptance criteria**:
  1. Add Burrow blocked-dig oracle tests and attach a captured real-client Seitan accept fixture.
     | Entry ID | Tier | Disposition | Target Packet / Existing Issue / Reason |
     | --- | --- | --- | --- |
     | `IDEA-0345` | 3 | **Clustered -> Packet C2-C** | Wire a bold font asset in the native shell renderer so bold UI spans are visually distinct. |
     | `IDEA-0346` | 3 | **Clustered -> Packet C2-E** | Burrow blocked-dig semantics distinguishing attempted moves from successful excavations in the oracle. |
     | `IDEA-0347` | 3 | **Clustered -> Packet C2-E** | Capture a real-client Keybase Seitan accept sample (`#194` capture blocker). |
     | `IDEA-0352` | 3 | **Clustered -> Packet C2-D** | Give `id-render` a fixture-based preview consumer comparing native and web action IDs and a11y roles. |
     | `IDEA-0354` | 3 | **Clustered -> Packet C2-C** | Native reference shell with a settled WIT/component-model boundary for hosted components. |
     | `IDEA-0355` | 3 | **Clustered -> Packet C2-C** | One `id-shell` v1 contract across missing shells (Android, more-shells v2 completion rung, third-party). |
     | `IDEA-0357` | 3 | **Clustered -> Packet C2-D** | Semantic presentation: one tagged state consumed by many renderers with portable theme format. |
     | `IDEA-0546` | 3 | **Deduped -> open `#21481`** | VRChat-style static Performance Rank budgets and trust-tiered safety shields is verbatim `#21481`. |
     | `IDEA-0640` | 2 | **Clustered -> Packet C2-A** | WCAG 2.2 AA lowering, UAX #9 BiDi isolation + Trojan-Source stripping, and UAX #29/#11 cell widths in `id-render` and `id-tui-shell`. |
     | `IDEA-0642` | 2 | **Clustered -> Packet C2-B** | Declarative audio, music, spatial sound, and speech components (`audio-cue`, `music-score`, `ambient-loop`, `spatial-source`, `speech-utterance`). |
