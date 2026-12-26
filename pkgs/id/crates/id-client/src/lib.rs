//! Client-only Rust facade for the native Android client v1.
//!
//! Slice 1 of #7938 (child #13403; design
//! `doc/2026-11-08T22-06-00Z_design_id_android_client`): the Kotlin shell
//! gets a server-free core boundary it can build against for `arm64-v8a`.
//!
//! Dependency direction is one way down, per the #3447 seam map: this
//! facade depends on the client-safe leaves (`id-core`, `id-caps`,
//! `id-config`, `id-store`, `id-events`, `id-groups`, `id-sync`,
//! `id-directory`) and never depends on `id-worlds` (which owns
//! `wasmtime`, `russh`, and the serve/listener surfaces), `id-web`
//! (which owns `axum`), `id-cli`, or the shell crates. The
//! `tests/android_dependency_boundary.rs` check enforces that boundary;
//! keep it green when changing dependencies.
//!
//! Exported modules cover:
//! - [`session`]: transport-free challenge/response authenticated
//!   client session against a test world;
//! - [`enrollment`]: Slice 2 Android Keystore/StrongBox storage-posture
//!   spike types (`#7938` child `#15842`);
//! - [`journal`]: Slice 3 local journal (the existing `LocalEvents`
//!   store, no second schema) and reconnect sync over the existing
//!   range-sync seam, with a save shown as synchronized only after a
//!   clean session confirms the peer holds it;
//! - [`supervisor`]: foreground scheduler for a whole, explicitly
//!   shared journal.
//!
//! No world hosting, remote-drive integration, recovery semantics,
//! phone-provider surfaces, push service, or background-presence promise
//! lives here — those are later slices.

pub mod enrollment;
pub mod journal;
pub mod session;
pub mod supervisor;

pub use enrollment::{SecretBuffer, StoragePosture, WrappingKeyLevel};
pub use journal::{ClientJournal, JournalRoute, RoutedSyncReport, SyncReport, SyncState};
pub use session::{ClientIdentity, SessionError, TestWorld};

pub use supervisor::{JournalMode, JournalPlan, JournalUpdate};
