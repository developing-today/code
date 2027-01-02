# Slice 2 spike — identity and enrollment (`#7938` child `#15842`)

Status: **spike recorded, doc-derived; on-device confirmation still owed.**
No emulator or physical device was available to this lane, so every
API-level claim below is labelled honestly as **doc-derived** and the
matrix names the exact runs that would promote it. No production key
handling and no real user keys are involved anywhere in this slice.

## 1. Per-API-level Ed25519 Keystore/StrongBox verdict

Sources: AOSP Android Keystore documentation and contemporaneous
reports (notably the Android 13 Keystore-Ed25519 report placing
`AndroidKeyStoreEdEC*` support on the Android 13 release branch, i.e.
API 33). Executable form: `DOC_DERIVED_DIRECT_ED25519_API` (`33`) and
`direct_keystore_ed25519_supported(api_level)` in
`pkgs/id/crates/id-client/src/enrollment.rs`.

| API level          | Direct Keystore Ed25519             | StrongBox Ed25519                         | Spike decision                                                                                                      | Provenance  |
| ------------------ | ----------------------------------- | ----------------------------------------- | ------------------------------------------------------------------------------------------------------------------- | ----------- |
| 21–32              | No (no doc source reports it)       | No                                        | **Envelope fallback mandatory**                                                                                     | Doc-derived |
| 33+ (TEE Keystore) | Reported yes                        | —                                         | **Envelope fallback default**; direct only after a real-device run proves algorithm + hardware level on that device | Doc-derived |
| 33+ (StrongBox)    | Device-dependent; frequently absent | **Assume absent until proven per-device** | Envelope with StrongBox-wrapped AES key where present, TEE wrap otherwise; report the actual level                  | Doc-derived |

Fallback decision: **the encrypted-key-envelope path is the default
on every API level.** Direct hardware Ed25519 (`Ed25519` via
`KeyGenParameterSpec`) is attempted only where a real-device spike
has verified it, per design §2.1 rule 1. The `recommended_posture(api_level, strongbox_present) -> StoragePosture`
function encodes exactly this: it ignores `api_level` until on-device
confirmation promotes a target, returning
`StoragePosture::EnvelopedHardwareWrap(WrappingKeyLevel::StrongBox)` when
`strongbox_present` is true and
`StoragePosture::EnvelopedHardwareWrap(WrappingKeyLevel::Tee)` otherwise
(never returning `StoragePosture::DirectHardwareEd25519` on doc evidence
alone; `StoragePosture::EnvelopedSoftwareWrap` is reserved for explicit
user-disclosed setup).

Owed runs (promote doc-derived → emulator/device-proven): on
representative API levels (21-class, 29-class, 33, 34/35) verify
algorithm support, hardware level (TEE vs StrongBox vs software),
lock-screen-reset behavior, process-death behavior, and backup
behavior — the §2.1 confirmation list.

## 2. Encrypted-key-envelope fallback (prototype)

- ID Ed25519 key lives in an encrypted envelope in app-private storage.
- Envelope wrap key: AES, generated in Keystore; request StrongBox
  when present, otherwise platform Keystore (TEE), otherwise
  software-backed with explicit user-visible disclosure.
- Plaintext exists only inside `SecretBuffer` (zeroized on drop, short
  lifetime, one signing operation); the Kotlin↔Rust boundary passes
  sign operations or a short-lived handle, never a long-lived seed.
- `WrappingKeyLevel` (`StrongBox`, `Tee`, `Software`) is reported honestly
  end-to-end: software backing is never labelled StrongBox, and permitting
  it (`StoragePosture::EnvelopedSoftwareWrap`) is an explicit setup choice,
  not a silent downgrade.

## 3. Backup exclusions

Key envelopes, recovery secrets, and delegation signing material are
excluded from Android cloud backup, device-to-device transfer, and
auto-backup (`dataExtractionRules` / manifest exclusion; Keystore keys
are non-exportable and never backed up regardless). Pinned as code in
`BACKUP_EXCLUDED_SUFFIXES` (`.keyenvelope`, `.idkey`,
`.recoverycodes`, `.delegation`) and checked by
`is_backup_excluded(path)`. Local-journal backup/export is a
separate user choice and never implies key recovery.

## 4. Biometric invalidation

`BiometricPrompt` gates use of the local wrapping key (unlock
convenience only — never identity, recovery, or grant proof). Key
built with user-authentication required and biometric-enrollment
invalidation on: a changed biometric set, lost device, cleared app
data, or invalidated Keystore key surfaces as
**key-unavailable / re-enrollment state**, resolved through the #5684
recovery path — never by claiming biometrics or Google sign-in can
recover the ID.

## 5. Key zeroization

