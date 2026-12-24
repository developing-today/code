# Turso inventory — Atlas's live store (#30595 correction)

Recorded 2026-12-24 after Drew's source-of-truth correction: Atlas's
data lives in its **Turso embedded servers**; the
`atlas-ledger-snapshots` bucket is a separate corpus (the ops
ledger), not a copy of Atlas and not its backup. Two first-class
corpora, two sources of truth:

- **Atlas (live)** — the Turso estate below, queried through the
  fleet's hosted search surface.
- **Atlas Ledger** — the ops-ledger documents (quota registry,
  subscription tracker, ports registry, idea register, runbooks),
  published to the bucket and asked through `ask-the-ledger`.

## The estate (Turso org `dezren39`, platform API, 2026-12-24)

46 databases, one group (`great-star-lord`), all primary in
`aws-us-east-1`. Atlas family (32):

| database                                                 | what it is                                                                                                                                                                                                                                                                                                                                                                                                                                             |
| -------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| `atlas`                                                  | the monolith store: `sessions` (18,325), `messages` (71,551), `chunks` (107,639) + `chunks_fts` (FTS5) + `vec_snowflake_m_v2_768_f32` embeddings. Newest session **2026-10-26**. Host `atlas-dezren39.aws-us-east-1.turso.io`.                                                                                                                                                                                                                         |
| `atlas-core-internal-*` (28)                             | per-domain shards split from the monolith: agent-tooling ×4, cloudflare, content, fleet-repos ×3, home-lab ×2, infra-nix ×2, media, misc, models-and-plans ×2, people-pets, personal-admin ×4, security, work-engineering ×6. Each carries an `atlas_manifest` (`store`, `tier=internal`, `source_db=atlas`, `engine=tursodb`, materialized **2026-11-04**); schemas vary by store (`sessions`/`messages` on some, `chunks` + vector table on others). |
| `atlas-core-secret-content`, `atlas-core-secret-main-01` | the **secret tier**. The hosted search surface's `personal` ceiling excludes them; PM search does not touch them.                                                                                                                                                                                                                                                                                                                                      |
| `atlas-ask-ledger`                                       | the ask-ledger tool's own accounting database (`queries`, `exports`, `usage_counters`, plus `*_frozen_20261224` snapshots) — **not** a corpus. The ledger corpus itself is the bucket + CF AI Search instance.                                                                                                                                                                                                                                         |

The other 14 org databases are not Atlas: `fleet-queue`,
`fleet-dispatch-jobs`, `fleet-mirror`, `fleet-platform`,
`muse-meta`, `bedside-and-away`, `d1-backup-fleet-queue-backup`,
`great-star-lord`, and five `laptop-backup-*` stores.

Recency, stated as measured: the monolith's newest session is
2026-10-26 and the shards were materialized from it on 2026-11-04.
Whether a continuous ingest into Turso is running today was **not**
verified from this seat (the one landed continuous writer,
`atlas-github-comments`, feeds a staging records file per
`pkgs/atlas-search/book/concepts/ingest.md`). "Live" in the app's
label is Drew's name for this corpus — the production Atlas store,
as opposed to the ledger's dated snapshot export — not a claim that
ingest is current to the hour.

## Query surfaces over the Turso estate

1. **`atlas-search` Worker (the hosted surface — WIRED into
   pm-search-door).** `pkgs/atlas-search/worker` (#6788):
   `POST /v1/search {query, k?}` gated by a bearer gate token (vault
   name `atlas.search-worker-gate-token`). It calls
   `fleet serve search` (via `atlas-search.security.cab` + a
   Cloudflare Access service token), which embeds the query in the
   pinned Snowflake space and fans out hybrid FTS + vector over the
   shard manifest — new `atlas-core-*` databases join through
   manifest discovery, and the Worker holds **no Turso credentials
   and no shard list**. Disclosure is enforced in both directions:
   context `hosted-per-user`, ceiling `personal`,
   `max_sensitivity: internal`; a ceiling mismatch is refused.
   **Verified live from this seat 2026-12-24**: `/health` ok; a
   `provider quota registry` search returned
   `status: done, backend: turso, effective_ceiling: personal` with
   ranked chunks (`rank_sources: {fts, vector}`).
2. **Raw libSQL HTTP** (`POST https://<db>-dezren39.aws-us-east-1.turso.io/v2/pipeline`)
   per database, with the per-database tokens vaulted in the
   `turso.*` family (`turso.atlas-rw-token`,
   `turso.atlas-core-internal-<store>-token`, …). This is the
   surface `atlas-core` itself uses (`ATLAS_SHARDS=turso`; token
   resolution chain in
   `pkgs/atlas-search/book/reference/configuration.md`). Documented
   here as the fallback; **not** wired into pm-search-door — the
   hosted surface already owns fan-out, embeddings, and the ceiling,
   and the PM backend should not re-implement them or hold 28 shard
   tokens.
3. **atlas-core local search** over embedded replicas (the Rust /
   Python tooling in `pkgs/atlas-search`) — a seat/laptop surface,
   not reachable from a Worker; listed for completeness.

## Wiring decision

`pm-search-door` gains source **`atlas-live`** ("Atlas (live)"):
service binding to the `atlas-search` Worker + the gate token as a
Worker secret (`ATLAS_GATE_TOKEN`, vault
`atlas.search-worker-gate-token`). The existing bucket source is
renamed **`atlas-ledger`** ("Atlas Ledger") with its snapshot date
still stamped on the group — its publisher revival is a separate
in-flight fix, and the label stays honest until it lands. Neither
corpus is a copy, subset, or fallback of the other.
