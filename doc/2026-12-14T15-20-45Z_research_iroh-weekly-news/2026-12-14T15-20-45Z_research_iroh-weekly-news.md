---
created: 2026-12-14
last-modified: 2026-12-14
revision: 1
---

# Iroh weekly news — research record, week of 2026-12-07 to 2026-12-14

_Weekly sweep run 2026-12-14 (Mon 09:08 CST / 15:08 UTC), job `iroh-weekly-news-digest`. Window: the last 7 days, 2026-12-07 through 2026-12-14. Paraphrased throughout; each item names its source and link. This week's headline is iroh 1.7.0 (2026-12-10): post-quantum key exchange by default, with a breaking 2.0 for post-quantum identity now explicitly expected "very soon."_

**Sources swept:** iroh.computer blog index and the 1.7.0 post (checked directly, 2026-12-14), n0 company posts via the same blog, Iroh Services notes inside the 1.7.0 post, release notes / changelog for iroh and its crate family (iroh, noq; search-verified for iroh-blobs, iroh-gossip, iroh-relay, irpc, pkarr, sendme), GitHub searches for the n0-computer org (releases, issues, third-party repos), Hacker News, Lobsters, Reddit and the open web via search, Bluesky, YouTube / conference / podcast media search.

**Sources not covered, named plainly:**

- **Iroh Discord — not yet connected.** Drew's Discord sign-in (laptop stock Chromium + CDP read route) is still being set up separately; the goal "Discord login setup for Iroh community access" still describes the sign-in as Drew's step. The Discord sweep was skipped this run. Source line for the edition: "Discord not yet connected."
- **GitHub Discussions:** no new in-window discussion threads surfaced through search; this is a search-based negative, not a verified empty board.
- **Reddit / Lobsters for 1.7.0 specifically:** no new threads found in search for the 1.7.0 release; the Lobsters thread in circulation is the Dec 4 discussion of the earlier PQC plan post, which was in last week's window.
- **Laptop route:** the laptop-agent transport reported down during this run and fell back to SSH, which worked; the laptop primary clone at ~/git/code is dirty and on a non-main branch, so the landing uses a fresh worktree off origin/main from that existing clone, per the standing worktree rule — the primary's dirt was left untouched.

---

## 1. Time-sensitive / action-needed (first, per standing order)

### 1.1 Upgrade to iroh 1.7.0 — post-quantum key exchange by default; update self-hosted relays and DNS servers

- **iroh 1.7.0 (2026-12-10), alongside noq 1.7.0,** now prefers the hybrid `X25519MLKEM768` key exchange (X25519 + ML-KEM-768, RFC 10024) by default in every build, including `iroh-relay` and `iroh-dns-server`. This is the first step from the Dec 3 PQC plan post, delivered a week later. It protects recorded traffic against harvest-now-decrypt-later. Source: n0 blog, "iroh 1.7.0 - Post-Quantum Key Exchange by Default" — https://www.iroh.computer/blog/iroh-1-7-0 ; changelog: https://raw.githubusercontent.com/n0-computer/iroh/main/CHANGELOG.md
- **Backwards compatible, no extra round trip:** a 1.7.0 endpoint offers both the hybrid and plain `X25519` shares, so it still connects to older endpoints, relays and DNS servers; older peers keep using `X25519`. Cost: the PQ share adds ~1 KiB, the `ClientHello` no longer fits in one QUIC packet, and simulated handshake time on a 100 ms RTT path rises ~107 ms → ~134 ms, with no extra round trips. Source: same post.
- **How it works without a C toolchain:** `noq` gained a pure-Rust `X25519MLKEM768` exchange for the `ring` backend (RustCrypto `ml-kem`); iroh enables it via the new default feature `tls-ring-ml-kem` (implies `tls-ring`, replaces plain `tls-ring` in defaults). `tls-aws-lc-rs` also prefers PQ now, and when both backends are enabled, `aws-lc-rs` now wins over `ring` (previously `ring` won). Builds with `default-features = false` + only `tls-ring` stay classical. Source: same post; PRs #4757, #4760, noq PR #937.
- **Requiring PQ is opt-in and all-or-nothing:** to require `X25519MLKEM768`, supply a crypto provider offering only that group — but that applies to endpoint, relay and DNS connections alike, so only do it once everything you talk to is on 1.7.0. Source: same post.
- **Self-hosted relays / DNS servers: upgrade them to 1.7.0.** The relay binary previously hard-coded `ring` and could only ever use `X25519`; it now uses the library's default provider on its HTTPS listener and outbound calls. The DNS server likewise only supported `ring` before; it now has the same `tls-ring` / `tls-ring-ml-kem` / `tls-aws-lc-rs` features (old `ring` feature remains as an alias). n0 recommends building both with `aws-lc-rs` for speed (needs a C toolchain). n0's public servers are already updated. Source: same post; PR #4765, issue #4747.
- **Iroh Services hosted relays:** n0 applied a security update to shared relays; no action needed there. **Dedicated relays must be updated by their owner** via the relays page (three-dot menu → Update); updating one at a time avoids downtime if you have multiple/shared relays in your map; a single dedicated relay restarts briefly (usually <20 s, at most ~1 min). Source: same post, Iroh Services section.
- **Bug fix that rides along:** the larger two-packet `ClientHello` exposed a `noq` bug where a rejected handshake never sent a close, so clients hung until idle timeout; `noq` 1.7.0 now sends the close and surfaces the error immediately. Also fixed: `IncomingZeroRttConnection::handshake_completed()` could return Ok on a resumed session whose connection was lost, and `EndpointHooks::after_handshake` no longer runs for those. Source: same post; noq #892 / PR #943, iroh PR #4742.

