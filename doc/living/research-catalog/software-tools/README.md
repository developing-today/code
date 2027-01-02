---
created: 2026-12-20
last-modified: 2026-12-23
revision: 3
---

# Software, Tools & Libraries

| Entry                                                                    | Status            | Summary                                                                     | Tracking                     |
| ------------------------------------------------------------------------ | ----------------- | --------------------------------------------------------------------------- | ---------------------------- |
| [`roc.md`](roc.md)                                                       | `Active Baseline` | Pure functional language targeting native, Wasm, and platform hosts         | `#18437`, `#28315`           |
| [`iroh.md`](iroh.md)                                                     | `Active Baseline` | QUIC-based P2P networking, relays, and content-addressed blobs              | `#13926`, `#28444`           |
| [`cloudflare-workerd.md`](cloudflare-workerd.md)                         | `Active Baseline` | Edge JavaScript/Wasm runtime with Durable Objects, D1, R2, and Queues       | `#27686`, `#28444`           |
| [`turso-libsql.md`](turso-libsql.md)                                     | `Active Baseline` | Distributed SQLite fork with embedded replicas and HTTP/Hrana protocol      | `#8805`, `#5468`             |
| [`prosemirror.md`](prosemirror.md)                                       | `Active Baseline` | Structured rich-text editor toolkit with operational-transform collab steps | `#28273`, `#28444`           |
| [`mcpx.md`](mcpx.md)                                                     | `Active Baseline` | MCP multiplexer with Code Mode execution and session leasing                | `#8993`, `#12459`            |
| [`agent-fs.md`](agent-fs.md)                                             | `Starter Draft`   | Shared filesystem abstraction for coordinating AI agents                    | `#28663`, `#28659`           |
| [`llm-wiki.md`](llm-wiki.md)                                             | `Starter Draft`   | LLM-maintained interlinked markdown knowledge base                          | `#28663`, `#28659`           |
| [`openfeature-otel.md`](openfeature-otel.md)                             | `Starter Draft`   | Vendor-neutral feature-flag SDK paired with OpenTelemetry observability     | `#25896`                     |
| [`mml-webaudio-chiptune.md`](mml-webaudio-chiptune.md)                   | `Starter Draft`   | Text-native Music Macro Language & WebAudio chiptune synthesis              | `#28667`, `#28322`, `#28659` |
| [`accesskit-aria-canvas.md`](accesskit-aria-canvas.md)                   | `Starter Draft`   | Cross-platform accessibility trees & ARIA shadow DOM for canvas UIs         | `#28667`, `#27725`, `#28659` |
| [`wfp-dynamic-dispatch-isolation.md`](wfp-dynamic-dispatch-isolation.md) | `Starter Draft`   | Workers for Platforms dynamic dispatch namespaces & outbound isolation      | `#29321`, `#28660`, `#28659` |

## Change log

- r1 (2026-12-20): Initial category index with 9 entries (6 active baseline, 3 starter drafts).
- r2 (2026-12-20): Added 2 Wave 5 Pass 1 starter drafts (`mml-webaudio-chiptune`, `accesskit-aria-canvas`) and linked `#28663` / `#28659`.
- r3 (2026-12-23): Added Pass 3 starter draft (`wfp-dynamic-dispatch-isolation`) under `#29321`.

## Automation & Schedule Registry

Scheduled workflows covering this area are indexed in the [Fleet Schedule Registry](../../../fleet-schedule-registry.md):

- [`fleet-docs.yml`](../../../../.github/workflows/fleet-docs.yml) (`push` to `main`, `17 7 * * *` daily at 07:17 UTC, and `workflow_dispatch`): Runs scheduled documentation maintenance and registry checks.
- [`fleet-delivery.yml`](../../../../.github/workflows/fleet-delivery.yml) (`push` to `main`, `7,37 * * * *` every 30 minutes at :07 and :37 UTC, `workflow_call`, and `workflow_dispatch`): Drives scheduled fleet delivery and automation dispatch.
