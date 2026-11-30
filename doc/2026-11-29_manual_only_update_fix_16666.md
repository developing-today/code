# Implementation Record: Issue #16666 — manual-only-update broker & CLI verb

Implemented the `manual-only-update` broker endpoint (`POST /manual-only-update`) and CLI command (`repo-queue manual-only-update`) mirroring the `resume-update` pattern (#9178 §4).

- **Authorization:** Only the task creator (from enqueued event), currently bound worker/session, or a reasoned operator action (`--operator` with `--reason`) may change `manual_only`.
- **Audit Logging:** Every successful change records a `manual_only_updated` audit event; refusals record `manual_only_update_refused`.
- **Validation & Terminal Protection:** Terminal tasks (`done`, `failed`, `cancelled`) are strictly refused; input validation requires valid boolean states.
- **Tests:** Comprehensive oracle test suite (`manual_only_update_tests`) covering creator toggles, bound worker updates, stranger refusals, operator-reason enforcement, and terminal task refusal.
