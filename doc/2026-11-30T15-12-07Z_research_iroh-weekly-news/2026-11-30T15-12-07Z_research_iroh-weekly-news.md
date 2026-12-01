---
created: 2026-11-30
last-modified: 2026-11-30
revision: 1
---

# Iroh weekly news — research record, week of 2026-11-23 to 2026-11-30

_Weekly sweep run 2026-11-30 (Mon 09:08 CST / 15:08 UTC), job `iroh-weekly-news-digest`. Window: the last 7 days, 2026-11-23 through 2026-11-30. Paraphrased throughout; each item names its source and link. This was a quiet week by design — n0 is in its announced end-of-year "heads down" period — so the edition leads with the still-open action items from the Nov 18–19 security releases and the approaching dates, and reports the empty sweep honestly rather than padding it._

**Sources swept:** iroh.computer blog index (checked directly, 2026-11-30), n0 company posts via the same blog, release notes via the GitHub API for the n0-computer org (iroh, iroh-blobs, iroh-gossip, irpc, sendme, dumbpipe, iroh-docs), GitHub org repo activity list, Hacker News, Lobsters, Reddit and the open web via search, YouTube / conference / podcast media search.

**Sources not covered, named plainly:**

- **Iroh Discord — not yet connected.** Drew's Discord sign-in (laptop stock Chromium + CDP read route) is still being set up separately; the tracked item "Discord login setup for Iroh community access" is still waiting on Drew's sign-in as of 2026-11-29. The Discord sweep was skipped this run. Source line for the edition: "Discord not yet connected."
- **iroh-relay and pkarr release endpoints:** neither is a standalone release repo under n0-computer — the GitHub releases API returns 404 for both. The relay ships inside the main iroh repo (its releases are the iroh releases below); pkarr lives outside the n0 org. No separate release check was possible for those two names.
- **GitHub Discussions:** no new in-window discussion threads surfaced through search; Discussions are not directly enumerable with the tooling used this run, so this is a search-based negative, not a verified empty board.
- **Laptop route:** the laptop-agent channel timed out during this run, so this record was landed through the GitHub contents-API authoring route (an independent door per the 2026-11-29 GitHub-access ruling) instead of a laptop worktree. The PR/merge outcome is the same; the route deviation is recorded here.

---

## 1. Time-sensitive / action-needed (first, per standing order)

### 1.1 Still open: upgrade relays and endpoints to iroh 1.5.0 (minimum 1.4.2) — security fixes

Carried forward from just before the window, still the top action item for anyone who has not yet upgraded:

