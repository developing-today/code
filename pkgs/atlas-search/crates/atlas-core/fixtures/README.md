# atlas-core test fixtures (in-package mirrors)

`atlas-metadata-v1.json` and `digest-vectors.json` in this directory are
byte-for-byte mirrors of the design fixtures at

    doc/2026-11-21T17-56-24Z_design_atlas_metadata_schema_v1/fixtures/

in the repository root (design: atlas metadata schema v1, code#9095).

They live inside the package because the atlas-core lib tests embed them
with `include_str!` (`crates/atlas-core/src/metadata.rs`,
`crates/atlas-core/src/metadata_identity.rs`), and the Nix package build
(`pkgs/atlas-search/default.nix`) compiles those tests from a source tree
rooted at `pkgs/atlas-search` — the repo-root `doc/` tree is outside that
root, so the original repo-root-relative paths escaped the package source
tree and the checkPhase could not compile (code#20631).

The design-doc copies remain the source of truth: when a fixture changes
there, update these mirrors in the same change.
