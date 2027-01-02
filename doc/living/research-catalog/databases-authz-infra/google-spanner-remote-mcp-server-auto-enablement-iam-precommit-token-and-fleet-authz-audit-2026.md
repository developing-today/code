# Google Spanner Remote MCP Server: Auto-Enablement, Tool Surface, `precommit_token` Protocol & `Fleet` AuthZ Audit (Dec 2026)

- **Lane:** Research Library Lane 4 — Databases, AuthZ & Infra (`databases-authz-infra`)
- **Series:** `research-library-lane4-b240-v1` (`Refs #20785`)
- **Researched:** 2027-01-01
- **Next refresh:** 2027-04-01
- **Status:** Starter draft / deep research note (closes follow-up queued in `research-library-lane4-b239-v1`; producer-complete, statically audited, `compiled_by_producer: false`)
- **Primary sources:**
  - [Use the Spanner remote MCP server (Google Cloud Documentation, Dec 21, 2026)](https://docs.cloud.google.com/spanner/docs/use-spanner-mcp)
  - [MCP Reference: `spanner.googleapis.com` (Google Cloud Documentation)](https://docs.cloud.google.com/spanner/docs/reference/mcp/spanner/mcp)
  - [Spanner release notes (Dec 17, 2026)](https://docs.cloud.google.com/spanner/docs/release-notes)

## Scope & Core Finding

Google Cloud operates a managed remote **Model Context Protocol (MCP)** server for Spanner at `https://spanner.googleapis.com/mcp` over **Streamable HTTP**. Crucially, per Google's Dec 17, 2026 release notes, **after March 17, 2026, enabling Spanner on a GCP project automatically enables the Spanner MCP server**. Any project in `Fleet` that enables Spanner therefore inherits a live agent-callable HTTP endpoint covering both control-plane provisioning and data-plane DML unless constrained by IAM and separate agent identities.

## Architecture, Transport & AuthZ Contract

- **Endpoint:** `https://spanner.googleapis.com/mcp` (Streamable HTTP, JSON-RPC 2.0).
- **Authentication:** **Rejects API keys.** Requires Google Cloud credentials, OAuth 2.0 client ID/secret, or a dedicated agent identity. Google recommends creating a **separate identity for agents** so permissions can be scoped and audited independently.
- **Guardrails & Observability:**
  - Fine-grained GCP IAM roles govern tool access per project.
  - Optional prompt/response inspection via **Model Armor**.
  - Centralized audit logging plus **automatic request tags** on queries and transactions executed via the MCP server for debugging and cost/blast-radius attribution.
- **Supported Clients:** Gemini CLI (`~/.gemini/extensions/<EXT_NAME>/gemini-extension.json`), Claude.ai, ChatGPT Business (Developer mode + OAuth 2.0 client ID/secret), and any Streamable HTTP MCP client.

### Complete Tool Surface (`spanner.googleapis.com/mcp`)

| Category       | Tool                                                                                                 | Mutating?      | Notes                                                                                                                                                                         |
| -------------- | ---------------------------------------------------------------------------------------------------- | -------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Control plane  | `list_instances`, `get_instance`, `list_configs`, `get_config`, `list_databases`, `get_database_ddl` | Read-only      | Metadata discovery & schema inspection                                                                                                                                        |
| Control plane  | `create_instance`, `update_instance`, `create_database`                                              | Mutating (LRO) | Poll with `get_operation`; `update_instance` requires both instance name and config                                                                                           |
| Schema         | `update_database_schema`                                                                             | Mutating (LRO) | Only tool supporting DDL statements                                                                                                                                           |
| Session & Read | `create_session`, `execute_sql_readonly`                                                             | Read-only      | Single-use read-only DQL only; prefer parameterized queries                                                                                                                   |
| Data plane DML | `execute_sql`, `commit`                                                                              | Mutating       | `execute_sql` accepts DQL + DML; `commit` must forward the latest `precommit_token` returned by `execute_sql` (and retry with any new `precommit_token` returned by `commit`) |
| Async          | `get_operation`                                                                                      | Read-only      | Polls long-running operations                                                                                                                                                 |

## Failure Modes & Operational Gotchas

1. **Silent auto-enablement blast radius:** Because enabling Spanner auto-enables `spanner.googleapis.com/mcp` after March 17, 2026, over-broad human or CI service-account roles immediately expose `create_instance`, `update_database_schema`, and `execute_sql` DML over HTTP MCP.
2. **`precommit_token` chaining bug:** Custom MCP clients calling `execute_sql` + `commit` for DML must forward the latest `precommit_token` from `execute_sql` — and re-issue `commit` if the response returns another `precommit_token` — or transactions fail to finalize.
3. **Read-only vs. mutating tool confusion:** `execute_sql` accepts DML while `execute_sql_readonly` enforces single-use read-only transactions (no transaction bit set); agent prompts must route read-only inspection strictly to `execute_sql_readonly`.
4. **DML/SQL injection via unparameterized prompts:** Google explicitly recommends parameterized queries over literal values even inside MCP tool calls.

## Relevance to `developing-today/code` (`Fleet`, `Super`, `Atlas`, `id`)

- **Default-deny IAM posture for `Fleet`:** Whenever enabling Spanner on a GCP project, bind any AI/MCP agent to a dedicated principal with read-only roles only (`execute_sql_readonly` / `get_database_ddl` / `list_*`), excluding `create_instance`, `update_instance`, `update_database_schema`, and DML write roles.
- **Request-tag telemetry:** Use Spanner's automatic MCP request tags in query-insights alerts to isolate runaway or full-scan agent queries from application traffic.
- **Optional Model Armor gate:** Enable Model Armor inspection if exposing `spanner.googleapis.com/mcp` to external or semi-trusted agent clients.
- **Cross-protocol note (unrelated follow-up):** Verify Cloudflare D1's Nov 4, 2026 `50 MB` query result size cap, `1 TB` Workers Paid combined storage limit, and Workers AI `D1 Insights` beta `CREATE INDEX` recommendations for `id`/`Launchpad`.

## Cross-Links (Sibling Articles in `databases-authz-infra/`)

- [GCP Spanner Late 2026: Default Isolation, Parameterized Views, Queues & Direct Connectivity](./gcp-spanner-late-2026-default-isolation-parameterized-views-queues-and-direct-connectivity-2026.md)
- [OpenID AuthZEN 1.0 Final (Jan 2026): CoAZ, MCP Obligations & RFC 8693/SPIFFE PEP-PDP](./openid-authzen-10-final-jan-2026-coaz-mcp-obligations-and-rfc8693-spiffe-pep-pdp-architecture-with-envoy-gateway-spicedb-openfga-and-cerbos-on-talos-2026.md)
- [GCP `spannercg`: Open-Source Spanner Code Graph, MCP, SCIP & Omni](./gcp-spannercg-open-source-spanner-code-graph-mcp-scip-and-omni-2026.md)
- [Spanner Omni Developer vs. CockroachDB 26.4 Self-Hosted Eval for Fleet & Super](./spanner-omni-developer-vs-cockroachdb-264-self-hosted-eval-for-fleet-and-super.md)

## Follow-Up Queue Items

- Verify Cloudflare D1's Nov 4, 2026 `50 MB` response-size limit, `1 TB` combined storage cap, and `D1 Insights` Workers AI `CREATE INDEX` beta against official Cloudflare Changelog pages.
- Audit GCP Organization Policy controls for disabling or restricting auto-enabled Google Cloud remote MCP servers per project.
