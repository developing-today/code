---
created: 2026-12-07
last-modified: 2026-12-07
revision: 1
---

# Iroh weekly news — research record, week of 2026-11-30 to 2026-12-07

_Weekly sweep run 2026-12-07 (Mon 09:08 CST / 15:08 UTC), job `iroh-weekly-news-digest`. Window: the last 7 days, 2026-11-30 through 2026-12-07. Paraphrased throughout; each item names its source and link. After last week's quiet heads-down edition, this was the biggest iroh week in the series: a hardening release (iroh 1.6.0) with a new relay protocol version and two published security advisories, and a post-quantum roadmap post responding to the Dec 2 NSA advisory._

**Sources swept:** iroh.computer blog index and the two new posts (checked directly, 2026-12-07), n0 company posts via the same blog, release notes via the GitHub API for the n0-computer org (iroh, iroh-blobs, iroh-gossip, irpc, sendme, dumbpipe, iroh-docs, noq), the iroh CHANGELOG on main, Hacker News, Lobsters, Reddit and the open web via search, YouTube / conference / podcast media search.

**Sources not covered, named plainly:**

- **Iroh Discord — not yet connected.** Drew's Discord sign-in (laptop stock Chromium + CDP read route) is still his outstanding step; the tracked item "Discord login setup for Iroh community access" was still active / waiting on Drew as of 2026-12-03, and the Dec 1 nudge went out without a completion. The Discord sweep was skipped this run. Source line for the edition: "Discord not yet connected."
- **iroh-relay and pkarr release endpoints:** neither is a standalone release repo under n0-computer — the GitHub releases API returns 404 for both (re-confirmed this run). The relay ships inside the main iroh repo; pkarr lives outside the n0 org.
- **GitHub Discussions:** no new in-window discussion threads surfaced through search beyond Discussion #4532 (EndpointId crypto-agility), which was surfaced via a third-party analysis; Discussions are not directly enumerable with the tooling used this run, so negatives here are search-based, not a verified empty board.
- **Iroh Services announcements:** no separate announcement post found this week; the services docs pages (shared/dedicated relays) show last updates of 2026-11-23, just before the window.
- **Landing route:** as in the previous run, this record is landed through the GitHub contents-API authoring route (an independent door per the 2026-11-29 GitHub-access ruling) rather than a laptop worktree; the PR/merge outcome is the same and the deviation is recorded here.

---

## 1. Time-sensitive / action-needed (first, per standing order)

### 1.1 NEW — Upgrade to iroh 1.6.0: Relay Protocol v3 fixes a cross-relay replay (GHSA-6c8f-xpqm-ff3v)

iroh 1.6.0 shipped 2026-12-02 as a hardening release. The headline fix: when a relay cannot authenticate a client through TLS (for example behind a TLS-terminating proxy, or in the browser), it falls back to a challenge-response handshake — and in protocol v1/v2 that signature was not tied to a particular relay, so a malicious relay could replay it to another relay and kick the client off. Relayed traffic stayed end-to-end encrypted either way. Protocol v3 binds the signature to the relay URL the client dialed. To require it:

- Relay operators: set `relay_urls` (defaults to `https://` URLs from `tls.hostname`) and `min_protocol_version` in the relay config.
- Endpoints: use the new `min_relay_protocol_version` on the endpoint builder.
- Allowing v1/v2 keeps older clients working but leaves them open to the replay. `ProtocolVersion::all` and `handshake::serverside` are deprecated; use `ProtocolVersion::at_least` and `handshake::serverside_url_bound` instead. Relay servers only offer v3 when configured with their relay URLs, and `ProtocolVersion::default()` still returns V2 for backwards compatibility (docs.rs, iroh-relay 1.6.0 source notes).

n0's own instruction leads the post: update your relays, DNS servers, and applications. Contributor bxff first raised the issue. Sources: n0 blog, "iroh 1.6.0 - Hardening" — https://www.iroh.computer/blog/iroh-1-6-0 ; advisory GHSA-6c8f-xpqm-ff3v (linked from the post); release: https://github.com/n0-computer/iroh/releases/tag/v1.6.0

