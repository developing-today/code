# Parser conformance corpus

Each case is a pair of files: `<name>.id` is semantic source and
`<name>.golden` is its normalized parser IR. Checked-in parser cases in this
directory are `basic`, `conditional`, and `raw-region`, verified by
`tests/parser_corpus.rs` under `cargo test -p id-render`. Add cases rather than
changing existing ones; re-bless a golden only alongside an intentional
parser-contract change and its rationale.

Parser snapshots are supplemented by `../coverage/` (verified by
`tests/coverage_corpus.rs`):

- `../coverage/vocabulary-elements.id` gates a case for every element in
  `vocabulary::REGISTRY`.
- `../coverage/assertion-roles.txt` gates every settled #5850 assertion role
  in `web_table::ROLE_ROWS` (including `density` `comfortable`/`compact` and
  `gap`/`pad` `space-0`..`space-8`) and `native_table::ROLE_ROWS` (including
  `gap`/`pad` `space-0`..`space-8`), lowered across `web` and all
  `native_table::PLATFORMS` (`mac`, `windows`, `gnome`), alongside
  element-lowering checks (`note`, `panel`, `code`/`pre`, `divider`/`status-bar`,
  `split`, `preference`, and `embed-slot`).

Cross-target lowering snapshots live in `../target-goldens/` (verified by
`tests/target_corpus.rs`), which lowers `basic.id` across three targets —
`web` (`basic.web.golden`), `mac` (`basic.mac.golden`), and `gui`
(`basic.gui.golden`) — exercising each web/native/gui mapping and explicit
platform-default marker.
