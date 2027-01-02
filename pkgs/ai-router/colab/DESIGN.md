# Colab repo notebooks — summarize / classify / embed (Drew 2027-01-02)

Committed notebooks, manual trigger only. No training, no rerank yet.
Results do NOT live only in the notebook: notebooks are thin drivers;
outputs land in Atlas (embed records + node summaries/classifications)
and Drive (JSONL run archive). Notebook outputs are cleared before commit.

## Layout (target in developing-today/code)

- `pkgs/ai-router/colab/notebooks/00_setup.ipynb` — runtime check, secrets
  (Colab secret `AI_ROUTER_TOKEN`, ai:batch), manual-release gate check.
- `01_ingest_repos.ipynb` — shallow-clone listed repos, walk tree, build
  node manifest (repo/dir/file), content hashes, sensitivity assignment,
  secret-path exclusion. Incremental: unchanged hash = skip downstream.
- `02_summarize_classify.ipynb` — bottom-up: parts -> file -> dir -> repo.
- `03_embed_export.ipynb` — embed content/summaries/classifications,
  export to Atlas + Drive JSONL, complete ai-router batch.
- `04_query_verify.ipynb` — file/dir/both queries, privacy assertions.
- `pkgs/ai-router/colab/repo_pipeline.py` — shared pure logic (chunking,
  taxonomy, inheritance, privacy pre-filter); unit-tested off-Colab.
- `pkgs/ai-router/colab/runner.py` — existing claim/complete loop; the
  notebooks are the compute it execs (or Drew runs them interactively).

## Models (T4/L4, load sequentially, never co-reside)

- Summarize/classify: small instruct LLM, 4-bit (Qwen2.5-Coder-7B-Instruct
  class). Classification is constrained: JSON `{labels:[{label,confidence}]}`
  from fixed taxonomy only; invalid labels dropped in `repo_pipeline`.
- Embed: `Snowflake/snowflake-arctic-embed-m-v2.0`, 768d — Atlas pinned
  space; never substitute (vectors must compare with stored corpus).

## Pipeline

1. Ingest: nodes for repo/dir/file; files >6k chars split into parts
   (md headings / code symbols / size windows). Parts classified only
   when a file is large or mixed — small files classify whole.
2. Summarize+classify parts, aggregate to file (weighted vote), summarize
   file from part summaries + head; dir summary from child summaries,
   dir classification = aggregate of children; repo likewise. Summaries
   themselves get classified (summary classification may differ from
   content classification; both stored, source-tagged).
3. Embed per node: content chunks (parts), summary, classification text.
   Every embed record carries node_id/kind/path, sensitivity, effective
   classifications, model/dims, content hash.

## Classification inheritance (dir -> file)

- Effective = own labels + inherited dir labels at 0.7x confidence,
  `source:"inherited"`, provenance `from:<dir id>`.
- Filters: `include_inherited` flag — default on for recall, off for
  precision. Inherited never overrides an own label, never changes
  sensitivity. Query modes: `file` (file+part), `dir` (dir+repo), `both`.

## Privacy (hard rules)

- Ladder public < internal < private < sensitive. Colab is external:
  only public/internal nodes are eligible, secret paths always excluded,
  and only inside a manually released batch (held -> release, ai:admin).
  No cron, no queue-depth auto-provision, no tunnel/serving.
- Dir summary sensitivity = max child sensitivity it summarizes. A
  lower-sensitivity dir summary may be generated separately from only
  children at/below that level (stored as its own record).
- Query: sensitivity pre-filter BEFORE vector search — more-private
  embeds are never surfaced, ranked, or counted (no post-filter leak).
  Caller clearance caps results; classification filters apply after.

## Incremental + provenance

- Content hash per node; unchanged subtree skipped; changed file
  invalidates its dir chain summaries only.
- Run archive JSONL to Drive: manifest, summaries, classifications,
  embed records (vectors in Atlas; archive stores hashes + metadata),
  model versions, CU/session duration for gpu-tuning review.
- Atlas ingest: embed records via existing atlas_store path; node
  summaries/classifications as session-like documents keyed by node_id
  (exact endpoint wiring is the one integration TODO — schema above).

## Manual trigger flow

Drew releases batch (ai-router `/batch/:id/release`) -> runs notebook
(or laptop script via google-colab-cli exec) -> notebook claims,
computes, exports, completes, exits; session released immediately.

## Search design (Drew 2027-01-02 11:40)

- Inheritance: 0.7x per level, all ancestors to repo root
  (parent .7, grandparent .49, root .7^depth), nearest wins, own beats
  inherited, source/from/distance recorded, filterable.
- Classification: multiple versioned schemas (topic/sensitivity/kind/
  language), expandable by registry entry, no code change.
- Query language (`search_query.py`): terms, "phrases", +required,
  -excluded, label:x filter, -label:x exclude, label:x++ boost points,
  kind:file|dir|both, path:glob, term++/+++ boost x2/x4, term--/---
  derank x.5/x.25, term^2.5 manual factor. Classification-only search
  is a separate mode (label confidence ranking, no text signal).
- NL preprocessing: deterministic rules extract kind intent + label
  hints (synonyms) + drop filler; explicit syntax passes through.
  LLM rewrite optional, never required.
- Scoring: not raw highest. BM25 + Snowflake merged by RRF rank
  (production atlas-core fusion.rs; rrf_k=10, weights 1/1 from
  query-parameters-v1.json — the eval-tested config), label boosts
  add points post-fusion, excludes drop.
- Luna rerank: opt-in hook, off by default, top-20 reorder only,
  never filters, privacy pre-filter already applied.
- Trace storage: every deterministic+Luna preprocess/rerank I/O embedded
  (Snowflake 768d via caller) + stored (JSONL/Atlas sink). Luna prompt =
  static schema+policy+graded examples prefix (prompt-cache friendly),
  tail = original + deterministic transform.
- Secret traces (Drew 2027-01-02 11:57): stored too, separate bucket marked
  secret altogether, split Drive + Atlas: Drive secret folder = full payload
  JSONL archive (only plaintext home, access-gated); Atlas secret partition =
  metadata + embedding + payload hash/Drive pointer only, no plaintext.
  Secret clearance required to query; clearance pre-filter BEFORE vector
  search (never surface/rank/count below clearance). Fail closed: no secret
  sink = refused, never written to the normal sink. `TraceRouter` in
  `search_query.py`.
- CF Luna: gpt-6-luna is OpenAI via AI Gateway, NOT Workers AI catalog —
  no free Neuron tier for it ($0.10/$0.50 per M). Gateway cache exact-match
  opt-in (cf-aig-cache-ttl), plus OpenAI prompt caching on static prefix.
