# Research-Inventory Triage — Identity Part 3: Hosted Provisioning & Client Surfaces

- **Snapshot commit**: `3596b36745afc661cf0b488ede2f73bf0546997c`
- **Generated (UTC)**: `2026-12-09T19:58:24Z`
- **Tracking**: Refs #20788, Refs #18437, Refs #20785
- **Scope**: 9 un-issued `identity` entries from `pkgs/id/book/research/idea-inventory.toml` (`IDEA-0026`, `IDEA-0119`, `IDEA-0128`, `IDEA-0129`, `IDEA-0139`, `IDEA-0140`, `IDEA-0141`, `IDEA-0142`, `IDEA-0151`).
- **Dedupe evidence**: Checked GitHub issues (`identity OR residency`, `recovery OR guardian`, open `#13710`, `#20411`, `#7938`, `#13415`).
- **Producer verification**: `compiled_by_producer: false` (`statically_audited_only`).
- **Schedule registry**: [`doc/fleet-schedule-registry.md`](../../fleet-schedule-registry.md) (Surface 2 OpenCode schedules & systemd timers; Surface 4 GitHub Actions (`L801–L922`, heading `107 entries`) matching `107/107` live `on.schedule` workflows across `202` workflow files verified at `7a5c5038e12d`, including [`tofu-cloudflare.yml`](../../../.github/workflows/tofu-cloudflare.yml) `23 9 * * *` UTC).

> **Status update (2026-12-30, re-verified at `7a5c5038e12d`)**: Packet **I3-A** has landed and foundational portions of Packets **I3-B** and **I3-C** are present on `main` since the `3596b36745` triage snapshot:
>
> - **Packet I3-A (`IDEA-0151` — `landed`, `#22217`)**: On Unix, stale `.iroh-serve.lock` detection and reclamation landed in `pkgs/id/crates/id-cli/src/commands/serve.rs` (4,525 lines; `get_serve_info`, `publish_serve_lock_reclaiming_stale_locked`, `remove_stale_serve_lock`, `lock_serve_lock`) and `pkgs/id/crates/id-cli/src/commands/serve/process.rs` (126 lines; `is_process_alive`, `get_process_start_time`, `parse_proc_stat_start_time`); non-Unix platforms, malformed locks, and copied locks naming an unrelated live PID retain the documented manual removal path in `pkgs/id/book/operations/troubleshooting.md`.
> - **Packet I3-B (`IDEA-0119`, `IDEA-0129`)**: Chat message validation, rate limiting, timelines, and signed presence heartbeats are implemented in `pkgs/id/crates/id-store/src/chat.rs` (817 lines; `CHAT_MESSAGE_KIND`, `ChatLink`, `ChatMessage`, `ChatRecord`, `ChatRateConfig`, `SendRate`), `pkgs/id/crates/id-events/src/event_store/chat.rs` (617 lines; `chat_records`, `group_policy`, `chat_timeline`), and `pkgs/id/crates/id-cli/src/chat_presence.rs` (1,372 lines; `PresenceHeartbeat`, `Liveness`, `RosterEntry`, `PresenceTable`); deterministic two-replica cross-host disconnect/rejoin convergence tests (`IDEA-0119`) remain open.
> - **Packet I3-C (`IDEA-0140`, `IDEA-0141`)**: Native shell audio cue and widget focus/activation models are implemented in `pkgs/id/crates/id-native-shell/src/audio.rs` (925 lines; `AudioCueModel`, `AudioModel`, `CuePhase`, `AudioRenderPlugin`) and `pkgs/id/crates/id-native-shell/src/widget.rs` (987 lines; `WidgetControlKind`, `WidgetModel`, `focus_step`, `focused_control`, `action_at`, `WidgetRenderPlugin`); audio device output playback and the six-state client `PlacementState` contract (`IDEA-0141`) remain open.
> - **Still open**: Packet **I3-D** (`IDEA-0142`, real-device/emulator Android Keystore API-33 Ed25519 verification), plus the remaining open slices of Packets **I3-B** and **I3-C**.

## 1. Entry Accounting Table (9 Entries)