### 1.2 Dec 31, 2026: public relay support for iroh v0.35x ends — 17 days out

The iroh 1.0 support schedule gives v0.35x a final day of public relay operation of **Dec 31, 2026**. Anything still running 0.35.x against the public relays loses relay service at year-end. Source: n0 blog, "Iroh 1.0 - Dial Keys, not IPs" — https://www.iroh.computer/blog/v1

### 1.3 NEW: iroh 2.0 is coming "very soon" and will be a breaking identity change

The 1.7.0 post reframes the roadmap: post-quantum **identity** is the remaining half. An `EndpointId` is an Ed25519 public key; a break there enables impersonation (it does not endanger past traffic the way a broken key exchange does). Changing it is breaking, and **that change alone will be iroh 2.0** — n0 expects 2.0 "very soon," containing the identity change and nothing else; everything previously planned for 2.0 moves to 3.0. Early design lean: keep `EndpointId`s at 32 bytes by making them a hash of a combination of an Ed25519 and an ML-DSA key. **Interop between 1.x and 2.0 endpoints is explicitly undecided.** Anyone building on iroh should treat a 2.0 migration window as imminent and watch for the concrete proposal n0 promises next. Source: n0 blog, 1.7.0 post, "The Road to 2.0" — https://www.iroh.computer/blog/iroh-1-7-0

### 1.4 Standing wire break: iroh-gossip 1.0 changes the ALPN

Unchanged this week, still ahead: gossip 1.0 will use a new ALPN, so pre-1.0 and 1.0 nodes will not talk to each other, with no compatibility bridge planned. No new gossip release surfaced in the window. Source: n0 blog, "A new iroh-gossip release and the road to 1.0" — https://www.iroh.computer/blog/iroh-gossip-road-to-1-0

### 1.5 Standing: iroh-blobs canary series toward 1.0 (breaking API / RPC changes ahead)

Unchanged this week: the blobs canary series preparing blobs 1.0 continues to be the standing warning for API/RPC surface changes, on top of the already-stable `irpc` 1.0 wire format. No new blobs release surfaced in the window. Source: n0 blog, "Announcing the iroh-blobs canary series" — https://www.iroh.computer/blog/iroh-blobs-canary-series

### 1.6 Dependency heads-up: postcard 2.0.0 coming end of December / early January

A PSA filed in the iroh repo on 2026-12-13 warns that `postcard` 2.0.0 is planned by end of year / early January, with rc.5 builds available for testing. For iroh users the notable points are: the library API breaks (`use-std` feature renamed to `std`; `to_stdvec`/`to_allocvec` become `to_vec`), but **there is no wire-format change** — 1.x and 2.0 data can be exchanged without re-encoding. Source: GitHub, n0-computer/iroh issue #4781 — https://github.com/n0-computer/iroh/issues/4781

---

## 2. Releases & roadmap

