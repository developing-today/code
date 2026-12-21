# Worker source preservation — exception Workers from the #25903 deploy-coverage census

Created: 2026-12-15 · Record for #25907 (backport sweep) · Ordered by Drew 2026-12-15 ("make sure not to lose only copy of code").

PR #25942 gave every live Worker with deployable source in this repo an automatic deploy path, and routed nine exceptions to #25907. Several of those exceptions had exactly one copy of their code: two exist only as deployed Cloudflare Workers, and four exist only as source trees in dezren39/hatch-personal (a repo mid rename-cutover). This record preserves all of them in this repo before any cutover or cleanup can lose them.

Method: each live Worker was downloaded on 2026-12-15 from the Cloudflare Workers Scripts API (account 234b866b99ce2b142d7963d8d139cbfa) — script multipart download plus the settings endpoint — and is stored verbatim under `live-downloads/<worker>/` (script parts, `cf-settings.json`, `cf-script-list-entry.json`, the raw `download.multipart.bin`, and a per-worker README with hashes). The settings JSON contains binding names and plain-text config only: the API never returns secret values, and every `secret_text` binding appears as name + type. The hatch-personal source trees were copied verbatim to `pm-stack/webhook-gateway/` and `pm-stack/agent-inbox/` (hatch-personal main `14f4d7aad3b28eda3a080791a7e817c33fc9ee0b`, paths clean and pushed; last commit touching them `16a9729afa`). All copies were verified byte-for-byte (sha256 / diff -r) before commit.

| Worker | Where its only copy lived | Preserved at | Deployed modified_on | Main script sha256 |
|---|---|---|---|---|
| fleet-gh-cache | No source anywhere — live Worker was the only copy | live-downloads/fleet-gh-cache/ | 2026-11-29T16:01:09.70668Z | `5a3377be99a122e86cad9747034f664838eff198194ba3a8d2248384828be833` |
| cold-store-reaper | No source anywhere (repo cold-store source deploys as cold-store-rehydrator) — live Worker was the only copy | live-downloads/cold-store-reaper/ | 2026-10-25T22:15:15.411349Z | `5a78011f0e9e2361658e33ef38bae66051012b51f48598a748ed850aad1e5ebe` |
| queue-transport-alert | Source retired in this repo (#13503/#16242, commit 524ed6aad7); live Worker is a leftover that may differ | live-downloads/queue-transport-alert/ | 2026-11-19T05:46:10.841353Z | `7a88a89d6e854cf691ab1306b4304ba9d403bdf7b92c09a6c1242424784f7454` |
| webhook-gateway | Source only in hatch-personal `workspace/webhook-gateway` | live-downloads/webhook-gateway/ + pm-stack/webhook-gateway/ | 2026-12-08T05:34:23.632215Z | `30b0c81ef5967d5f94313a637404dd7704a75b03fa38421729aa8b8b2844b565` |
| webhook-gateway-sink | Source only in hatch-personal `workspace/webhook-gateway/sink` | live-downloads/webhook-gateway-sink/ + pm-stack/webhook-gateway/sink/ | 2026-10-23T22:57:06.441072Z | `f8377619f0f6fe12040b4480ada71e30db1e2cf0f0a1a077efab3fc7adfc7cd3` |
| agent-inbox | Source only in hatch-personal `workspace/agent-inbox/worker` | live-downloads/agent-inbox/ + pm-stack/agent-inbox/ | 2026-10-23T22:58:25.771388Z | `44ba5601292cc7cca355115827908bfb31c1a985c902b6949d22f423f65015e1` |
| ledger-svc | Source only in hatch-personal `workspace/webhook-gateway/ledger-svc` | live-downloads/ledger-svc/ + pm-stack/webhook-gateway/ledger-svc/ | 2026-11-06T06:40:40.725781Z | `a2803917368c2f15df3db26b157c9261b54e2e12a2f4d72a4ff79fb36ca51f19` |
| message-bridge-cf11-drill-20261125-a1 | Drill fixture; live snapshot | live-downloads/message-bridge-cf11-drill-20261125-a1/ | 2026-11-25T13:53:35.360205Z | `e19b929f6e43c512154f42cfe36483da1a9e1ca9fe23dec0792ec75a796dddfa` |
| private-laptop-bridge-smoke | Smoke fixture; live snapshot (in-repo source pm-stack/private-laptop-bridge has no wrangler config) | live-downloads/private-laptop-bridge-smoke/ | 2026-11-23T03:39:28.241771Z | `310d4313ca0918cdec8651bae15346cded1c7283edf5587338de515f8891cb8f` |

Notes:
- The live downloads are the *deployed bundles*; for the four hatch-personal Workers they may differ from the source trees (bundling, and any drift since the last deploy). Both forms are preserved so #25907 can reconcile them when building real deploy workflows.
- `queue-transport-alert`'s live code was snapshotted even though its source was deliberately retired here: the leftover live Worker is still running with bindings (queue broker probe + Telegram alerting), and its deployed code is now on record whatever #25907 decides (retire or restore).
- No live Worker was modified or deleted by this preservation pass.