| Entry ID    | Tier | Disposition                                 | Target Packet / Existing Issue / Reason                                                                                                                                                                                       |
| ----------- | ---- | ------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `IDEA-0026` | 2    | **Flagged: broad multi-slice roadmap note** | "`id-client` later slices: hosting, remote drive, recovery, phone surfaces, push, presence" is a crate-boundary scope note rather than a single issue; split per slice when scheduled.                                        |
| `IDEA-0119` | 3    | **Clustered -> Packet I3-B**                | Chat rejoin across hosts (convergence after disconnect, late parent, duplicate delivery, attachment preservation).                                                                                                            |
| `IDEA-0128` | 3    | **Deduped -> open `#13710` / `#13415`**     | Hosted lazy provisioning with SSO-to-ID binding and delayed rebind overlaps `#13710` (OIDC account-pointer binding) and `#13415` (SSO account linking); `src/hosted_binding.rs` already implements proof/keyset registration. |
| `IDEA-0129` | 3    | **Clustered -> Packet I3-B**                | ID chat v1 (addressing, identity, membership, message history, ordering).                                                                                                                                                     |
| `IDEA-0139` | 3    | **Deduped -> open `#20411`**                | Native ID creation and setup ceremony is tracked in `#20411` (`shared native setup and generation-1 RecoverySet API`).                                                                                                        |
| `IDEA-0140` | 3    | **Clustered -> Packet I3-C**                | Native shell follow-ups: audio device output, keyboard/pointer widget activation, richer directory surfaces.                                                                                                                  |
| `IDEA-0141` | 3    | **Clustered -> Packet I3-C**                | Observable placement contract states (six evidence-backed client states from local save to peer availability).                                                                                                                |
| `IDEA-0142` | 3    | **Clustered -> Packet I3-D**                | On-device/emulator confirmation of Android Keystore API-33 Ed25519 support (relates to `#7938`).                                                                                                                              |
| `IDEA-0151` | 3    | **Clustered -> Packet I3-A**                | Concrete operational bug/gap: detect and recover stale `.iroh-serve.lock` left by a dead process.                                                                                                                             |

## 2. Issue-Ready Packets

### Packet I3-A: Detect and recover stale `.iroh-serve.lock` files left by crashed processes

- **Proposed title**: `fix(id): detect and safely clear stale .iroh-serve.lock left by dead process`
- **Covers**: `IDEA-0151`
- **Problem statement**: If `id serve` terminates uncleanly, `.iroh-serve.lock` remains on disk with no automated liveness/PID check or documented recovery procedure, wedging subsequent startups.
- **Dedupe evidence**: Checked open issues; no open issue tracks stale `.iroh-serve.lock` detection or recovery.
- **Acceptance sketch**:
  1. Write owner PID/start-token (or flock) to `.iroh-serve.lock` and detect/reclaim stale locks from dead processes atomically.
  2. Add a regression test simulating a crashed holder and verifying clean restart.

### Packet I3-B: ID chat v1 protocol and cross-host disconnect/rejoin convergence tests

- **Proposed title**: `feat(id): finalize ID chat v1 addressing/ordering and add cross-host disconnect/rejoin convergence suite`
- **Covers**: `IDEA-0119`, `IDEA-0129`
- **Problem statement**: ID chat v1 needs finalized addressing, membership, and causal history ordering on the messaging protocol, backed by a two-replica rejoin conformance suite verifying message convergence, presence expiry, and unfetched attachment preservation across disconnect, late-parent arrival, and duplicate delivery.
- **Dedupe evidence**: Checked open issues (`#21554` covers everyday utility apps, not the core chat v1 protocol or cross-host rejoin convergence harness).
- **Acceptance sketch**:
  1. Lock chat v1 message envelope, membership binding, and ordering contract.
  2. Add deterministic two-replica disconnect/rejoin integration tests covering late parents, duplicates, and unfetched attachments.

### Packet I3-C: Native shell widget activation, audio output, and 6-state observable placement UX

- **Proposed title**: `feat(id-native-shell): wire widget activation, audio output device, and six-state observable placement indicators`
- **Covers**: `IDEA-0140`, `IDEA-0141`
- **Problem statement**: The native shell emits audio cue entities without device playback, lacks keyboard/pointer widget activation, and client surfaces do not yet distinguish the six evidence-backed placement states (local save, delivery pending, peer accepted, retained-until, peer available, etc.).
- **Dedupe evidence**: Checked open issues; no open issue tracks native shell audio output/widget activation or the 6-state placement UI contract.
- **Acceptance sketch**:
  1. Wire audio device output and keyboard/pointer activation in `id-native-shell`.
  2. Expose a typed 6-state `PlacementState` enum backed by real sync/receipt evidence and render it in shell surfaces.

### Packet I3-D: Real-device / emulator verification of Android Keystore API-33 Ed25519 support

- **Proposed title**: `test(id-android): verify Android Keystore API-33 Ed25519 signing on real device or emulator (#7938)`
- **Covers**: `IDEA-0142`
- **Problem statement**: Current Android enrollment assumptions around API-33 Keystore Ed25519 support are doc-derived only and have not been confirmed against a real device or emulator image.
- **Dedupe evidence**: `#7938` is the broad Android client v1 tracker; this is a crisp `size=S` verification gate task.
- **Acceptance sketch**:
  1. Run a minimal Keystore Ed25519 generate+sign+verify harness on an API-33+ emulator/device.
  2. Record the verified verdict (and any fallback requirement) in `pkgs/id/book/research/` and close the assumption gap.
