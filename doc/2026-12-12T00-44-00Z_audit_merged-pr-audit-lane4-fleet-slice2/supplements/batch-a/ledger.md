# AUDIT-7 Lane 4 — batch-a ledger

Repository: `dezren39/fleet`
Packet: PRs #1, #114, #115, #116, #117, #120, #121
Raw API evidence, patches, issue bodies/comments, and later-PR census: [`raw.json`](raw.json). All GitHub reads used `fleet gh api`.

## Verdicts

| PR | Verdict | Evidence |
|---:|---|---|
| #1 | `audit:no-issue` | Renovate onboarding/configuration PR; body and available PR comments contain no spawning issue or closure reference. One changed file (`renovate.json`), 1/1; conversation comments 0/0. No issue association found. |
| #114 | `audit:completed-later` | References `developing-today/code#13774`. The curl change addressed `gh: command not found`, but the next live run failed HTTP 401 (issue comment 7120480116); #115 then #116 fixed credential selection and committed `<redacted>` placeholders, and #117 restricted bootstrap phases after the next failure. The live battery passed (comment 7121250265; consolidated record 7121300516). The broader issue was later completed and closed by merged `developing-today/code#14558` (`Closes #13774`, merge `5da3a5d7c0f44a0065cc9e23fae50d231bba1290`). Follow-up tracking at the time: #14158; separate emergency answer write-back remained tracked at #14043. |
| #115 | `audit:completed-later` | Same originating issue #13774. The checkout-token input did not work while token slots still contained literal `<redacted>`; comment 7120860886 records the subsequent 401. #116 supplied real expressions, #117 fixed the bootstrap credential-phase failure, and later #14558 completed/closed #13774 (details above). |
| #116 | `audit:completed-later` | Same originating issue #13774. Corrected the placeholder token expressions, but the next run fetched and ran bootstrap before failing at its credential-gated `token` phase (comment 7121036055). #117 added `--only tools,fleet`; issue comment 7121250265 records the first successful session battery. The issue's remaining one-shot gap was completed by later #14558, which closed #13774. |
| #117 | `audit:completed-later` | Same originating issue #13774. The `--only tools,fleet` change resolved the install-step failure; comment 7121250265 records successful install, gate, agent, and artifact steps, and 7121300516 records the full battery. The parent issue remained open for one-shot exec until #14558 merged and closed it. |
| #120 | `audit:complete` | References fleet#111. Patch adds the restored Cargo build-script sweep and a focused regression test; 2/2 changed-file records, 1/1 PR conversation comments. Issue #111 body/comments were fetched and count-confirmed 10/10. Comment 7178326435 records successful corrected V3 verification (zero `os error 2`, test passing) and merge `293d17b31848f4bf1002f6f43f5157b531685a54`; issue is closed. Later #121, #125, and #129 touch the same script for distinct Rust-toolchain/skip-predicate concerns; their patches do not undo the sweep. |
| #121 | `audit:complete` | References fleet#119. Patch discovers distinct target `rust-toolchain.toml` pins, reconciles missing pins/default, and adds a stubbed regression test; 2/2 changed-file records, 0/0 PR conversation comments. Issue #119 body/comments were fetched and count-confirmed 7/7. Comment 7178652710 records the executor fix proven and separates a toolchain-independent clippy failure; 7178659824 closes after that acceptance proof. Later #125 adds a separate pin-less-target fallback for fleet#124; #129 changes the skip-pattern predicate. Neither reverses the pinned-target behavior. |

## Evidence/count checks

- Packet PR changed-file counts matched GitHub `changed_files`: #1 1/1; #114 1/1; #115 1/1; #116 2/2; #117 1/1; #120 2/2; #121 2/2.
- Packet PR conversation-comment counts matched each pull's `comments` count; reviews and inline review comments were also fetched (all zero). Issue comment counts matched: fleet#111 10/10, fleet#119 7/7, developing-today/code#13774 29/29.
- For the later-path check, full file lists were fetched for all 26 merged `dezren39/fleet` PRs merged on/after 2026-11-24. Same-path hits: #120, #121, #125, #129, #132, #136, #141. Their relevant diffs/bodies are in `raw.json`; #132/#136/#141 are dependency/runner-image updates, and #125/#129 are separate follow-ups described above.
- Cross-repository completion: developing-today/code#14558 has 3 changed files (3/3), 3 conversation comments (3/3), merged 2026-11-26 with `Closes #13774`; the issue is now closed. Full PR/issue evidence is in `raw.json`.