### 1.2 NEW — noq 1.6.0: any client could crash a listening server (GHSA-58v7-prvq-5462)

In `noq` (n0's QUIC implementation, required at 1.6.0 by iroh 1.6.0), two forged Initial packets in a single datagram could crash a listening server: the first closed the connection, the second triggered a protocol violation while it was draining, hitting an assertion. noq now stops processing packets once a connection is draining. Anyone running a noq-based listener should be on 1.6.0. Source: n0 blog, "iroh 1.6.0 - Hardening" — https://www.iroh.computer/blog/iroh-1-6-0 ; advisory GHSA-58v7-prvq-5462 (linked from the post).

### 1.3 Dec 31, 2026: public relay support for iroh v0.35x ends — 24 days out

Carried forward, now close: the iroh 1.0 announcement's support schedule gives v0.35x a final day of public relay operation of **Dec 31, 2026**. Anything still running 0.35.x against the public relays loses relay service at year-end. Source: n0 blog, "Iroh 1.0 - Dial Keys, not IPs" — https://www.iroh.computer/blog/v1

### 1.4 Post-quantum: no known practical attack today, but the migration clock is now public

n0's Dec 3 post (full summary in §2/§3) responds to the Dec 2, 2026 NSA advisory (PP-26-4956) and the joint ONCD/NSA/CISA statement. The action-relevant points: there is **no known practical attack** on iroh's current X25519/Ed25519 (Curve25519) cryptography today, and the agencies state the advances "do not present an immediate and widespread threat"; but "harvest now, decrypt later" applies to recorded traffic now, so n0 will enable hybrid `X25519MLKEM768` key exchange by default "in the coming weeks." It is already available opt-in today — with one known bug to be aware of: graceful connection closure can fail in some cases with hybrid handshakes (noq issue #892, linked from the post). Source: n0 blog, "iroh, the NSA and PQC" — https://www.iroh.computer/blog/iroh-the-nsa-and-pqc

### 1.5 Standing wire breaks, unchanged this week

- **iroh-gossip 1.0 will change the ALPN**, so 0.102/0.103 nodes and 1.0 nodes will not talk to each other, with no backwards-compatibility bridge planned. Latest gossip release remains 0.103.0 (2026-11-16); no 1.0 or canary shipped this week. Source: n0 blog, "A new iroh-gossip release and the road to 1.0" — https://www.iroh.computer/blog/iroh-gossip-road-to-1-0
- **iroh-blobs canary series:** 0.104.x was announced as the last release before larger API changes preparing blobs 1.0. Latest blobs release remains 0.104.1 (2026-11-04); no canary shipped this week. Source: n0 blog, "Announcing the iroh-blobs canary series" — https://www.iroh.computer/blog/iroh-blobs-canary-series

---

## 2. Releases & roadmap

### 2.1 iroh v1.6.0 + noq v1.6.0 — 2026-12-02 (the headline release; two tool patches followed on Dec 3, §2.2)

Release published 2026-12-02T23:54:20Z. n0 frames it as the product of an end-of-year bug-and-security squash driven by reports from Anthropic's OSS Scanner: taken seriously because every externally filed advisory (usually LLM-found) was also found by the scanner, and the reports arrived with repros and regression tests. n0 used AI for organising, triage, initial verification, suggested fixes and self-review, with humans reading and approving every change before merge. The bulk of the findings were DoS / service-disruption issues against relays and the DNS servers; none could break encryption or achieve remote code execution, and endpoint-to-endpoint encryption held throughout, including via relays. Because many scanner "vulnerabilities" were bugs with no reasonable exploit path, 1.6.0 carries many fixes but few advisories — the two published advisories are §1.1 and §1.2, both also raised by humans.

What shipped (changelog, verified against `CHANGELOG.md` on main):

- **Features:** relay protocol v3 (§1.1); clients now report relays that support none of the offered protocol versions; relay listener listen backlog increased (#4699); embedders can replace a relay service's URLs.
- **`iroh`:** a full send queue for one relay no longer stalls all relays — datagrams are dropped and counted in the new `send_relay_queue_full` metric; home relay is given up when it leaves the relay map; endpoint maps keyed with RandomState (#4729); tokio time source in the noq runtime (#4677).
- **`iroh-relay`:** WebSocket stream fails on non-binary messages; streams and datagrams refused on QUIC address discovery (QAD) connections; backoff when accepting connections fails (#4719); failed certificate reloads are logged and retried.
- **`iroh-dns-server`:** request body size and duration bounded, bodies copied as they arrive; IPv6 pkarr publishers rate-limited per /64; smart rate limit keyed on the forwarded client IP; NODATA answers and cache correctness fixes.
- **`noq`:** the §1.2 crash fix; reset streams now drop their send buffers on reset instead of letting a peer pin memory; `read_to_end` can no longer read past its size limit with out-of-order data (fix ported from quinn#2861); idle/close timers capped at 60 s so a peer cannot stretch out `Endpoint::close()` / `Router::shutdown()`.
- **Process/CI:** security-relevant behaviour documentation started (#4713); zizmor/pinact checks in the merge queue (#4726); iroh 1.6.0 requires noq 1.6.0.

**What's next, per the post:** more of the same — bug and security fixes through the end of the year. Sources: n0 blog — https://www.iroh.computer/blog/iroh-1-6-0 ; changelog — https://raw.githubusercontent.com/n0-computer/iroh/main/CHANGELOG.md ; release — https://github.com/n0-computer/iroh/releases/tag/v1.6.0

### 2.2 Crate family — sendme and dumbpipe patch releases on Dec 3; the rest unchanged

Also in the window: **sendme v0.37.2** and **dumbpipe v0.40.3**, both published 2026-12-03 at 14:02 UTC, one minute apart — the matching timestamps indicate coordinated patch releases of n0's two iroh-based tools the day after 1.6.0 (their release notes were not read in this sweep; the coordination reading is from the timestamps). No new releases in iroh-blobs, iroh-gossip, irpc or iroh-docs.

Verified via the GitHub API on 2026-12-07:

| Repo                    | Latest release | Date       |
| ----------------------- | -------------- | ---------- |
| n0-computer/iroh        | v1.6.0         | 2026-12-02 |
| n0-computer/iroh-blobs  | v0.104.1       | 2026-11-04 |
| n0-computer/iroh-gossip | v0.103.0       | 2026-11-16 |
| n0-computer/irpc        | v1.0.0         | 2026-11-09 |
| n0-computer/sendme      | v0.37.2         | 2026-12-03 |
| n0-computer/dumbpipe    | v0.40.3        | 2026-12-03 |
| n0-computer/iroh-docs   | v0.100.0       | 2026-05-27 |

**noq note:** the `n0-computer/noq` repo's GitHub releases list still tops out at noq-v1.1.0 (2026-07-20) — noq 1.6.0 is evidenced by the iroh 1.6.0 changelog ("Require noq 1.6.0"), the blog index line ("Release of iroh v1.6.0, alongside noq v1.6.0") and the §1.2 advisory, not by a GitHub release in that repo. The second published advisory, GHSA-6c8f-xpqm-ff3v ("iroh-relay: challenge signature isn't bound to the relay"), was confirmed in the iroh repo's advisory list with a publish time of 2026-12-02T23:55:34Z; GHSA-58v7-prvq-5462 does not appear in the iroh repo's advisory list (it belongs to noq) and is cited via the 1.6.0 post. A GitHub search for notable merged PRs since Nov 30 errored at the transport level during this run; the changelog (§2.1) is the PR-level record used instead.

### 2.3 Roadmap

- **PQ TLS by default "in the coming weeks"** (§1.4, §3.1); public relays still default to classical X25519 today and will be upgraded as the rollout starts.
- **PQ identity undecided:** how/if 32-byte `EndpointId`s change is not decided (see §3.1). A third-party code-level analysis reports maintainer flub's position in Discussion #4532 as preferring no crypto-agility in `EndpointId` for now — stay on Ed25519 until classical identities are practically vulnerable, then ship a breaking major version (see §3.2).
- **gossip 1.0 / blobs 1.0** (§1.5) remain the standing pre-1.0 protocol work; feature work in the core was announced as resuming in January (1.5.0 post), with December given to hardening — 1.6.0 is exactly that.

---

## 3. Design & ecosystem developments

### 3.1 "iroh, the NSA and PQC" — n0's post-quantum plan (2026-12-03)

The week's second official post lays out the design work behind §1.4. Two parts must be upgraded: TLS encryption and Ed25519-based identity. TLS comes first because recorded traffic is exposed to harvest-now-decrypt-later; identity breaks only enable future active impersonation, so it can move second. The TLS choice follows RFC 10024: hybrid X25519 + ML-KEM-768, secure if either holds, fully backwards compatible at first (older clients keep the classical default; enforcement will be configurable per Endpoint). Measured cost: initial packets grow by roughly 1 KiB, so the ClientHello no longer fits one QUIC packet; on a simulated 100 ms RTT path the handshake grows from ~107 ms to ~134 ms, with no extra roundtrips. n0's public relays still run the classical default and will be upgraded during the rollout. For identity, the tension is explicit: n0 wants to keep ergonomic 32-byte identities, but PQ public keys are considerably larger; the algorithm choice and the backwards-compatibility story are both undecided, and proposals will be posted on the blog as they firm up. WireGuard's v2 investigation is cited as a forerunner facing the same problem. Source: n0 blog — https://www.iroh.computer/blog/iroh-the-nsa-and-pqc

### 3.2 Independent code-level analysis of PQ key exchange across Tailscale, NetBird and iroh (2026-12-03)

Fran Gonzalez traced the Dec 2 advisory fallout across three codebases, verifying iroh v1.6.0 directly against the upstream tree (noq 1.6.0, rustls 0.23.46, Ed25519 raw public keys per RFC 7250; hybrid `X25519MLKEM768` available via the AWS-LC provider example, while the default `ring` provider offers classical groups). Three sharp deployment edges are flagged for iroh specifically: (1) Cargo feature unification can keep `ring` enabled — the `Minimal` preset prefers `ring` when both provider features are on, and the AWS-LC provider puts classical X25519 first unless groups are ordered explicitly; (2) neither noq nor iroh exposes the negotiated key-exchange group on established connections, so apps cannot log or verify whether a link actually negotiated the hybrid group or fell back (open issue #4195); (3) configuring a strict hybrid-only provider also governs relay/discovery TLS, which currently locks the client out of n0's public relays — open PR #4528 proposes a separate `ca_crypto_provider`. Issue #4740 requests an option to disable TLS early data (0-RTT inherits the cached ticket's original key exchange). Source: Fran Gonzalez — https://frangonf.com/blog/post-quantum-key-exchange-in-wireguard-and-quic-tailscale-netbird-and-iroh/

### 3.3 Production report + pricing critique: outl moves off its dedicated relay (c. 2026-11-30)

The open-source sync project outl published a detailed production post: its October Iroh Services bill was $219.88 — $19 Pro plus a dedicated relay billed as a clock at $0.27/hour (744 hours), not a usage meter. The post is explicit that the price is fair for a company and the wrong shape for a zero-revenue project that cannot count or cap its installs, and that the meters around the clock (egress past 250 GB at $0.09/GB, per-region relays) are what would grow with users. outl now self-hosts n0's own published `n0computer/iroh-relay` v1.5.0 image on a $6/month droplet (`relay.outl.app`), with measured traffic of ~231 GiB out over 484 hours at ~24 concurrent connections, and a careful write-up of relay config defaults (QUIC address discovery is off unless enabled; metrics bind behaviour; key-cache sizing; the silent `Config::default()` fallback if the config path is missing). The old dedicated relay stays paid until pre-migration installs age out, because the relay URL is compiled into released clients. Source: outl blog — https://outl.app/blog/the-relay-was-priced-for-a-company

### 3.4 TakeDrop: local-first file transfer on iroh, explained (c. 2026-11-30)

TakeDrop's engineering blog explains its connection strategy: its Rust engine (`takedrop-core`, built on iroh) looks for paired devices on local Wi-Fi / Personal Hotspot first, and falls back to an end-to-end-encrypted relay when the network blocks direct connections. TakeDrop runs no relay of its own yet — it uses n0's public relays — and has no accounts or cloud device directory. A small, current example of iroh invisible inside a consumer file-transfer product. Source: TakeDrop — https://gettakedrop.com/blog/why-direct-wifi-transfers-still-need-an-encrypted-relay

### 3.5 T3 Code project sharing over iroh (community report, 2026-12-01)

Two independent comparison roundups this week (see §4) both cite a Dec 1 community report that T3 Code shares projects end-to-end encrypted over iroh with no account — another coding-tool adopter sighting, reported second-hand; no first-party T3 Code post was found in the sweep. Sources: qcode.cc — https://qcode.cc/en/tailscale-vs-zerotier-vs-netbird-vs-cloudflare-mesh and https://qcode.cc/en/ngrok-alternatives-ai-coding-agents

---

## 4. Community discussion

- **Lobsters — the PQC post (submitted 2026-12-04):** n0's "iroh, the NSA and PQC" was submitted to Lobsters (by domenkozar) and tracked as a hot story on Dec 4; the thread itself stayed small (2 points, no comments at crawl time). The wider NSA/PQC story drew the large threads elsewhere: The Morning Dev's roundup counts 832 comments across its 34-source coverage, with Hacker News commenters split between taking the warning seriously and calling it vague. Sources: The Morning Dev — https://themorning.dev/story/iroh-the-nsa-and-pqc-614c2fb0a9d3f578 ; Lobsters via zerohour.day — http://zerohour.day/item/614c2fb0a9d3f578a314a1560bb5ef4d774daed4
- **Lobsters — Telecons devlog (2026-12-02):** a devlog for Telecons ("teleconsole"), a Jeff Lindsay project building a Parsec/Moonlight-style low-latency screen-streaming core over peer-to-peer QUIC, drew a Lobsters thread; the poster notes the project uses iroh for networking. The devlog itself explains the choice: iroh takes QUIC and adds NAT traversal and peer rendezvous via shareable tickets, so Telecons uses QUIC-via-iroh as its baseline transport, with a Zig I/O-agnostic core around it. Sources: Lobsters — https://lobste.rs/s/crviw5/telecons_devlog_building_parsec ; devlog — https://yavchn.com/story/lobsters/crviw5
- **Mesh LLM re-coverage — top10.dev (2026-12-02 and 2026-12-05):** two new editorial pieces re-surfaced n0's Mesh LLM work (originally July 2026, already catalogued). The Dec 2 piece argues the interesting part is the transport, not the model — distributed inference kept failing on NAT traversal and discovery, and iroh packages that layer reusably. The Dec 5 piece frames Mesh LLM as "essentially Petals with the networking problem finally solved," while being refreshingly honest that the trust problem (a peer holding a middle slice of your model sees invertible activations) is unsolved. This is third-party re-coverage of an existing demo, not a new n0 release — reported as such. Sources: top10.dev — https://www.top10.dev/story/irohs-mesh-llm-demo-the-interesting-part-isnt-the-llm-2609 and https://www.top10.dev/story/mesh-llm-puts-inference-on-a-p2p-transport-and-it-actually-makes-sense-2643
- **Comparison roundups — qcode.cc (2026-12-02/03):** a mesh-VPN comparison and an ngrok-alternatives guide both added iroh coverage this week, consistently (and correctly) framing iroh as a library for building P2P into a product rather than a VPN or tunnel product, citing 1.5.0 (Nov 19) as the last feature release of 2026 and the T3 Code sighting (§3.5). Sources: qcode.cc, linked in §3.5.
- **Coverage trackers:** Navigators Insights published a 90-day impact analysis of the PQC post (Dec 3–4), and the PQC post was shared on Bluesky by b5 on Dec 3. Sources: https://insights.navigatorslab.com/story/iroh-the-nsa-and-pqc-software-dev-insights--lobsters-007jbsx ; https://bsky.app/profile/b5.bsky.social/post/3n3rpl7noqs2k
- **Hacker News:** no new iroh-headline thread found in the window; HN discussion centred on the broader NSA/PQC story (the Anthropic lattice paper thread is linked from n0's own PQC post). HackerProducts' HN-derived iroh page still shows its latest HN mention as 2026-10-30 — https://hackerproducts.pages.dev/p/iroh/
- **Reddit:** no new iroh threads found in the window (search-based negative, as before).

---

## 5. Media (talks, videos, podcasts, demos)

- **NEW — Workshop: "Let's write a QUIC protocol" — Rust NYC: The UnConf 2026 (2026-12-04).** Brendan O'Brien (b5, n0 founder) ran a one-hour hands-on workshop at Rust NYC's UnConf in New York: writing a QUIC networking protocol from scratch in Rust against a pre-planned repo, exploring cheap bidirectional streams by building a custom protocol and interoperating with fellow attendees. Iroh was also one of the event's sponsors. No recording was found in the sweep; the listing is the record. **Appended to the talks catalogue this run** (see the change log). Sources: Meetup — https://www.meetup.com/rust-nyc/events/317259308/?eventOrigin=home_logged_out_near_location ; Luma — https://luma.com/fkm536ya
- **Announcement posts (official, counted in §2/§3):** "iroh 1.6.0 - Hardening" (2026-12-02) and "iroh, the NSA and PQC" (2026-12-03) on the n0 blog. The PQC post is **appended to the talks catalogue** as a written announcement this run, and the catalogue's release-cadence note is updated to 1.6.0.
- **No new YouTube videos or podcast episodes found.** Media searches across YouTube, conference channels and podcast indexes for the window returned no new n0/iroh talks or episodes beyond the UnConf workshop above; as in previous runs, generic "iroh" video results were dominated by unrelated Avatar: The Last Airbender content, so the media search was run with n0/QUIC-specific terms.

---

## 6. Mentions of Drew or his projects

**None found.** Searches for Drewry Pope / Drew Pope in combination with iroh returned no relevant results (only unrelated namesakes); nothing in the window mentions Drew or his projects in connection with iroh.

---

## Method & verification notes

- Blog state verified by fetching https://www.iroh.computer/blog directly on 2026-12-07 (index: 100 articles, newest 2026-12-03) and by reading the full 1.6.0 and PQC posts and the 1.6.0 changelog section.
- Release state verified via the GitHub API (`gh api repos/n0-computer/<repo>/releases`) on 2026-12-07 for iroh (v1.6.0, 2026-12-02T23:54:20Z), iroh-blobs, iroh-gossip, irpc, sendme (v0.37.2, 2026-12-03), dumbpipe (v0.40.3, 2026-12-03), noq and iroh-docs; advisories via the iroh repo's security-advisories list. The fleet `gh` transport emitted timeout warnings during the sweep; every release figure above was confirmed in a completed response. One merged-PR search query failed with a transport protocol error and is disclosed in §2.2 rather than retried into a claim.
- Community/media negatives are search-based (web search across HN, Lobsters, Reddit, YouTube and the open web), not exhaustive platform-internal queries; they are reported as "none found," not "none exist." Dates for the outl and TakeDrop posts are given as c. 2026-11-30 from search-index freshness, as neither page prints a publication date in its text.
- Discord: not checked — route not yet connected (see top note). Never use token extraction or a self-bot; the only sanctioned route is Drew's laptop-Chromium sign-in + CDP read.

## Change log

- r1 (2026-12-07): Week of 2026-11-30 → 2026-12-07. Headline: iroh 1.6.0 hardening release (Relay Protocol v3, GHSA-6c8f-xpqm-ff3v; noq crash fix, GHSA-58v7-prvq-5462) and the Dec 3 post-quantum plan post. Carried: v0.35x relay end-of-life 2026-12-31; gossip 1.0 ALPN break and blobs canary still ahead, no new releases in either repo. Media: one new catalogue item (Rust NYC UnConf workshop, 2026-12-04) plus the PQC announcement post appended to `doc/living/iroh/talks-and-announcements.md`.