| Repo / product          | Latest in / before window                                  | Date           |
| ----------------------- | ---------------------------------------------------------- | -------------- |
| n0-computer/iroh + noq  | **v1.7.0**                                                 | **2026-12-10** |
| n0-computer/iroh-blobs  | no new release found in window (latest on record v0.104.1) | 2026-11-04     |
| n0-computer/iroh-gossip | no new release found in window (latest on record v0.103.0) | 2026-11-16     |
| n0-computer/irpc        | no new release found in window (1.0.0 on record)           | 2026-11-09     |
| n0-computer/sendme      | **v0.37.3**                                                | **2026-12-11** |
| n0-computer/noq         | **noq-v1.7.0**                                             | **2026-12-09** |

- **iroh 1.7.0 details:** see §1.1 and §1.3. Blog index now lists 101 articles, newest 2026-12-10. Source: https://www.iroh.computer/blog
- **sendme v0.37.3 (2026-12-11)** — a new patch release in the window, verified via the GitHub releases API (prior: v0.37.2, 2026-12-03). Its release-notes body could not be retrieved this run (the fleet `gh` transport timed out on the follow-up read), so no contents are claimed for it here. Source: GitHub — https://github.com/n0-computer/sendme/releases/tag/v0.37.3
- **noq noq-v1.7.0 (2026-12-09)** — the companion QUIC release shipped a day ahead of iroh 1.7.0, verified via the GitHub releases API. Source: GitHub — https://github.com/n0-computer/noq
- **Roadmap shift:** 2.0 = PQ identity only, "very soon"; prior 2.0 plans move to 3.0; a more concrete 2.0 proposal and additional security fixes are promised next. Source: 1.7.0 post.
- **C-FFI lag:** an open issue (2026-12-11) asks for `iroh-c-ffi` to be updated and released — it was last released ~6 months ago and still uses iroh v1.0, so C consumers do not yet have the 1.7 PQ support. Source: GitHub, n0-computer/iroh-c-ffi issue #92 — https://github.com/n0-computer/iroh-c-ffi/issues/92

---

## 3. Design & ecosystem developments