Rust side: `SecretBuffer` (`new`, `expose`, `zeroize`, `is_zeroed`) zeroizes
on drop and on explicit `zeroize`; plaintext lifetime is one signing
operation (`is_zeroed` is a prototype test hook, not a proof against
compiler retention). Kotlin side (shell slice):
zero-fill key byte arrays after use; no seed in logs, bundles, or
saved instance state.

## 6. `#5684` recovery handoff (owned by `#5684`, adopted here)

`#5684` is CLOSED with the parent synthesis record
(`doc/2026-11-23T20-55-00Z_design_id5684_identity_login_synthesis/`,
PR `#13715`, Felix reviews) over the seven closed child records. The
mobile boundary adopted for this slice:

- Enrollment creates/imports the ID per the selected #5684 custody
  variant, then creates the phone's **scoped, device-bound delegated
  identity** under the user's ceiling (`#5903` D5); each device is
  independently revocable and never raises the ceiling.
- The phone is never silently made the user's only recovery copy.
- **Loss of every authorized recovery path can make the identity
  unrecoverable** — onboarding states this plainly (variant-(c)
  security-code wording from the synthesis record).
- No competing Android-side recovery protocol is invented here.

## 7. Design-invariant check (`#5780` §10)

No invariant is contradicted: no root-key upload (envelope stays
app-private, backup-excluded); biometrics are a second gate at most,
never the ID grant; journal truth untouched; client-only boundary held
(`android_dependency_boundary` still green — this slice adds no
dependency); protocol reuse and lifecycle honesty unaffected.

## 8. Implementation Sync & Scheduled CI

- **Verified Rust API ([`enrollment.rs`](../crates/id-client/src/enrollment.rs))**: Matches `DOC_DERIVED_DIRECT_ED25519_API: u32 = 33`, `direct_keystore_ed25519_supported(api_level: u32) -> bool`, `WrappingKeyLevel::{is_hardware_backed, label}`, `StoragePosture::{is_hardware_backed, is_enveloped, wrapping_level}`, `recommended_posture(api_level: u32, strongbox_present: bool) -> StoragePosture`, `BACKUP_EXCLUDED_SUFFIXES`, `is_backup_excluded(path: &str) -> bool`, and `SecretBuffer::{new, expose, len, is_empty, zeroize, is_zeroed}` (plus [`#5684` synthesis record](../../../doc/2026-11-23T20-55-00Z_design_id5684_identity_login_synthesis/)).
- **Scheduled CI & governance**: Rust client tests run via [`.github/workflows/id-check.yml`](../../../.github/workflows/id-check.yml) (`41 8 * * *` / daily `08:41 UTC` + `workflow_dispatch`), Android JVM/APK tests run via [`.github/workflows/id-launchpad-android-tests.yml`](../../../.github/workflows/id-launchpad-android-tests.yml) (`29 7 * * *` / daily `07:29 UTC` + `workflow_dispatch`), both cataloged in [`doc/fleet-schedule-registry.md`](../../../doc/fleet-schedule-registry.md); flat `r3` patch-series handoff follows [`doc/living/patch-series-exchange.md`](../../../doc/living/patch-series-exchange.md).

## 9. Host ABI & Platform Contract

Android Launchpad remains strictly client-side and does not embed a Roc guest runtime; worlds joined using an enrolled device-bound identity execute on hosts conforming to three living Roc host ABI contracts:

- **Plaza ABI v1 (`roc-world`):** 16 `plaza_*` exports + linear `memory` (`plaza_abi_version() -> 1`, paired profile getters `plaza_compiler_dialect_version() -> 1` for `roc-v1` and `plaza_state_codec_version() -> 1` for `utf8-text-v1`) and 8 `roc_*` guest callbacks (`roc_init`, `roc_update`, `roc_view`, `roc_layout`, `roc_records`, `roc_wants`, `roc_snapshot`, `roc_restore`), verified in [`ABI.md`](../examples/roc-world/ABI.md), [`host.zig`](../examples/roc-world/host/src/host.zig), and [`sandbox.rs`](../crates/id-worlds/src/sandbox.rs).
- **Web Wasm ABI v1 (`roc-web-wasm`):** 14 `web_*` exports + linear `memory` (`web_abi_version() -> 1`) and the same 8 `roc_*` guest callbacks, verified in [`ABI.md`](../examples/roc-web-wasm/ABI.md) and [`host.zig`](../examples/roc-web-wasm/host/src/host.zig).
- **Native stdio (`roc-stdio`):** 3-callback native `x64musl` and `arm64musl` platform (`roc_init`, `roc_update`, `roc_view`) in [`platform.roc`](../examples/roc-stdio/platform.roc), omitting `layout`, `records`, `wants`, `snapshot`, and `restore`.
- **Capability governance:** Runtime capability negotiation (`roc_wants`) is governed by [`WANTS_PROTOCOL.md`](../crates/id-caps/WANTS_PROTOCOL.md) and [`ABI.md#capability-protocol`](../examples/roc-world/ABI.md#capability-protocol).
