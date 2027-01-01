# Design: the public registry endpoint — views, filters and honesty rules

This chapter carries the v2 public registry endpoint design (issue #10712,
core topic #6277) into the book. The design record is
`doc/2026-11-27_design_id10712_public_registry_endpoint_v2.md`; this chapter
is its book coverage (§13 item 6, issue #18469). It documents what the
hosted instance's public window shows and the rules every surface over a
registry list must keep, so the window is described where its curation is
described ([open discovery — curation and abuse resistance](discovery-curation.md)).

The endpoint is a window, never a dependency. Every answer it gives is
computable by any client over its own local copies of the registry lists it
subscribes to, with the same code. A client that never touches the endpoint
loses only convenience, and a fresh self-host subscribes to no registry at
all (`ClientDiscoveryConfig::fresh_self_host`). The hosted instance differs
from anyone else's only in which list it subscribes to by default: our
curated one. That is a setting, not a protocol branch.

## What is built and what is not

The query layer lives in `id-sync`. `discovery_resolver` holds the landed
`search` and `search_filtered` functions and the `arbitrate` rule;
`registry_query` adds the attributed rows of design §6 and the freshness
fields of §4 (`attributed_search`, `fresh_search`, `list_freshness`);
`registry_signals` computes the three admitted signals of §5 from signed
lists alone. `registry_view` turns those rows into the one view model every
surface renders: rows with their keys, attribution, lookalike notices, tag
hints and freshness, plus each served list's policy and each refused list's
reason. The `id registry` CLI (#18468) prints it, as lines or with `--json`,
accepting repeatable `--list <file or dir>` and optional repeatable
`--registry-key <hex>`: `id registry --list <file or dir> browse
[--occupancy X]`, `search [Q] [--tag T] [--occupancy X]` and `detail
<world_id or prefix>`. The read-only HTTP routes (#18467) ship in
[`crates/id-web/src/registry.rs`](../../crates/id-web/src/registry.rs)
(`RegistryService`, `RegistryCounters`, `ListsAnswer`, `DetailRefusal`,
`ANSWER_MAX_AGE = "public, max-age=60"`) and answer the same view under
`/api/registry/worlds` (`?q=&tag=&occupancy=`), `/api/registry/worlds/{world}`,
`/api/registry/lists` (`{ now, lists, refused }`), and `/api/registry/counters`
(`{ browse, search, detail, lists }`), with
[`registry_view.rs`](../../crates/id-sync/src/registry_view.rs) setting
`SHORT_ID_CHARS = 12` for truncated `world_id` labels. Successful `worlds`,
`worlds/{world}`, and `lists` responses set `Cache-Control: public, max-age=60`,
while `/api/registry/counters` is served uncached; when no lists are wired in,
all four routes return `404 Not Found`. On `GET /api/registry/worlds/{world}`,
lookup refusals return uncached `DetailRefusal` JSON (`{ error }` plus `matches`
when ambiguous) with `400 Bad Request` (`DetailError::NotHex`), `404 Not Found`
(`DetailError::NotFound`), or `409 Conflict` (`DetailError::Ambiguous`). An
operator serves them with `id serve --web --registry-list <file or dir>`, adding
`--registry-key <hex>` to serve only lists signed by chosen registries. Every
list is verified when the server starts, and a list that does not verify stops
the start.

## The views (design §9)

Every surface (web page, JSON, CLI) offers the same three views over the
operator's subscribed list copies, and nothing else:

- **Browse.** Every live, listed world in the queried lists. Browsing is
  search with an empty query.
- **Search.** Browse narrowed by the filters below.
- **Detail.** One world: its announcement verbatim, the attribution of every
  queried registry, its key provenance, and each attributing registry's
  policy statement.

The endpoint is read-only. It takes no submissions and has no accounts. It
keeps aggregate operation counters only, never a per-client log, because
per-client observation is exactly the telemetry the signal set refuses. The
CLI runs the same query code as the service, so a self-hoster gets the same
rows and attribution without operating anything. If the endpoint and a
client disagree about the same lists, the endpoint has a bug.

## Filters and ordering (design §3)

A query names a set of subscribed lists (by default all of them) and
returns rows. Each list is verified exactly as a client verifies it: the
registry's signature against the chosen registry key, and every entry's
announcement against its own world key. There is no index of worlds outside
subscribed lists, no crawl and no aggregation feed.

The filters are all optional and conjunctive:

| Filter       | Matches                                                         | Notes                                                                              |
| ------------ | --------------------------------------------------------------- | ---------------------------------------------------------------------------------- |
| `q`          | Case-insensitive substring over `name` and `description`        | An empty `q` lists everything live                                                 |
| `tag`        | Exact, case-insensitive match against the announcement's `tags` | A tag is a discovery hint, never a claim the endpoint vouches for                  |
| `occupancy`  | Exactly one of `has_room`, `near_full`, `full`                  | Coarse on purpose; the endpoint never invents precision the announcements withhold |
| `visibility` | `listed` only, always                                           | Unlisted worlds are refused at inclusion and again at read time                    |

Ordering is fixed: by name, then by `world_id`. There is no relevance
ranking to tune.

## Freshness is a fact, not a score (design §4)

- **Expired is void.** An announcement past its `expires_at` does not
  appear at all, not greyed out and not marked "possibly stale".
- **Each row shows its current `seq` and the age since its `issued_at`.** A
  live world republishes at half its lifetime, so an old but unexpired
  announcement looks like what it is: valid, ageing, and one missed
  heartbeat away from void. There is no freshness curve, half-life badge or
  score, and freshness never changes the order of rows.
- **Each list states its `published_at` and `seq`.** A list copy older than
  the longest announcement lifetime it contains is refused, with the reason
  stated, rather than served as if current.

## Signals: three, and no popularity (design §5)

A signal is admitted only if it can be checked from the lists, is costly or
pointless to fake, and needs no traffic data, accounts or per-client state.
Exactly three qualify:

1. **Curator inclusion, by signature.** Which registries, by key, include
   the world, under which stated policy. Inclusion is always a named
   registry's opinion, never the endpoint's.
2. **Tombstone history.** Delistings carry their reasons and their
   registry's signature, so a delist and relist, or a delist by one registry
   while another keeps the world, stays visible.
3. **Republication continuity.** The world's own `seq` chain and `issued_at`
   times. Faking it requires the world key. It is shown as continuity, not
   endorsement.

Join counts, view counts and every other traffic-derived figure are
excluded. They are cheap for a world operator to fake, collecting them
truthfully would turn the endpoint into a tracking central index, and only
an endpoint that already has traffic could compute them. There is no
ranking of any kind.

## When registries disagree (design §6)

Disagreement between registries is the expected state. The endpoint shows
it and never resolves it:

- **One row per world.** A world any queried registry lists live appears
  once, keyed by `world_id`. The row shows the highest valid `seq` any
  registry holds, and each registry's own `seq` stays visible.
- **Every row is attributed per registry.** For each queried registry the
  row says one of three things: listed (with that list's `included_at` and
  `registry_seq`), delisted (with `removed_at` and the tombstone's reason,
  verbatim), or silent, meaning never seen, which is not disapproval.
- **No intersection mode and no merged score.** A reader who wants worlds
  that three trusted registries all list queries those three and reads the
  attribution.
- **A tombstone never vetoes.** A delisting is its registry's stated opinion
  on the row. The row stands while any queried registry lists the world
  live.

A mirror re-signs its chosen subset under its own key, so to the query
layer a mirror is a registry like any other: attribution is by signing key,
with no separate mirror badge (design §8). By convention a mirror states
what it mirrors in its policy text, which the endpoint shows verbatim.

## Honesty rules on every surface (design §7)

These apply to the page, the JSON and the CLI alike:

- **Names are claims; keys are identity.** Every row shows the `world_id`
  next to the name (truncated, with the full key one action away), and
  states who signed what: the world's own key for the announcement and
  each listing registry's key for its inclusion. A name shown without its
  key is a display bug.
- **Same-name collisions are flagged, not hidden.** When two listed worlds
  share a normalized name, both rows carry a lookalike notice pointing at
  each other. The endpoint never picks the "real" one.
- **Tags are labelled as hints.** A tag match is shown as matching an
  unsigned hint, and the filter repeats that warning where a tag is
  entered.
- **Policy is one action away.** Every attributing registry's inclusion
  policy statement is reachable from each row it attributes, so "included"
  always comes with "by whom, under what stated rules".
- **Tombstone reasons are shown attributed and unedited.** The endpoint
  does not moderate them; a delister owns their words in public.

## What the endpoint does not do

- It does not rank, recommend or score worlds, and it keeps no central
  index (design §5, upholding v1 §12).
- It does not adjudicate name disputes or delist for confusing similarity;
  that judgment is each curator's, in their own list.
- It does not gate joining, publishing or resolving. Invites and pkarr
  lookups never pass through it.
- Rate limits, abuse response and fair scheduling (#1067) are the hosted
  operation's concern. They govern how the instance runs, never what a
  query returns.

## Canonical living specifications and CI

- **Separate registry surfaces:** The public world discovery endpoint (`/api/registry` in [`id-web/src/registry.rs`](../../crates/id-web/src/registry.rs)) is distinct from the Iroh program registry (`/id-program-registry/1` in [`program_registry_net.rs`](../../crates/id-worlds/src/program_registry_net.rs)) and the capability `PROVIDER_REGISTRY` catalog in [`WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md) (§4).
- **Host ABI:** [`ABI.md`](../../examples/roc-world/ABI.md) defines the Roc guest/host Plaza ABI v1 boundary for worlds listed through discovery (`16` `plaza_*` exports + linear `memory`, `plaza_abi_version() -> 1`, and paired startup profile getters `plaza_compiler_dialect_version() -> 1` for `roc-v1` and `plaza_state_codec_version() -> 1` for `utf8-text-v1`), alongside the browser [`roc-web-wasm/ABI.md`](../../examples/roc-web-wasm/ABI.md) (`14` `web_*` exports + linear `memory`, `web_abi_version() -> 1`, `12` required + `2` optional diagnostic exports `web_error_ptr`/`web_error_len`) and the native `x64musl` and `arm64musl` 3-callback stdio platform ([`roc-stdio/platform.roc`](../../examples/roc-stdio/platform.roc): `roc_init`, `roc_update`, `roc_view`).
- **CI & schedule registry:** [`doc/fleet-schedule-registry.md`](../../../../doc/fleet-schedule-registry.md) tracks the scheduled check inventory, including [`.github/workflows/id-check.yml`](../../../../.github/workflows/id-check.yml) (daily at `41 8 * * *` / `08:41 UTC`, plus `workflow_dispatch`, `5`–`60` minute per-job timeouts) and [`.github/workflows/id-roc-game.yml`](../../../../.github/workflows/id-roc-game.yml) (daily at `17 7 * * *` / `07:17 UTC`, plus `workflow_dispatch`).
- **Patch-series exchange:** [`doc/living/patch-series-exchange.md`](../../../../doc/living/patch-series-exchange.md) governs how doc and code patch series are produced, audited, and exchanged.