- **Independent PQ analysis — Fran Gonzalez, "Post-Quantum Key Exchange in Tailscale, NetBird, and Iroh"** (verified against upstream trees on 2026-12-03; circulating / updated in this window): traces how each stack protects session payloads vs peer authentication. For iroh v1.6.0 it notes QUIC + TLS 1.3 with Ed25519 raw-public-key identity, and flags deployment edges that remain relevant reading for 1.7 adopters: cargo feature unification can keep `ring` enabled, provider ordering matters for the hybrid group, and neither noq nor iroh exposed the negotiated key-exchange group on established connections in permissive mode (open issue #4195), so apps could not log whether a link actually negotiated the hybrid exchange or fell back. Source: https://frangonf.com/blog/post-quantum-key-exchange-in-wireguard-and-quic-tailscale-netbird-and-iroh/
- **iroh-live — real-time audio/video over iroh (early tech preview):** the n0-computer/iroh-live repo was updated 2026-12-09. It provides a Rust library, the `irl` CLI, and a media relay for browsers; it is explicitly an early preview with frequent API changes expected and a git dependency keeping it off crates.io for now. Source: GitHub — https://github.com/n0-computer/iroh-live
- **Announcement amplification:** n0 co-founder Brendan O'Brien (b5) announced 1.7.0 on Bluesky on 2026-12-10, framing it as the step toward fully PQ iroh with PQ EndpointIds still to come. Source: Bluesky — https://bsky.app/profile/b5.bsky.social/post/3n4dvzhywv22r

---

## 4. Community discussion worth knowing

- **Show HN: Wisp — run Claude Code and Codex across machines over iroh P2P (2026-12-08; v0.1.0 documented 2026-12-11).** A third-party meta-agent harness pairs machines over iroh (Ed25519 pairing, encrypted QUIC), runs Claude Code / Codex / Pi / OpenCode locally on each machine with their own logins, and moves live sessions between machines with native session data plus staged/unstaged/untracked git changes (transcript handoff for Antigravity/OpenCode). HN reception was small (1 point / 1 comment in the tracker listings) — notable as an adopter shape, not as a popular thread. Sources: Hacker News via JQJO summary — https://jqjo.com/2026-12-08/us/technology/en/Wisp-Enables-CrossMachine-Agent-Collaboration/1347710 ; Wisp 0.1.0 write-up — https://www.ayu-sh-kr.com/news/wisp-coding-agent-session-handoff/
- **Sluice 0.1.0 — first release (2026-12-13).** A third-party file-transfer tool using iroh for QUIC, address discovery and hole punching and iroh-blobs for content-addressed storage; 0.1.0 ships binaries for six targets plus installers/images, with desktop/browser sending on its roadmap (not yet existing). Source: GitHub — https://github.com/sanamhub/sluice
- **Codeflare Inference Mesh (2026-12-13).** A self-hosted inference layer using iroh as the private runtime data plane between nodes for split serving (mesh-llm pipeline traffic over iroh QUIC), in its case with iroh relays disabled and traffic kept direct over a Cloudflare Mesh / WARP underlay. Source: GitHub — https://github.com/nikolanovoselec/codeflare-inference-mesh
- **Monoid (repo updated 2026-12-14).** A peer-to-peer, local-first project whose clients connect to stations over iroh — directly on LAN or through an end-to-end encrypted relay, with no inbound ports or VPNs — still pre-1.0 / active development. Source: GitHub — https://github.com/AFK-surf/monoid
- **No new HN front-page iroh debate, Lobsters thread, or Reddit thread for 1.7.0 was found** in search this week; community signal was adopter launches (above) and the Bluesky announcement rather than a discussion thread.

---

## 5. Media — talks, videos, podcasts, demos

**One genuinely new item this week, appended to the talks/media catalogue:**

- **Podcast: "Iroh and Rethinking the Networking Stack" — Software Engineering Daily, 2026-12-08 (53 min).** Brendan O'Brien (n0 co-founder) joins host Kevin Ball to talk about dialing public keys instead of IPs, why the current networking model forces manual coordination, NAT traversal as the hardest problem (including carrier-grade NAT variance), QUIC, relays, language bindings, and the file/stream/gossip protocols. Episode 1962. Source: Software Engineering Daily (episode listing via Hrtz) — https://hrtz.dscd.io/podcast/software-engineering-daily/6756

No new iroh talks, conference videos, or demo videos were found in the window in YouTube / conference-channel search; results for "iroh" there remain dominated by unrelated Avatar: The Last Airbender content. The catalogue append is in `doc/living/iroh/talks-and-announcements.md` in the same landing as this record: the SED episode becomes talks/videos item 11, bringing the catalogue to **26 items (11 talks/videos · 9 written announcements/releases · 6 demos/showcases)**.

---

## 6. Mentions of Drew or his projects

**None found.** Searches for Drew / Drewry Pope in combination with iroh returned no relevant results in the window; nothing in the swept sources mentions Drew or his projects in connection with iroh.

---

## Method & verification notes

- Blog state verified by fetching https://www.iroh.computer/blog and the full 1.7.0 post on 2026-12-14.
- Release state is anchored on the iroh CHANGELOG (1.7.0, 2026-12-10), the blog, and the GitHub releases API read on 2026-12-14, which verified: iroh v1.7.0 (2026-12-10), noq noq-v1.7.0 (2026-12-09), sendme v0.37.3 (2026-12-11), and no in-window releases for iroh-blobs (latest v0.104.1, 2026-11-04) or iroh-gossip (latest v0.103.0, 2026-11-16). The dumbpipe/irpc release reads and the sendme v0.37.3 notes body timed out on the slow fleet `gh` transport; dumbpipe/irpc negatives remain search-based ("none found in window"), reported as such.
- Community/media negatives are search-based across HN, Lobsters, Reddit, YouTube and the open web; they are reported as "none found," not "none exist."
- Discord: not checked — route not yet connected (see top note). Never use token extraction or a self-bot; the only sanctioned route is Drew's laptop-Chromium sign-in + CDP read.

## Change log

- r1 (2026-12-14): Edition for week of 2026-12-07 → 2026-12-14: iroh/noq 1.7.0 (PQ key exchange by default, relay/DNS upgrade actions, noq rejected-handshake fix); sendme v0.37.3 patch release (2026-12-11); 2.0 PQ-identity break announced as "very soon"; v0.35x relay EOL 2026-12-31 now 17 days out; standing gossip ALPN and blobs canary items; postcard 2.0 dependency heads-up; ecosystem (Fran Gonzalez PQ analysis, iroh-live preview, iroh-c-ffi lag); community adopters (Wisp, Sluice, Codeflare Inference Mesh, Monoid); media sweep with one catalogue append (Software Engineering Daily podcast, 2026-12-08) bringing the talks catalogue to 26 items; no mentions of Drew. Discord not yet connected.