- **iroh 1.4.2 (2026-11-18)** was a security release fixing several issues in `iroh-relay` and in `iroh` itself. n0's public relays are already patched; anyone running their own relay must rebuild or switch to the 1.4.2+ release binaries themselves. It also picked up dependency security fixes: `tokio` 1.54.1 (RUSTSEC-2026-0386) and `ctutils` 0.4.6 (RUSTSEC-2026-0385), plus fixes in `portmapper`/`netwatch` 0.20.2, `n0-dns-resolver` 0.1.1, `n0-watcher` 1.0.1 and `iroh-metrics` 1.0.3. Source: n0 blog, "iroh 1.4.2 - Security Fixes for Relays and Endpoints" — https://www.iroh.computer/blog/iroh-1-4-2 ; release: https://github.com/n0-computer/iroh/releases/tag/v1.4.2
- **iroh 1.5.0 (2026-11-19)** includes all of 1.4.2 and fixes two more issues: (a) connections could leak during the relay handshake by getting around the establish timeout — the handshake is now covered by a configurable timeout (default 30 s, `RelayServiceWithNotify::with_timeout`, PR #4621); (b) proxy passwords could appear in the relay client's debug-level logs — now masked (PR #4653, GHSA-9v2v-w4v3-3qqq). Source: n0 blog, "iroh 1.5.0 - Stream Affinity, Then Heads Down" — https://www.iroh.computer/blog/iroh-1-5-0 ; release: https://github.com/n0-computer/iroh/releases/tag/v1.5.0
- **Self-hosted `iroh-dns-server`:** update alongside 1.5.0 — it moves to `n0-mainline` 0.8.0, keeping the DHT fallback in the new default client-only mode (PR #4698). Source: same 1.5.0 post.

### 1.2 Dec 31, 2026: public relay support for iroh v0.35x ends

The iroh 1.0 announcement's support schedule gives v0.35x a final day of public relay operation of **Dec 31, 2026** — one month from this edition. Anything still running 0.35.x against the public relays loses relay service at year-end. (The v0.9x / 1.0.0-rcX relay window already ended Sept 30, 2026; v1.0 is supported until end of life.) Source: n0 blog, "Iroh 1.0 - Dial Keys, not IPs" — https://www.iroh.computer/blog/v1

### 1.3 Coming wire break: iroh-gossip 1.0 changes the ALPN

Standing item, unchanged this week: the road-to-1.0 post for `iroh-gossip` (2026-11-03) states the upcoming 1.0 will use a new protocol name (ALPN), so 0.102/0.103 nodes and 1.0 nodes will not talk to each other, with no backwards-compatibility bridge planned. Apps must either update all users at once or ship both protocol versions for a while. Planned 1.0 work includes authorized topics (opaque token presented when opening a topic). Latest gossip release remains 0.103.0 (2026-11-16); no 1.0 or canary shipped this week. Source: n0 blog, "A new iroh-gossip release and the road to 1.0" — https://www.iroh.computer/blog/iroh-gossip-road-to-1-0 ; release: https://github.com/n0-computer/iroh-gossip/releases/tag/v0.103.0

### 1.4 iroh-blobs canary series: breaking API changes ahead on the road to blobs 1.0

Standing item, unchanged this week: `iroh-blobs` 0.104 (2026-10-28; patch 0.104.1 on 2026-11-04) was announced as the last release before larger API changes preparing blobs 1.0, run as a (shorter) canary series like the one that preceded iroh 1.0. The stated next steps are minimising the public API for long-term 1.0 support and internal refactors, possibly including a new blob-store abstraction (maybe experimental in 1.0). The RPC layer underneath already changed: `irpc` 1.0 (2026-11-10) stabilised the wire format blobs and gossip are built on. No new blobs release shipped this week. Sources: n0 blog, "Announcing the iroh-blobs canary series" — https://www.iroh.computer/blog/iroh-blobs-canary-series ; "irpc 1.0 - Stable RPC for the iroh ecosystem" — https://www.iroh.computer/blog/irpc-1-0 ; release: https://github.com/n0-computer/iroh-blobs/releases/tag/v0.104.1

### 1.5 Process note with a deadline shape: n0 is heads-down until January

The 1.5.0 post declares 1.5.0 the last feature release of 2026. Until January n0 is not adding features, is not triaging/discussing/labelling new feature work, and will not hand out "ready-for-pr" labels for feature PRs; the time goes to the new security landscape and hardening against AI-driven bug finding. Patch releases (1.5.x) will keep shipping as fixes land. Anyone waiting on a feature reply should not read the silence as a rejection. Source: https://www.iroh.computer/blog/iroh-1-5-0

---

## 2. Releases & roadmap

**No new releases shipped in the window (2026-11-23 → 2026-11-30)** in any of the swept repos, and **no new n0 blog posts** — the blog index still shows 98 articles with the newest dated 2026-11-19. This matches the announced heads-down period (§1.5). Latest releases on record, verified via the GitHub API on 2026-11-30:

| Repo                    | Latest release | Date       |
| ----------------------- | -------------- | ---------- |
| n0-computer/iroh        | v1.5.0         | 2026-11-19 |
| n0-computer/iroh-blobs  | v0.104.1       | 2026-11-04 |
| n0-computer/iroh-gossip | v0.103.0       | 2026-11-16 |
| n0-computer/irpc        | v1.0.0         | 2026-11-09 |
| n0-computer/sendme      | v0.37.1        | 2026-10-21 |
| n0-computer/dumbpipe    | v0.40.2        | 2026-11-19 |
| n0-computer/iroh-docs   | v0.100.0       | 2026-05-27 |

What 1.5.0 shipped (for the migration-impact record): stream affinity — pinning a `SendStream` to a chosen path (`StreamAffinity::Sticky`), blocking a stream's data on all paths (`Block`), or the default connection-chosen path (`Any`) — via noq's `SendStream::set_affinity`; new `PathListStream` wait helpers (`wait_any` / `wait_none` / `wait_closed`); relay URLs with a path prefix now work (relay behind a reverse proxy), with `RELAY_PATH` / `RELAY_PROBE_PATH` deprecated in favour of `RELAY_RELATIVE_PATH` / `RELAY_PROBE_RELATIVE_PATH`. Source: https://www.iroh.computer/blog/iroh-1-5-0

Repo activity continued without releases: the n0 org list shows pushes/updates in-window to iroh (2026-11-30), sendme (2026-11-30), dumbpipe (2026-11-29), iroh-docs (2026-11-28), awesome-iroh (2026-11-28), noq (2026-11-26) and iroh-blobs (2026-11-26) — consistent with patch-and-hardening work rather than feature work. Source: GitHub API, n0-computer org repos sorted by update time, read 2026-11-30.

Roadmap watch (unchanged): gossip 1.0 (§1.3), blobs 1.0 canary (§1.4), 1.5.x patches until year-end, feature work resumes January. Source: the posts linked above.

---

## 3. Design & ecosystem developments

- **ResorsIT P2P tools catalog** (verified against repo/release records 2026-11-13, crawled this week): in its peer-to-peer / decentralised-networks comparison, iroh is called out as the only entry at a stable 1.0 among the compared libraries, and the narrow, mature answer when the need is an authenticated connection to a device behind NAT — dial by public key, hole punching, relay fallback, self-hostable relays; libp2p is framed as the heavier alternative justified when discovery/pubsub/DHT are also needed. Source: ResorsIT Tools Catalog — https://tools.resorsit.com/tools/infrastructure-networking/p2p-networks/
- **Stack Gems P2P roundup** (crawled this week): lists iroh as a Rust building block for local-first / P2P features, with the standing production caveats — other languages go through the separate iroh-ffi bindings which trail the core, and n0's free public relays are rate-limited with no uptime guarantee, so production means self-hosting a relay or paying for hosted relays (Pro from $19/month, dedicated from $199/month per region, per that roundup). It also stresses iroh is a connection library, not a VPN. Source: Stack Gems — https://stackgems.com/tag/p2p
- No new first-party design posts (discovery, relays, bindings) appeared this week; the most recent design-direction posts remain "Blinded address lookup" (2026-10-13) and "Iroh global content discovery" (2026-09-30) on the n0 blog — https://www.iroh.computer/blog

---

## 4. Community discussion

- **Mesh LLM explainer — top10.dev, 2026-11-29.** A third-party explainer recapped n0's Mesh LLM work: sharding a model across peers connected by iroh's QUIC direct dials so no cloud endpoint sits in the middle, with the transport (NAT traversal, hole punching, streaming activations between peers) as the interesting engineering. It contrasts Mesh LLM's plumbing with Petals' libp2p-based approach and frames the pitch as sovereignty over throughput — running a large model across home machines instead of renting GPUs. It reports the original Mesh LLM post drew strong Hacker News attention (169 points, as reported there). Source: top10.dev — https://www.top10.dev/story/mesh-llm-runs-inference-across-your-friends-laptops-over-iroh-2579 ; original: n0 blog, "Mesh LLM: distributed AI computing on iroh" (2026-07-11) — https://www.iroh.computer/blog/mesh-llm
- **Hacker News, late November:** a commenter reported building a peer-to-peer online mode for an open-source Rock Band clone using iroh, noting the code works while grumbling about choices an AI coding model made in the FFI layer — a small but real "built with iroh" sighting in the wild. Source: Hacker News — https://news.ycombinator.com/item?id=50566292
- **No new Lobsters or Reddit threads found** in the window; the most recent Lobsters iroh thread remains the discussion of "Iroh global content discovery" (September post, thread crawled this week). **No new GitHub Discussions surfaced** via search (see the coverage note at the top). HackerProducts' iroh page (HN-derived sentiment) still shows its latest HN mention as 2026-10-30 — https://hackerproducts.pages.dev/p/iroh/

---

## 5. Media (talks, videos, podcasts, demos)

**No new iroh media found this week.** Searches across YouTube, conference channels, podcast indexes and blogs for the window returned no new n0/iroh talks, videos, podcast episodes or demos; the YouTube results for "iroh" were dominated by unrelated Avatar: The Last Airbender content. The top10.dev Mesh LLM explainer (§4) is written coverage, not new media. Accordingly, **no items were appended** to `doc/living/iroh/talks-and-announcements.md` this run — the catalogue stands at its 2026-11-24 state (23 items). The most recent catalogue-relevant items remain the Raspberry Pi RP2350 announcement (2026-11-06) and the irpc 1.0 post (2026-11-10), both already catalogued.

---

## 6. Mentions of Drew or his projects

**None found.** Searches for Drewry Pope / dezren39 / developing-today in combination with iroh returned only unrelated legacy npm registry records; nothing in the window mentions Drew or his projects in connection with iroh.

---

## Method & verification notes

- Blog state verified by fetching https://www.iroh.computer/blog directly on 2026-11-30 (index: 98 articles, newest 2026-11-19) and by reading the full 1.5.0 post.
- Release state verified via the GitHub API (`gh api repos/n0-computer/<repo>/releases`) on 2026-11-30 for iroh, iroh-blobs, iroh-gossip, irpc, sendme, dumbpipe, iroh-docs; org activity via `gh api orgs/n0-computer/repos?sort=updated`. The fleet `gh` transport emitted intermittent timeout warnings during the sweep; every release figure above was confirmed in a completed response.
- Community/media negatives are search-based (web search across HN, Lobsters, Reddit, YouTube and the open web), not exhaustive platform-internal queries; they are reported as "none found," not "none exist."
- Discord: not checked — route not yet connected (see top note). Never use token extraction or a self-bot; the only sanctioned route is Drew's laptop-Chromium sign-in + CDP read.

## Change log

- r1 (2026-11-30): First edition under this dated-record series. Week of 2026-11-23 → 2026-11-30: no new releases or blog posts (heads-down period); carried-forward action items: 1.5.0/1.4.2 security upgrades, v0.35x relay end-of-life 2026-12-31, gossip 1.0 ALPN break ahead, blobs canary ahead. Media sweep: no new items; talks catalogue unchanged.
