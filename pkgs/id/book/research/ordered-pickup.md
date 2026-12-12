# Ordered ID pickup list

## Priority update, December 12, 2026 at 20:00 UTC

Check for an active lease, reviewable branch or newer result before claiming. Take the first available row in each independent area. [Earlier order](https://github.com/developing-today/code/blob/d439989f75c24e39012adf026ebbbd82bbc0a4d9/pkgs/id/book/research/ordered-pickup.md). The census below is historical. A linked PR may still be in verification.

| Rank | User outcome | Evidence or work to review | Next acceptance check |
| ---: | --- | --- | --- |
| 1 | Turn a note into a study card | [#24327](https://github.com/developing-today/code/pull/24327) resolves exact passages on web and terminal. [#24316](https://github.com/developing-today/code/pull/24316) previews a dated handoff in Meeting Planner. | [#24341](https://github.com/developing-today/code/issues/24341) and [#22595](https://github.com/developing-today/code/issues/22595). Revoke between review and commit. Cancel without a draft. Retry without a second card. A reference-only card must not retain the quotation text. |
| 2 | Keep editing after a server outage | [#24323](https://github.com/developing-today/code/pull/24323) reopens the journal offline before the automatic peer route. [#24339](https://github.com/developing-today/code/pull/24339) separates transport counters from local content copies. | [#22798](https://github.com/developing-today/code/issues/22798) and [#22076](https://github.com/developing-today/code/issues/22076). Kill the process during transfer, preserve the wrong-route refusal, and measure the idle and reconnect costs on two devices. |
| 3 | Search without stale grants | [#24329](https://github.com/developing-today/code/pull/24329) exercises actual cache hits under a test account registry and policy epoch. [#24335](https://github.com/developing-today/code/pull/24335) covers parent-ingest retry. | [#20637](https://github.com/developing-today/code/issues/20637) needs a real publisher and both production callers. [#22087](https://github.com/developing-today/code/issues/22087) needs hosted evidence under ambiguous commits. Preserve the distinction between the emulated D1 registry and synthetic Turso fixtures. |
| 4 | Submit a form once, even offline | [#24286](https://github.com/developing-today/code/pull/24286) tested an update across two fixture manifests. Review [#23290](https://github.com/developing-today/code/pull/23290) for retries after a lost acknowledgement. | [#22589](https://github.com/developing-today/code/issues/22589) and [#22280](https://github.com/developing-today/code/issues/22280). Restart the browser and the host independently. Preserve the attempt while offline, reject changed payloads and verify one accepted response after reconnect. Repeat on WebKit. |
| 5 | Share equipment availability | [#24302](https://github.com/developing-today/code/pull/24302) added the private desk’s borrower-free CSV. [#24340](https://github.com/developing-today/code/pull/24340) uses the same Roc guest for a portable availability card. | [#22588](https://github.com/developing-today/code/issues/22588). Persist a checkout, race two offline holders and show a conflict before resolving. Pair a read-only NFC or typed preview from [#21845](https://github.com/developing-today/code/issues/21845) only after access checks. |
| 6 | Use a single app across screens | [#22814](https://github.com/developing-today/code/pull/22814) displays Study Cards and Checklist in one egui window. [#22791](https://github.com/developing-today/code/pull/22791) runs Study Cards in Iced. [#24296](https://github.com/developing-today/code/pull/24296) maps opt-in tilt to actions. | [#22770](https://github.com/developing-today/code/issues/22770) has a Slint branch. Review its current run before starting another. [#21844](https://github.com/developing-today/code/issues/21844) needs graph viewer wiring, permission and resume checks, then a physical phone. [#22577](https://github.com/developing-today/code/issues/22577) needs assistive device evidence. |
| 7 | Switch engines during one flight | [#22846](https://github.com/developing-today/code/pull/22846) added adaptive browser steering. [#24330](https://github.com/developing-today/code/pull/24330) compares an immediate rebuild to preparing an empty engine in the background. | [#22829](https://github.com/developing-today/code/issues/22829). Record both the worst displayed gap and time to see the new owner. Capture input-to-display on a real device. Keep sync available until the new path improves the user experience. |
| 8 | Choose a backend for the actual workload | [#22815](https://github.com/developing-today/code/pull/22815) compares steady movement. [#24325](https://github.com/developing-today/code/pull/24325) exercises changes in membership and component storage. [#24322](https://github.com/developing-today/code/pull/24322) runs WebGPU beside a CPU oracle. | [#22771](https://github.com/developing-today/code/issues/22771) and [#22772](https://github.com/developing-today/code/issues/22772). Repeat on target devices. Include query, mutation, export, rendering and recovery costs separately. Keep CPU fallback and verify each component after device loss. |
| 9 | Resume physics and policy on another host | [#23368](https://github.com/developing-today/code/pull/23368) compares Rapier and Avian under the same input. [#23972](https://github.com/developing-today/code/pull/23972) checked a typed contract. Review [#24332](https://github.com/developing-today/code/pull/24332) against the actual Roc guest. | [#22773](https://github.com/developing-today/code/issues/22773) and [#22774](https://github.com/developing-today/code/issues/22774). Compare each solver to its own replay. Refuse unsupported ownership transfers. Split cold startup, per-call latency and bounded batch costs. |
| 10 | Move from fixtures to devices | [#22620](https://github.com/developing-today/code/pull/22620) added foreground NDEF delivery. [#22761](https://github.com/developing-today/code/pull/22761) landed JSON tracing. [#2343](https://github.com/developing-today/code/issues/2343) defines the MQTT bridge. | [#21845](https://github.com/developing-today/code/issues/21845) needs a single permitted preview across native, browser and manual entry. [#22128](https://github.com/developing-today/code/issues/22128) needs real transport. [#13647](https://github.com/developing-today/code/issues/13647) needs a board for rotary validation. [#22755](https://github.com/developing-today/code/issues/22755) needs a real terminal. Record results separately in [#21853](https://github.com/developing-today/code/issues/21853). |

## Try the current implementations

- [Atlas Notes](https://github.com/developing-today/code/blob/main/pkgs/id/apps/atlas-notes/README.md#copy-and-reopen-a-passage) supports two current notes of up to 1,024 UTF-8 bytes each. Use non-sensitive practice text. Files are plaintext and local users can choose either demo account. A copied citation includes the selected words and context. Revoking access blocks reopening and cannot erase a copy.
- [The peer notebook](https://github.com/developing-today/code/blob/main/pkgs/id/crates/id-client/examples/notebook.rs) runs from `pkgs/id` with `cargo run --locked -p id-client --example notebook -- --interactive --restart-offline`. Signed references travel over Iroh. The rehearsal reopens the local journal in the same process and copies verified blob data locally.
- [Toolroom](https://github.com/developing-today/code/pull/24340) uses synthetic loans. Reloading clears the desk. The exported availability card is a snapshot, separate from the working app.
- [Semantic Desk](https://github.com/developing-today/code/blob/main/pkgs/id/examples/roc-semantic-desk/README.md) opens trusted local Wasm modules. F6 switches apps and clears pending input. Guest state lasts for this process.
- [Live flight](https://github.com/developing-today/code/blob/main/pkgs/id/examples/flock-view/README.md) and the [native window](https://github.com/developing-today/code/blob/main/pkgs/id/examples/flock-lab/README.md) share Roc steering. [Flight Bench](https://github.com/developing-today/code/blob/main/pkgs/id/examples/flock-view/gpu/README.md) replays recorded commands. Enable **Draw one tick per frame** for display timing. Compare with the [matched CPU samples](https://github.com/developing-today/code/blob/main/pkgs/id/examples/flock-lab/MATCHED.md) and [experiment guide](native-platform-experiments.md).

## December 11 census

Skip these formerly ranked issues found closed in the [follow-up search](https://github.com/developing-today/code/issues?q=is%3Aissue+closed%3A%3E%3D2026-12-11T21%3A59%3A11Z) unless reopened. Their original rows remain below for comparison.

[#21846](https://github.com/developing-today/code/issues/21846), [#21850](https://github.com/developing-today/code/issues/21850), [#22177](https://github.com/developing-today/code/issues/22177), [#22249](https://github.com/developing-today/code/issues/22249), [#22253](https://github.com/developing-today/code/issues/22253), [#22311](https://github.com/developing-today/code/issues/22311), [#22338](https://github.com/developing-today/code/issues/22338), [#22374](https://github.com/developing-today/code/issues/22374), [#22379](https://github.com/developing-today/code/issues/22379), [#22385](https://github.com/developing-today/code/issues/22385), [#22395](https://github.com/developing-today/code/issues/22395), [#22561](https://github.com/developing-today/code/issues/22561), [#22563](https://github.com/developing-today/code/issues/22563), [#22571](https://github.com/developing-today/code/issues/22571), [#22572](https://github.com/developing-today/code/issues/22572), [#22574](https://github.com/developing-today/code/issues/22574), [#22575](https://github.com/developing-today/code/issues/22575), [#22576](https://github.com/developing-today/code/issues/22576), [#22585](https://github.com/developing-today/code/issues/22585).

On December 11 at 21:59 UTC the [saved census](evidence/pickup-census-2026-12-11.json) captured **502** issues from **1009** distinct open repository issues. 464 carried at least one of the four program labels. 179 of the [previous 187](current-issue-map.md) remained open. The wider selection includes inventory links, titles, program children, earlier commitments and open prerequisites. Title matches are candidates for review. Most new rows reflect filed research, so compare the membership rules before interpreting growth as new demand.

Read the [five-year roadmap](five-year-roadmap.md) for sequencing. Check the latest comments, open PRs, dependencies and Fleet lease before taking a row. Assignment signals can lag. No rank changes an owner or authorizes a second writer. The query spanned 14 pages while the repository grew from 1,008 to 1,009 open issues. It excludes dependencies mentioned only in prose unless independently matched.

Within each group, urgent high-priority bug labels come first. Then follow the product sequence in the JSON, other high priorities, normal or unlabeled work and low priorities. Ties preserve earlier rank and then issue number. A native blocker takes precedence over a hold, a tracker, then an assignment signal. Work on the linked prerequisite first. The JSON preserves overlapping labels and assignees.

## Candidate for claim check

397 issues.

| Rank | Issue | Work | Open prerequisites |
| ---: | --- | --- | --- |
| 1 | [#22561](https://github.com/developing-today/code/issues/22561) | id(uri): percent-encoded query keys bypass the capability guard | — |
| 2 | [#21054](https://github.com/developing-today/code/issues/21054) | Land or close the 75-PR spec-gen `test(...)` draft pile with landing verification | — |
| 3 | [#20788](https://github.com/developing-today/code/issues/20788) | Research-inventory triage into issue-ready packets | — |
| 4 | [#21467](https://github.com/developing-today/code/issues/21467) | id(conformance): 6-suite Platform Conformance Test Kit (id-platform-conformance) and id world test-matrix app shortfall runner | — |
| 5 | [#21850](https://github.com/developing-today/code/issues/21850) | id(book): derive the current packaged app roster from manifests and attach surface proof (IDEA-0667) | — |
| 6 | [#21887](https://github.com/developing-today/code/issues/21887) | id(atlas-notes): open a reader’s own notebook through a real ID session on web and terminal | — |
| 7 | [#22571](https://github.com/developing-today/code/issues/22571) | Atlas Notes: export an exact authorized note revision with portable provenance from web and terminal | — |
| 8 | [#22576](https://github.com/developing-today/code/issues/22576) | feat(id): make Atlas Notes searchable and openable in HTML-only browsers | — |
| 9 | [#22575](https://github.com/developing-today/code/issues/22575) | id-tui-shell: deliver hardware arrow keys and Ctrl-G through the real terminal input adapter | — |
| 10 | [#22574](https://github.com/developing-today/code/issues/22574) | id-apps: find cross-time-zone meeting slots and export the same event from web or terminal | — |
| 11 | [#22572](https://github.com/developing-today/code/issues/22572) | id(apps): review and exchange local-first study cards across web and terminal | — |
| 12 | [#22586](https://github.com/developing-today/code/issues/22586) | Atlas Notes: resolve a portable quotation against one authorized source revision | — |
| 13 | [#21464](https://github.com/developing-today/code/issues/21464) | id(caps): honest platform specialization declarations (id.specialization-manifest.v1) and 4-transport pre-connect API | — |
| 14 | [#21537](https://github.com/developing-today/code/issues/21537) | id(render): design and implement semantic/2 cross-platform component kinds (12 portable components + 7-platform degradation) | — |
| 15 | [#21984](https://github.com/developing-today/code/issues/21984) | feat(id): generate typed Roc CapReq/CapResult capability modules from PROVIDER_REGISTRY in platform composer | — |
| 16 | [#22332](https://github.com/developing-today/code/issues/22332) | id: six-app transcript suite (33 transitions) (IDEA-0275) | — |
| 17 | [#22360](https://github.com/developing-today/code/issues/22360) | id: gecko and WebKit engine evidence (IDEA-0303) | — |
| 18 | [#22593](https://github.com/developing-today/code/issues/22593) | id(shell): preserve an unfinished task across fold, resize, split view and surface change | — |
| 19 | [#22577](https://github.com/developing-today/code/issues/22577) | id(accessibility): prove one app workflow with OS switch scanning and a refreshable braille display | — |
| 20 | [#21844](https://github.com/developing-today/code/issues/21844) | id(input): tilt-to-navigate across Android and web with an optional gyroscope provider (IDEA-0660) | — |
| 21 | [#22595](https://github.com/developing-today/code/issues/22595) | id(interop): open a typed selection in a second app with a reversible handoff | — |
| 22 | [#22589](https://github.com/developing-today/code/issues/22589) | id(apps): collect offline field forms and reconcile interrupted submissions | — |
| 23 | [#22588](https://github.com/developing-today/code/issues/22588) | id(apps): lend and return shared equipment by typed code, QR or NFC | — |
| 24 | [#22590](https://github.com/developing-today/code/issues/22590) | id(apps): organize permitted references into a portable reading shelf with collections and tags | — |
| 25 | [#22591](https://github.com/developing-today/code/issues/22591) | id(apps): triage scanned paperwork through a local inbox with reversible filing | — |
| 26 | [#22592](https://github.com/developing-today/code/issues/22592) | id(apps): show next departures offline from a bounded GTFS schedule | — |
| 27 | [#22076](https://github.com/developing-today/code/issues/22076) | id: peer/hosted equivalence fixture (IDEA-0021) | — |
| 28 | [#22104](https://github.com/developing-today/code/issues/22104) | id: hosted edition: Cloudflare Workers equivalence (IDEA-0052) | — |
| 29 | [#22087](https://github.com/developing-today/code/issues/22087) | id: port ingest semantics onto the Turso row layer as an EventStoreBackend (IDEA-0030) | — |
| 30 | [#22144](https://github.com/developing-today/code/issues/22144) | id: cloudflare Workers rendezvous/relay component with self-host parity (IDEA-0090) | — |
| 31 | [#22280](https://github.com/developing-today/code/issues/22280) | id: service-worker offline and local-first web apps (IDEA-0213) | — |
| 32 | [#22296](https://github.com/developing-today/code/issues/22296) | id: full-fidelity knowledge interchange and export (IDEA-0234) | — |
| 33 | [#21853](https://github.com/developing-today/code/issues/21853) | id(caps): expose measured ECS workload classes through signed platform preflight (IDEA-0528) | — |
| 34 | [#22596](https://github.com/developing-today/code/issues/22596) | id(presenters): reopen one permitted checklist item from a Wear OS tile or watchOS complication | — |
| 35 | [#22594](https://github.com/developing-today/code/issues/22594) | id(presenters): navigate a shared TV and private companion with D-pad only | — |
| 36 | [#22177](https://github.com/developing-today/code/issues/22177) | id: bagIt export wrapper test (IDEA-0118) | — |
| 37 | [#22035](https://github.com/developing-today/code/issues/22035) | feat(id): streaming IDBUNDLE/2 binary archive format, online whole-node id backup/restore CLI, redb compaction, and stale lock/FD hygiene | — |
| 38 | [#22585](https://github.com/developing-today/code/issues/22585) | id(preservation): record what survives a format migration and expose significant-property differences | — |
| 39 | [#22041](https://github.com/developing-today/code/issues/22041) | feat(id): five-stage deprecation lifecycle (RFC 9745/8594), 5-year archival compat shims, and automated standing reflection gate | — |
| 40 | [#22587](https://github.com/developing-today/code/issues/22587) | id(preservation): recover one archived app on a clean offline host using its rights-cleared dependencies | — |
| 41 | [#21460](https://github.com/developing-today/code/issues/21460) | feat(graph): GraphSub v1 live subscriptions with causal watermarks, credit backpressure, and capability-cohort coalesced fan-out | — |
| 42 | [#21470](https://github.com/developing-today/code/issues/21470) | id: design & implement unified Jini-style distributed leasing (id-lease) across capabilities, grants, sessions, and namespaces | — |
| 43 | [#21498](https://github.com/developing-today/code/issues/21498) | feat(id-caps): operator-chosen \[storage.needs\], isolated fs.scoped (cap-std/openat2), fs.host.explicit, and compound FS+HTTP disclosure | — |
| 44 | [#21508](https://github.com/developing-today/code/issues/21508) | feat(id-store): generalized petnames, multi-upstream namespace resolver chains, Jini-leased bindings, UTS #39 confusables, and anti-hijack diffing | — |
| 45 | [#21519](https://github.com/developing-today/code/issues/21519) | feat(graph): wire GraphQueryIR onto GraphIndex with authority-bound KeysetCursorV2 and retraction table | — |
| 46 | [#21527](https://github.com/developing-today/code/issues/21527) | feat(caps): unify IdCapChain v2 and id-willow/v1 profile (Meadowcap 3D areas + delegation.rs + 4-layer distributed revocation) | — |
| 47 | [#21548](https://github.com/developing-today/code/issues/21548) | feat(sync,worlds): canonical wire-invariant envelope (ID-ENV/1) over #5808 postcard schema with signed asymmetric reply_route | — |
| 48 | [#21455](https://github.com/developing-today/code/issues/21455) | feat(id-apps): Starter Conformance Library Slice 3 — Hidden-Information Card & Deduction Games (Poker, Hearts, Spades, Bridge, Hanabi, Codenames, Solitaire, Battleship, Liar's Dice) | — |
| 49 | [#3125](https://github.com/developing-today/code/issues/3125) | atlas: provenance registry (chunk occurrences), content-addressed extracts, multi-DB vector resolution | — |
| 50 | [#21983](https://github.com/developing-today/code/issues/21983) | feat(id): platform-enforced Asset Slot Contract and 3-scope visibility rules (local-only, opt-in-peers, world-broadcast) | — |
| 51 | [#21985](https://github.com/developing-today/code/issues/21985) | feat(id): add Plaza ABI v2 per-viewer projections (view_for, layout_for, records_for) and opaque Secret(a) | — |
| 52 | [#21986](https://github.com/developing-today/code/issues/21986) | feat(id): pure Roc graph-query, live-subscription, and linked-list journal SDK (id-graph, id-journal) + schema codegen | — |
| 53 | [#21990](https://github.com/developing-today/code/issues/21990) | feat(id): upgrade Roc toolchain pin to 0.1.0 and activate plaza_abi_version negotiation + binary ABI v2 | — |
| 54 | [#22003](https://github.com/developing-today/code/issues/22003) | perf(id-worlds): waiter-coalescing zero-loss group commit and O(1)-memory streaming journal compaction | — |
| 55 | [#22004](https://github.com/developing-today/code/issues/22004) | perf(id-worlds): add isolated RuntimeProfile::PooledHubV1 engine pool (PoolingAllocationConfig, memory_init_cow=true, turn hibernation) | — |
| 56 | [#22017](https://github.com/developing-today/code/issues/22017) | feat(id): packaged ticket-based friend hosting flow (id share / id join + QR + dumb-relay fallback) | — |
| 57 | [#22045](https://github.com/developing-today/code/issues/22045) | id: capability model: requested vs discovered-used sets (IDEA-0001) | — |
| 58 | [#22046](https://github.com/developing-today/code/issues/22046) | id: iD core v1: app model and minimum capabilities (IDEA-0002) | — |
| 59 | [#22047](https://github.com/developing-today/code/issues/22047) | id: sQL/PGQ graph query as a capability boundary (IDEA-0003) | — |
| 60 | [#22048](https://github.com/developing-today/code/issues/22048) | id: the provider registry and declaration lifecycle (IDEA-0004) | — |
| 61 | [#22049](https://github.com/developing-today/code/issues/22049) | id: accept-all ingest with writer-set views as the trust model (IDEA-0005) | — |
| 62 | [#22059](https://github.com/developing-today/code/issues/22059) | id: writer sets v2: view-as-object and set algebra (IDEA-0008) | — |
| 63 | [#22060](https://github.com/developing-today/code/issues/22060) | id: namespace resolution contract (IDEA-0009) | — |
| 64 | [#22064](https://github.com/developing-today/code/issues/22064) | id: pin the guest/library profile (#5955) (IDEA-0010) | — |
| 65 | [#22070](https://github.com/developing-today/code/issues/22070) | id: store port boundaries: separate ports per store kind, no flattening (IDEA-0014) | — |
| 66 | [#22075](https://github.com/developing-today/code/issues/22075) | id: residency framework: declarations, evidence, enforcement (IDEA-0020) | — |
| 67 | [#21552](https://github.com/developing-today/code/issues/21552) | feat(id-apps): Starter Conformance Library Slice 2 — Personal iCalendar & Shared CRDT Free/Busy Calendar Family | — |
| 68 | [#21857](https://github.com/developing-today/code/issues/21857) | id: localize one portable checklist across web and terminal with a versioned community overlay (IDEA-0641) | — |
| 69 | [#18632](https://github.com/developing-today/code/issues/18632) | bench(atlas/A6): search latency at fixed recall — monolith vs service fan-out vs D1 | — |
| 70 | [#21535](https://github.com/developing-today/code/issues/21535) | id(render): reconcile #5849 vocabulary.rs with runtime semantic/1 kinds and complete 10 fallthrough lowerers | — |
| 71 | [#21539](https://github.com/developing-today/code/issues/21539) | id(caps): implement Capability-Requirement Expression Language (id-cap-expr/1) and RocCap runtime probe ABI | — |
| 72 | [#20637](https://github.com/developing-today/code/issues/20637) | atlas-search: thread tenant and policy epoch from REST and MCP callers into the bounded cache | — |
| 73 | [#6276](https://github.com/developing-today/code/issues/6276) | id(phase-14): Hosted worlds & always-on hosting — core topic (research + design) | — |
| 74 | [#2294](https://github.com/developing-today/code/issues/2294) | id: build: grant service — pending-transfer grants (register/vest/void) with control-plane grant records | — |
| 75 | [#5523](https://github.com/developing-today/code/issues/5523) | id: implement Jurisdiction-aware per-user hosted stores (design #2283) | — |
| 76 | [#5685](https://github.com/developing-today/code/issues/5685) | design(id): DoS suite & performance benchmark programme — adversarial CI coverage and per-interface regression gates | — |
| 77 | [#5964](https://github.com/developing-today/code/issues/5964) | id: design: dynamic user functions — server-compiled DLLs, hot-swap into running worlds without world recompile | — |
| 78 | [#6513](https://github.com/developing-today/code/issues/6513) | id: implement Notion importer per #6436 design | — |
| 79 | [#9092](https://github.com/developing-today/code/issues/9092) | impl(atlas-search): search v1 — build-out, Workers fan-out, shard benchmarks, cache policy, second embedder | — |
| 80 | [#10697](https://github.com/developing-today/code/issues/10697) | id(phase-14): hosted worlds v1 P5 — basement-cluster deployment pack | — |
| 81 | [#13411](https://github.com/developing-today/code/issues/13411) | SSO (#9077): GitHub federated login | — |
| 82 | [#13794](https://github.com/developing-today/code/issues/13794) | SAML S2 — conformance: SAMLtest.id validation for the minimal IdP | — |
| 83 | [#14862](https://github.com/developing-today/code/issues/14862) | id-world: Rock checkers and chess with weak AI and id-network multiplayer | — |
| 84 | [#18843](https://github.com/developing-today/code/issues/18843) | id: pre-join world facts surface (IDEA-0479) | — |
| 85 | [#18847](https://github.com/developing-today/code/issues/18847) | id: the six-cliff load-test programme (IDEA-0516) | — |
| 86 | [#19744](https://github.com/developing-today/code/issues/19744) | id: restore routine signed world-surface Chromium and NixOS VM coverage | — |
| 87 | [#20312](https://github.com/developing-today/code/issues/20312) | Android client slice 5 follow-up: relay pan/fling as scroll | — |
| 88 | [#20789](https://github.com/developing-today/code/issues/20789) | Malformed-input corpora for the ID admission gate | — |
| 89 | [#20792](https://github.com/developing-today/code/issues/20792) | ID docs-versus-code drift audit | — |
| 90 | [#20793](https://github.com/developing-today/code/issues/20793) | Spec-derived test tables for deterministic ID components | — |
| 91 | [#21451](https://github.com/developing-today/code/issues/21451) | feat(graph,web): optional feature-gated id-graphql read/subscription server adapter with capability filtering, AST DoS caps, and pure-Roc client | — |
| 92 | [#21453](https://github.com/developing-today/code/issues/21453) | id-worlds: specify and implement ID-PCAP-v1 Phase Capture and Offline Replay Verifier for L6 Gatherer Pipelines | — |
| 93 | [#21458](https://github.com/developing-today/code/issues/21458) | feat(id-apps): new graph-manipulating app kinds (Live Dashboard, External Creator, Namespace Curator, External Bridge, L6 Tournament Gatherer) | — |
| 94 | [#21477](https://github.com/developing-today/code/issues/21477) | id: add KeyKOS Discreet Factory pre-flight verifier and transitive Sense-Key read-only capability attenuation | — |
| 95 | [#21479](https://github.com/developing-today/code/issues/21479) | id: implement E-style Membrane transitive revocation across embedded sub-worlds and capability bridges | — |
| 96 | [#21481](https://github.com/developing-today/code/issues/21481) | id: define VRChat-style static Performance Rank ceilings and petname-trust-tiered client safety shields | — |
| 97 | [#21488](https://github.com/developing-today/code/issues/21488) | id: design declarative PennMUSH-style boolean admission locks (@lock) and granular @power scopes | — |
| 98 | [#21495](https://github.com/developing-today/code/issues/21495) | id: implement #6015 land/parcel capability domains and LambdaMOO/Habitat world-constitution governance template | — |
| 99 | [#21500](https://github.com/developing-today/code/issues/21500) | feat(id-graph-blas): prototype optional capability-masked GraphAcceleratorPort over Apache-2.0 SuiteSparse:GraphBLAS + LAGraph | — |
| 100 | [#21503](https://github.com/developing-today/code/issues/21503) | feat(id-worlds): add flat-file high-frequency capture to graph-journal batch-ingest bridge | — |
| 101 | [#21506](https://github.com/developing-today/code/issues/21506) | feat(id-store): define generic graph BlobObject (id.blob/v1) with typed lineage links and unified Bao/GC wiring | — |
| 102 | [#21512](https://github.com/developing-today/code/issues/21512) | feat(id-store): implement tiered Parquet + Iceberg cold-history compactor and S3/R2 SQLite Litestream/HTTP-VFS adapters | — |
| 103 | [#21521](https://github.com/developing-today/code/issues/21521) | feat(graph): external typed object/entity/link creation pipeline with open versioned schema registry and AppendAdmission | — |
| 104 | [#21524](https://github.com/developing-today/code/issues/21524) | feat(graph): add bounded stratified Datalog rule surface over GraphQueryIR | — |
| 105 | [#21531](https://github.com/developing-today/code/issues/21531) | feat(sync): implement WGPS Confidential Sync (PIO + 3D-RBSR) on /id-sync/1 and CapTP promise-pipelining stream (/id-captp/1) | — |
| 106 | [#21533](https://github.com/developing-today/code/issues/21533) | feat(web,sync): sender-constrained REST/WS capability gateway (RFC 9421/DPoP), ActivityPub bridge, and plain-web fragment-to-DPoP gateway | — |
| 107 | [#21541](https://github.com/developing-today/code/issues/21541) | id(tui): Kitty graphics fast-path extensions (POSIX SHM t=s, dirty-rect a=f/a=c, sync output ?2026, keyboard CSI &gt; 3 u) and id-companion/1 two-process protocol | — |
| 108 | [#21542](https://github.com/developing-today/code/issues/21542) | id(worlds): two-plane ECS execution, hybrid spatial+graph interest management, zone/instance handoff, and multi-bot scale harness | — |
| 109 | [#21543](https://github.com/developing-today/code/issues/21543) | feat(web): support credentialed remote access on /v1/runs and /v1/sessions/* | — |
| 110 | [#21544](https://github.com/developing-today/code/issues/21544) | feat(web): standardize /api/* and /v1/* REST contracts beyond world routes (RFC 9457 errors, cursor pagination, Idempotency-Key) | — |
| 111 | [#21547](https://github.com/developing-today/code/issues/21547) | feat(caps,worlds): implement outbound ws.connect world capability and net.connect executor | — |
| 112 | [#21549](https://github.com/developing-today/code/issues/21549) | feat(cli,caps): additive \[platforms.transport\] suitability declarations in app.toml and pre-flight upgrade advisories | — |
| 113 | [#21550](https://github.com/developing-today/code/issues/21550) | feat(id): define id.label/1 moderation labeler protocol and composable Level 4 Roc moderation apps (queues, mute lists, appeals) | — |
| 114 | [#21553](https://github.com/developing-today/code/issues/21553) | feat(id-apps): Starter Conformance Library Slice 4 — Board, Dice & Real-Time Multiplayer Arcade Gap Games | — |
| 115 | [#21732](https://github.com/developing-today/code/issues/21732) | id: implement compound-part lifecycle design (#21484 slices) | — |
| 116 | [#21988](https://github.com/developing-today/code/issues/21988) | feat(id): typed declarative semantic UI, layout, and asset-slot DSL (id-ui v2 replacing stringly-typed Ui.roc) | — |
| 117 | [#21989](https://github.com/developing-today/code/issues/21989) | feat(id): pure Roc deterministic simulation SDK (id-sim-sdk: BitBoard, DenseGrid, SparseSet ECS, fixed-point math) | — |
| 118 | [#21992](https://github.com/developing-today/code/issues/21992) | id-caps: implement 6-level PurityLevel lattice, 58-provider level map, and Dual-Vector World Purity Contract | — |
| 119 | [#21993](https://github.com/developing-today/code/issues/21993) | id-worlds: add isolated DeterminismProfile::StrictV1 engine pool (NaN canonicalization, deterministic SIMD, memory_init_cow=false) in sandbox.rs | — |
| 120 | [#21997](https://github.com/developing-today/code/issues/21997) | id-worlds: implement RuntimeMemoCache (L1-L6 content-ID memoization) with zero-trust verification and singleflight | — |
| 121 | [#21999](https://github.com/developing-today/code/issues/21999) | id-caps / id-cli: declare L5 fetch_allow policy, L2 pinned dep.read closure, and purity_level manifest gate | — |
| 122 | [#22001](https://github.com/developing-today/code/issues/22001) | id-worlds: implement L3 JournalPure nondeterminism capture interceptor and periodic signed checkpoint memoization | — |
| 123 | [#22002](https://github.com/developing-today/code/issues/22002) | benches(id): add world_bench benchmarks for StrictV1 NaN determinism, L1-L6 memoization, and ID-PCAP-v1 | — |
| 124 | [#22006](https://github.com/developing-today/code/issues/22006) | feat(id-sync): thundering-herd-proof namespace resolution (signed snapshots, jittered leases, negative LRU, offline petnames) | — |
| 125 | [#22021](https://github.com/developing-today/code/issues/22021) | feat(id): implement content-addressed bidirectional schema lens runtime (Cambria lineage) | — |
| 126 | [#22023](https://github.com/developing-today/code/issues/22023) | feat(id): add throttled background expand-contract migration runner for multi-TB hubs | — |
| 127 | [#22025](https://github.com/developing-today/code/issues/22025) | feat(id): add KERI pre-rotation commitments, threshold archive-KEK recovery, and guided key-backup/recovery drills | — |
| 128 | [#22027](https://github.com/developing-today/code/issues/22027) | feat(id): replace static AccountQuotas with 6-vector attenuatable, leasable QuotaCap tokens | — |
| 129 | [#22028](https://github.com/developing-today/code/issues/22028) | fix(id-render): remediate WCAG 2.2 AA, UAX #9 BiDi isolation/Trojan-Source, and UAX #29/#11 cell widths | — |
| 130 | [#22030](https://github.com/developing-today/code/issues/22030) | feat(id): support community localization overlays (l10n.bundle/1, Fluent FTL / MF2) as Track B blobs | — |
| 131 | [#22031](https://github.com/developing-today/code/issues/22031) | feat(id): add declarative audio, music, spatial sound, and speech primitives to Ui.roc and id-render | — |
| 132 | [#22032](https://github.com/developing-today/code/issues/22032) | feat(id): implement media.manifest/1 chunked ABR streaming over Bao-tree and CMAF/fMP4 | — |
| 133 | [#22034](https://github.com/developing-today/code/issues/22034) | feat(id): add low-latency QUIC Opus / MoQ live voice transport with mesh-to-SFU scaling | — |
| 134 | [#22039](https://github.com/developing-today/code/issues/22039) | feat(id): upgrade OwnerReport to v2 with pre-flight shortfalls, specialization mix, cost attribution, and PPM privacy | — |
| 135 | [#22078](https://github.com/developing-today/code/issues/22078) | id: first provider family: kv, blob, http.fetch, notify (IDEA-0022) | — |
| 136 | [#22079](https://github.com/developing-today/code/issues/22079) | id: long-term path to decentralised capabilities (OCapN/keyhive direction) (IDEA-0023) | — |
| 137 | [#22081](https://github.com/developing-today/code/issues/22081) | id: speech capabilities family (IDEA-0024) | — |
| 138 | [#22082](https://github.com/developing-today/code/issues/22082) | id: id-client later slices: hosting, remote drive, recovery, phone surfaces, push, presence (IDEA-0026) | — |
| 139 | [#22085](https://github.com/developing-today/code/issues/22085) | id: iD apps on one graph: the unifying epic (IDEA-0029) | — |
| 140 | [#22088](https://github.com/developing-today/code/issues/22088) | id: roc-defined multiplayer worlds (IDEA-0031) | — |
| 141 | [#22089](https://github.com/developing-today/code/issues/22089) | id: staged store decomposition: Redis hot store to system of record (IDEA-0032) | — |
| 142 | [#22090](https://github.com/developing-today/code/issues/22090) | id: adapter certification fixture pack (#5814 §7) (IDEA-0033) | — |
| 143 | [#22091](https://github.com/developing-today/code/issues/22091) | id: hot-world sharding escalation ladder (IDEA-0034) | — |
| 144 | [#22092](https://github.com/developing-today/code/issues/22092) | id: scale programme: measured limits at 10x and 100x (IDEA-0035) | — |
| 145 | [#22093](https://github.com/developing-today/code/issues/22093) | id: discovery, registry and federation v1 completion (IDEA-0040) | — |
| 146 | [#22094](https://github.com/developing-today/code/issues/22094) | id: hosted worlds v1 and discovery, then agents in worlds (IDEA-0041) | — |
| 147 | [#22095](https://github.com/developing-today/code/issues/22095) | id: iD/Atlas extensible primitives, federation and namespaces (IDEA-0042) | — |
| 148 | [#22096](https://github.com/developing-today/code/issues/22096) | id: program ecosystem ladder v1: share and fork (IDEA-0043) | — |
| 149 | [#22097](https://github.com/developing-today/code/issues/22097) | id: currencies v1: graph-native and ledger-anchored bindings (IDEA-0044) | — |
| 150 | [#22099](https://github.com/developing-today/code/issues/22099) | id: market and escrow contract with offer safety (IDEA-0045) | — |
| 151 | [#22100](https://github.com/developing-today/code/issues/22100) | id: metered fuel budget lifecycle (IDEA-0046) | — |
| 152 | [#22101](https://github.com/developing-today/code/issues/22101) | id: product lines held behind named triggers (IDEA-0047) | — |
| 153 | [#22102](https://github.com/developing-today/code/issues/22102) | id: program ecosystem v2/v3: gallery, updates, public gallery (IDEA-0049) | — |
| 154 | [#22103](https://github.com/developing-today/code/issues/22103) | id: jurisdiction fenced migration and resumable transfer (IDEA-0050) | — |
| 155 | [#22105](https://github.com/developing-today/code/issues/22105) | id: group encryption and authorization, long term (TODO.md) (IDEA-0054) | — |
| 156 | [#22106](https://github.com/developing-today/code/issues/22106) | id: the #5685 programme as a tiered CI system (IDEA-0055) | — |
| 157 | [#22563](https://github.com/developing-today/code/issues/22563) | id(import-notion): bare-CR CSV rows merge silently | — |
| 158 | [#6279](https://github.com/developing-today/code/issues/6279) | id(phase-14): More shells (mobile, native, hardware) — core topic (research + design) | — |
| 159 | [#6281](https://github.com/developing-today/code/issues/6281) | id(phase-14): Scale & performance hardening — core topic (research + design) | — |
| 160 | [#6285](https://github.com/developing-today/code/issues/6285) | id(phase-14): Hosted worlds & always-on hosting — v3 — outline: many nodes | — |
| 161 | [#10175](https://github.com/developing-today/code/issues/10175) | Add Postgres capability profile without core changes | — |
| 162 | [#10185](https://github.com/developing-today/code/issues/10185) | Evidence-based ratings and explicit way reputation affects prioritization/class changes | — |
| 163 | [#20411](https://github.com/developing-today/code/issues/20411) | impl(id): shared native setup and generation-1 RecoverySet API for firmware provisioning | — |
| 164 | [#20629](https://github.com/developing-today/code/issues/20629) | id(phase-14): hosted worlds v3 R3 — hosted worlds joining multi-node sessions (F12.11) | — |
| 165 | [#21492](https://github.com/developing-today/code/issues/21492) | id: add PARC Smalltalk/Masterscope live read-only inspector and Inform/Glk gestalt semantic I/O + Quetzal snapshot profile | — |
| 166 | [#22107](https://github.com/developing-today/code/issues/22107) | id: attenuated capabilities: delegation only narrows (IDEA-0056) | — |
| 167 | [#22108](https://github.com/developing-today/code/issues/22108) | id: bounded offline delegation exposure interval (IDEA-0057) | — |
| 168 | [#22110](https://github.com/developing-today/code/issues/22110) | id: capability-certification exception policy (IDEA-0059) | — |
| 169 | [#22115](https://github.com/developing-today/code/issues/22115) | id: capability-style friend and document authorization (keyhive/p2panda research) (IDEA-0063) | — |
| 170 | [#22116](https://github.com/developing-today/code/issues/22116) | id: capTP bridge spike as a watched candidate (IDEA-0064) | — |
| 171 | [#22117](https://github.com/developing-today/code/issues/22117) | id: catalogue regeneration discipline (IDEA-0065) | — |
| 172 | [#22118](https://github.com/developing-today/code/issues/22118) | id: client-side capability providers under a ceiling model (IDEA-0066) | — |
| 173 | [#22119](https://github.com/developing-today/code/issues/22119) | id: diagnostic envelope with field allowlist (IDEA-0067) | — |
| 174 | [#22121](https://github.com/developing-today/code/issues/22121) | id: generated provider-registry crosswalk (IDEA-0069) | — |
| 175 | [#22122](https://github.com/developing-today/code/issues/22122) | id: group-commit batching for the durable-append ceiling (IDEA-0070) | — |
| 176 | [#22124](https://github.com/developing-today/code/issues/22124) | id: hostable-by-anyone portable import (IDEA-0071) | — |
| 177 | [#22125](https://github.com/developing-today/code/issues/22125) | id: keep reference and research in sync on publish (IDEA-0072) | — |
| 178 | [#22126](https://github.com/developing-today/code/issues/22126) | id: knowledge-layer sharing and permissions (IDEA-0073) | — |
| 179 | [#22127](https://github.com/developing-today/code/issues/22127) | id: location capabilities with per-use consent (IDEA-0074) | — |
| 180 | [#22128](https://github.com/developing-today/code/issues/22128) | id: mQTT device bridge id.device.v1 (IDEA-0075) | — |
| 181 | [#22129](https://github.com/developing-today/code/issues/22129) | id: plain audio-out provider in the capability catalog (IDEA-0076) | — |
| 182 | [#22130](https://github.com/developing-today/code/issues/22130) | id: presentation capability tiers with in-band terminal detection (IDEA-0077) | — |
| 183 | [#22131](https://github.com/developing-today/code/issues/22131) | id: program update apply act and signed bundle metadata (IDEA-0078) | — |
| 184 | [#22132](https://github.com/developing-today/code/issues/22132) | id: provider discovery and negotiation protocol (IDEA-0079) | — |
| 185 | [#22133](https://github.com/developing-today/code/issues/22133) | id: shared world-terminal module for the SSH and iroh adapters (IDEA-0082) | — |
| 186 | [#22135](https://github.com/developing-today/code/issues/22135) | id: web UI 1:1 capability parity with the CLI, plus web REPL (TODO.md) (IDEA-0083) | — |
| 187 | [#22136](https://github.com/developing-today/code/issues/22136) | id: world capability ceilings with operator CLI controls (IDEA-0084) | — |
| 188 | [#22137](https://github.com/developing-today/code/issues/22137) | id: world function host: crash recovery, draining, per-function budgets, persistence (IDEA-0085) | — |
| 189 | [#22139](https://github.com/developing-today/code/issues/22139) | id: world isolation modes and named cross-world writes (IDEA-0086) | — |
| 190 | [#22141](https://github.com/developing-today/code/issues/22141) | id: android physical-device acceptance (IDEA-0087) | — |
| 191 | [#22142](https://github.com/developing-today/code/issues/22142) | id: attachment dispatch: live verb dispatch, declared migrations, registry persistence (IDEA-0088) | — |
| 192 | [#22143](https://github.com/developing-today/code/issues/22143) | id: bridge semantics between hosted (HTTPS/WS) edition and native iroh nodes (IDEA-0089) | — |
| 193 | [#22146](https://github.com/developing-today/code/issues/22146) | id: comms abuse controls: blocks, rate limits, per-counterparty budgets (IDEA-0091) | — |
| 194 | [#22147](https://github.com/developing-today/code/issues/22147) | id: compile service for world modules (IDEA-0092) | — |
| 195 | [#22148](https://github.com/developing-today/code/issues/22148) | id: define the searchable corpus (IDEA-0093) | — |
| 196 | [#22149](https://github.com/developing-today/code/issues/22149) | id: end-to-end board-post proof (IDEA-0094) | — |
| 197 | [#22150](https://github.com/developing-today/code/issues/22150) | id: grant service later phases: post/void resolution sweep and revocation enforcement (IDEA-0095) | — |
| 198 | [#22151](https://github.com/developing-today/code/issues/22151) | id: group join: implement admission behind the stub (IDEA-0096) | — |
| 199 | [#22152](https://github.com/developing-today/code/issues/22152) | id: guest-burn admission and per-account quotas (IDEA-0097) | — |
| 200 | [#22153](https://github.com/developing-today/code/issues/22153) | id: hosted agent services and the listing registry (IDEA-0099) | — |
| 201 | [#22154](https://github.com/developing-today/code/issues/22154) | id: iD boards v1: signed boards, portable themes, playable posts (IDEA-0100) | — |
| 202 | [#22155](https://github.com/developing-today/code/issues/22155) | id: iD boards: a modern phpBB on ID identity (IDEA-0101) | — |
| 203 | [#22156](https://github.com/developing-today/code/issues/22156) | id: least-authority denial and revocation proof (IDEA-0102) | — |
| 204 | [#22157](https://github.com/developing-today/code/issues/22157) | id: local authority decision record (IDEA-0103) | — |
| 205 | [#22159](https://github.com/developing-today/code/issues/22159) | id: migrate production callers onto the signed-envelope admission pipeline (IDEA-0104) | — |
| 206 | [#22160](https://github.com/developing-today/code/issues/22160) | id: module trust: admin trust list and install-time signature check (IDEA-0105) | — |
| 207 | [#22162](https://github.com/developing-today/code/issues/22162) | id: native Roc tier with seccomp allowlist (IDEA-0106) | — |
| 208 | [#22163](https://github.com/developing-today/code/issues/22163) | id: peer trust classes for federation (IDEA-0107) | — |
| 209 | [#22165](https://github.com/developing-today/code/issues/22165) | id: permission broadening and revocation oracle (IDEA-0108) | — |
| 210 | [#22166](https://github.com/developing-today/code/issues/22166) | id: permission UX: pre-connect disclosure, grant modes and memory (IDEA-0109) | — |
| 211 | [#22167](https://github.com/developing-today/code/issues/22167) | id: replica phase 5 remainder: operator fetch CLI and resilience exercises (IDEA-0111) | — |
| 212 | [#22168](https://github.com/developing-today/code/issues/22168) | id: replication metadata entitlement per peer class (IDEA-0112) | — |
| 213 | [#22169](https://github.com/developing-today/code/issues/22169) | id: shared threat-list feeds: versioned, signed, subscribable, locally overridable (IDEA-0113) | — |
| 214 | [#22171](https://github.com/developing-today/code/issues/22171) | id: source-only world installs with dual provenance (IDEA-0114) | — |
| 215 | [#22172](https://github.com/developing-today/code/issues/22172) | id: transactional app upgrade and post-commit downgrade (IDEA-0115) | — |
| 216 | [#22173](https://github.com/developing-today/code/issues/22173) | id: waiting-pool total cap against Sybil floods (IDEA-0116) | — |
| 217 | [#22175](https://github.com/developing-today/code/issues/22175) | id: writer-set objects as signed event kinds with view projection (IDEA-0117) | — |
| 218 | [#22178](https://github.com/developing-today/code/issues/22178) | id: chat rejoin across hosts (IDEA-0119) | — |
| 219 | [#22179](https://github.com/developing-today/code/issues/22179) | id: cONIKS-style head consistency for recovered identities (IDEA-0120) | — |
| 220 | [#22180](https://github.com/developing-today/code/issues/22180) | id: crate split of pkgs/id into a facade plus single-port crates (IDEA-0121) | — |
| 221 | [#22183](https://github.com/developing-today/code/issues/22183) | id: directory replication between servers (IDEA-0122) | — |
| 222 | [#22187](https://github.com/developing-today/code/issues/22187) | id: directory session persistence in the journal (IDEA-0123) | — |
| 223 | [#22189](https://github.com/developing-today/code/issues/22189) | id: directory sync via signed friend envelopes (IDEA-0124) | — |
| 224 | [#22190](https://github.com/developing-today/code/issues/22190) | id: fork recovery by removal and re-enrolment under a new device key (IDEA-0126) | — |
| 225 | [#22191](https://github.com/developing-today/code/issues/22191) | id: four-signal operational monitoring (IDEA-0127) | — |
| 226 | [#22192](https://github.com/developing-today/code/issues/22192) | id: hosted provisioning with SSO-to-ID binding and delayed rebind (IDEA-0128) | — |
| 227 | [#22193](https://github.com/developing-today/code/issues/22193) | id: iD chat v1 (IDEA-0129) | — |
| 228 | [#22194](https://github.com/developing-today/code/issues/22194) | id: iD recovery codes (custody variant c) (IDEA-0130) | — |
| 229 | [#22195](https://github.com/developing-today/code/issues/22195) | id: journaled region-seam handoff for worlds (IDEA-0131) | — |
| 230 | [#22196](https://github.com/developing-today/code/issues/22196) | id: key custody variants and guardian social recovery (IDEA-0132) | — |
| 231 | [#22197](https://github.com/developing-today/code/issues/22197) | id: key recovery for hosted users when the SSO account is lost (IDEA-0133) | — |
| 232 | [#22198](https://github.com/developing-today/code/issues/22198) | id: local passphrase-wrapped identity key envelope (IDEA-0135) | — |
| 233 | [#22200](https://github.com/developing-today/code/issues/22200) | id: missing inventories as separate ledgers (IDEA-0136) | — |
| 234 | [#22201](https://github.com/developing-today/code/issues/22201) | id: multi-device accounts via signed device.add / device.revoke delegations (IDEA-0137) | — |
| 235 | [#22202](https://github.com/developing-today/code/issues/22202) | id: native ID creation and setup ceremony (IDEA-0139) | — |
| 236 | [#22203](https://github.com/developing-today/code/issues/22203) | id: native shell: audio output, widget activation, richer directory surfaces (IDEA-0140) | — |
| 237 | [#22204](https://github.com/developing-today/code/issues/22204) | id: observable placement contract states (IDEA-0141) | — |
| 238 | [#22205](https://github.com/developing-today/code/issues/22205) | id: on-device confirmation of Android Keystore Ed25519 support (IDEA-0142) | — |
| 239 | [#22207](https://github.com/developing-today/code/issues/22207) | id: open discovery v4: curation without a central index (IDEA-0143) | — |
| 240 | [#22208](https://github.com/developing-today/code/issues/22208) | id: per-server identity key pinned on first contact (IDEA-0144) | — |
| 241 | [#22209](https://github.com/developing-today/code/issues/22209) | id: per-world memory budget and many-world scale accounting (IDEA-0145) | — |
| 242 | [#22210](https://github.com/developing-today/code/issues/22210) | id: petnames with Unicode confusable-skeleton anti-mimicry (IDEA-0146) | — |
| 243 | [#22213](https://github.com/developing-today/code/issues/22213) | id: recovery lifecycle fixtures (IDEA-0147) | — |
| 244 | [#22214](https://github.com/developing-today/code/issues/22214) | id: schema migration as read projection (IDEA-0148) | — |
| 245 | [#22215](https://github.com/developing-today/code/issues/22215) | id: serverless storage contracts: journal, world state, indexes (IDEA-0149) | — |
| 246 | [#22216](https://github.com/developing-today/code/issues/22216) | id: sSO loss must not lose the ID key (IDEA-0150) | — |
| 247 | [#22218](https://github.com/developing-today/code/issues/22218) | id: tags provenance and uploaded-file origin (TODO.md) (IDEA-0152) | — |
| 248 | [#22219](https://github.com/developing-today/code/issues/22219) | id: threshold-objection cancellation rule for key recovery (IDEA-0153) | — |
| 249 | [#22220](https://github.com/developing-today/code/issues/22220) | id: app packaging: app.toml manifest and pkgs/id/apps/ layout (IDEA-0155) | — |
| 250 | [#22223](https://github.com/developing-today/code/issues/22223) | id: backlinks as head-based projections and edit/fork graphs (IDEA-0156) | — |
| 251 | [#22224](https://github.com/developing-today/code/issues/22224) | id: batched-append throughput versus ack latency (IDEA-0157) | — |
| 252 | [#22225](https://github.com/developing-today/code/issues/22225) | id: boundary design later steps: storage, evidence evaluation, enforcement (IDEA-0158) | — |
| 253 | [#22227](https://github.com/developing-today/code/issues/22227) | id: browser transaction atomicity proof (IDEA-0159) | — |
| 254 | [#22228](https://github.com/developing-today/code/issues/22228) | id: builder and moderator authority through world-session frames (IDEA-0160) | — |
| 255 | [#22229](https://github.com/developing-today/code/issues/22229) | id: derived-visibility profiles per reader class (IDEA-0161) | — |
| 256 | [#22230](https://github.com/developing-today/code/issues/22230) | id: dynamic hosting: spin up ID servers on demand (IDEA-0162) | — |
| 257 | [#22231](https://github.com/developing-today/code/issues/22231) | id: event-store pruning: headers-only or bodies-only open design question (IDEA-0163) | — |
| 258 | [#22232](https://github.com/developing-today/code/issues/22232) | id: fetch Notion comment attachment blobs (IDEA-0164) | — |
| 259 | [#22233](https://github.com/developing-today/code/issues/22233) | id: foreign-store adapter contract and conformance harness (IDEA-0165) | — |
| 260 | [#22234](https://github.com/developing-today/code/issues/22234) | id: friendly names with cross-store fan-out (IDEA-0166) | — |
| 261 | [#22235](https://github.com/developing-today/code/issues/22235) | id: friendly-name references resolved against a local store (IDEA-0167) | — |
| 262 | [#22236](https://github.com/developing-today/code/issues/22236) | id: host restore-drill scheduling, missing-success alarm, and cross-host adoption (IDEA-0168) | — |
| 263 | [#22238](https://github.com/developing-today/code/issues/22238) | id: hosted blob garbage collection (IDEA-0169) | — |
| 264 | [#22239](https://github.com/developing-today/code/issues/22239) | id: indexedDB fixture and conformance changes (IDEA-0171) | — |
| 265 | [#22240](https://github.com/developing-today/code/issues/22240) | id: later-phase charge sites for the per-world memory budget (IDEA-0173) | — |
| 266 | [#22241](https://github.com/developing-today/code/issues/22241) | id: native-spill write lease protocol (#2819) (IDEA-0174) | — |
| 267 | [#22243](https://github.com/developing-today/code/issues/22243) | id: old-bytes import contract (IDEA-0175) | — |
| 268 | [#22244](https://github.com/developing-today/code/issues/22244) | id: persist grants in the store layer (IDEA-0177) | — |
| 269 | [#22245](https://github.com/developing-today/code/issues/22245) | id: phase-isolated compaction RSS experiment (IDEA-0178) | — |
| 270 | [#22246](https://github.com/developing-today/code/issues/22246) | id: private inbox profile (IDEA-0179) | — |
| 271 | [#22247](https://github.com/developing-today/code/issues/22247) | id: release promotion evidence per stage (IDEA-0180) | — |
| 272 | [#22248](https://github.com/developing-today/code/issues/22248) | id: retention and pruning behind a causal-cut snapshot (IDEA-0181) | — |
| 273 | [#22249](https://github.com/developing-today/code/issues/22249) | id: save reservations for concurrent file saves (IDEA-0182) | — |
| 274 | [#22250](https://github.com/developing-today/code/issues/22250) | id: surface ledger depth pass (IDEA-0183) | — |
| 275 | [#22251](https://github.com/developing-today/code/issues/22251) | id: topic-membership operations on the trait store (IDEA-0184) | — |
| 276 | [#22253](https://github.com/developing-today/code/issues/22253) | id: wire the store port adapter into the crate's public modules (IDEA-0187) | — |
| 277 | [#22254](https://github.com/developing-today/code/issues/22254) | id: a real event and blob access policy for shared knowledge (IDEA-0188) | — |
| 278 | [#22256](https://github.com/developing-today/code/issues/22256) | id: alternative transports beyond iroh (TODO.md) (IDEA-0189) | — |
| 279 | [#22257](https://github.com/developing-today/code/issues/22257) | id: anti-entropy merging mechanism (IDEA-0190) | — |
| 280 | [#22258](https://github.com/developing-today/code/issues/22258) | id: bitTorrent-style chunk retrieval for large graph objects (IDEA-0191) | — |
| 281 | [#22259](https://github.com/developing-today/code/issues/22259) | id: bounded checkpoints so oversized journal entries can replicate (IDEA-0192) | — |
| 282 | [#22260](https://github.com/developing-today/code/issues/22260) | id: browser quota, eviction and process-restart proofs (IDEA-0193) | — |
| 283 | [#22261](https://github.com/developing-today/code/issues/22261) | id: cells — deterministic cellular simulation (IDEA-0194) | — |
| 284 | [#22262](https://github.com/developing-today/code/issues/22262) | id: enforce per-entry version requirements at replication accept time (IDEA-0196) | — |
| 285 | [#22263](https://github.com/developing-today/code/issues/22263) | id: five-node gated bridge proof of concept (IDEA-0197) | — |
| 286 | [#22264](https://github.com/developing-today/code/issues/22264) | id: heads rule: cap 32, author's latest always named, merge on overflow (IDEA-0198) | — |
| 287 | [#22265](https://github.com/developing-today/code/issues/22265) | id: iD messaging and relay protocol v1 (IDEA-0199) | — |
| 288 | [#22267](https://github.com/developing-today/code/issues/22267) | id: iD relay and proxy protocol: lookup, publish/home relay, multiple relays (IDEA-0200) | — |
| 289 | [#22268](https://github.com/developing-today/code/issues/22268) | id: journal replication as signed read replicas (IDEA-0201) | — |
| 290 | [#22269](https://github.com/developing-today/code/issues/22269) | id: lazy history with recent:N welcome (default 32, 128 churn preset) (IDEA-0202) | — |
| 291 | [#22270](https://github.com/developing-today/code/issues/22270) | id: multi-hop relay fan-out over iroh-gossip broadcast trees (IDEA-0205) | — |
| 292 | [#22271](https://github.com/developing-today/code/issues/22271) | id: partial replication with existence privacy (IDEA-0206) | — |
| 293 | [#22272](https://github.com/developing-today/code/issues/22272) | id: production group-sync initiator with a difference estimator (IDEA-0207) | — |
| 294 | [#22273](https://github.com/developing-today/code/issues/22273) | id: range sync wired through a per-call lock store seam (IDEA-0208) | — |
| 295 | [#22276](https://github.com/developing-today/code/issues/22276) | id: real-time per-document collaboration sessions in the web UI (TODO.md) (IDEA-0209) | — |
| 296 | [#22277](https://github.com/developing-today/code/issues/22277) | id: resolver disclosure fixture (IDEA-0210) | — |
| 297 | [#22278](https://github.com/developing-today/code/issues/22278) | id: route-pair parity oracle (IDEA-0211) | — |
| 298 | [#22279](https://github.com/developing-today/code/issues/22279) | id: self-hosted tier differs by adapters, not protocol (IDEA-0212) | — |
| 299 | [#22282](https://github.com/developing-today/code/issues/22282) | id: sync method crossover: Range above ~3.5%, LogSync below (IDEA-0216) | — |
| 300 | [#22283](https://github.com/developing-today/code/issues/22283) | id: transport negotiation and fallback ordering with per-peer memory (IDEA-0217) | — |
| 301 | [#22284](https://github.com/developing-today/code/issues/22284) | id: world replication authorization (IDEA-0220) | — |
| 302 | [#22285](https://github.com/developing-today/code/issues/22285) | id: aI over notes inside the asker's read set (IDEA-0221) | — |
| 303 | [#22286](https://github.com/developing-today/code/issues/22286) | id: cross-server resolution for board graph edges (IDEA-0225) | — |
| 304 | [#22287](https://github.com/developing-today/code/issues/22287) | id: delta and binary frames for graph updates (IDEA-0226) | — |
| 305 | [#22288](https://github.com/developing-today/code/issues/22288) | id: disclosure-identical low-visibility projection (IDEA-0227) | — |
| 306 | [#22289](https://github.com/developing-today/code/issues/22289) | id: embedding model generation migration (IDEA-0228) | — |
| 307 | [#22290](https://github.com/developing-today/code/issues/22290) | id: explain a graph result end to end (IDEA-0230) | — |
| 308 | [#22291](https://github.com/developing-today/code/issues/22291) | id: explicit embedder compatibility boundary (IDEA-0231) | — |
| 309 | [#22292](https://github.com/developing-today/code/issues/22292) | id: first app: sticky notes and did-it on reusable slices (IDEA-0232) | — |
| 310 | [#22295](https://github.com/developing-today/code/issues/22295) | id: front-door query parity and federated query fan-out (IDEA-0233) | — |
| 311 | [#22297](https://github.com/developing-today/code/issues/22297) | id: graph-hygiene remediation toolkit (PR-09) (IDEA-0235) | — |
| 312 | [#22298](https://github.com/developing-today/code/issues/22298) | id: iRC-first chat on ID (IDEA-0236) | — |
| 313 | [#22299](https://github.com/developing-today/code/issues/22299) | id: kitty graphics: unicode placeholders, animation, sixel, more image formats (IDEA-0237) | — |
| 314 | [#22301](https://github.com/developing-today/code/issues/22301) | id: querying local and remote ID servers (v1) (IDEA-0239) | — |
| 315 | [#22302](https://github.com/developing-today/code/issues/22302) | id: ranking statistics must not leak private rows (IDEA-0240) | — |
| 316 | [#22303](https://github.com/developing-today/code/issues/22303) | id: roclet reactive notebooks as an ID app (IDEA-0241) | — |
| 317 | [#22304](https://github.com/developing-today/code/issues/22304) | id: session headers and segment checkpoints in the event graph (IDEA-0242) | — |
| 318 | [#22305](https://github.com/developing-today/code/issues/22305) | id: versioned schema registry and cross-schema derivatives (IDEA-0243) | — |
| 319 | [#22306](https://github.com/developing-today/code/issues/22306) | id: web asset embedding decision for #6377/#6381 (IDEA-0244) | — |
| 320 | [#22307](https://github.com/developing-today/code/issues/22307) | id: admin role path on the wire executor so declared role_config applies (IDEA-0245) | — |
| 321 | [#22308](https://github.com/developing-today/code/issues/22308) | id: agent listing suspension semantics (IDEA-0246) | — |
| 322 | [#22309](https://github.com/developing-today/code/issues/22309) | id: agents as citizens: roles, grants and persistent quota ledgers (IDEA-0247) | — |
| 323 | [#22310](https://github.com/developing-today/code/issues/22310) | id: aggregate per-account quota across all of an account's worlds at the hub (IDEA-0249) | — |
| 324 | [#22311](https://github.com/developing-today/code/issues/22311) | id: authenticated read-only world host view (IDEA-0250) | — |
| 325 | [#22312](https://github.com/developing-today/code/issues/22312) | id: concurrent world sessions via a client coordinator (IDEA-0251) | — |
| 326 | [#22313](https://github.com/developing-today/code/issues/22313) | id: curator accountability in registry search (IDEA-0253) | — |
| 327 | [#22315](https://github.com/developing-today/code/issues/22315) | id: dynamic user functions and hot-swap (IDEA-0254) | — |
| 328 | [#22316](https://github.com/developing-today/code/issues/22316) | id: enable the hosted guest-grant seam once guest-membership policy settles (IDEA-0256) | — |
| 329 | [#22318](https://github.com/developing-today/code/issues/22318) | id: host serve-attach and the `id host` CLI surface (IDEA-0257) | — |
| 330 | [#22319](https://github.com/developing-today/code/issues/22319) | id: id world dev authoring loop (IDEA-0260) | — |
| 331 | [#22320](https://github.com/developing-today/code/issues/22320) | id: manifest role tables: wire the SetRoles executor (IDEA-0262) | — |
| 332 | [#22321](https://github.com/developing-today/code/issues/22321) | id: multi-touch input in the world session gesture subset (IDEA-0263) | — |
| 333 | [#22322](https://github.com/developing-today/code/issues/22322) | id: per-user function mapping: bot battles and human+AI composition (IDEA-0264) | — |
| 334 | [#22323](https://github.com/developing-today/code/issues/22323) | id: per-world guest instance holding Roc model state (IDEA-0265) | — |
| 335 | [#22324](https://github.com/developing-today/code/issues/22324) | id: portable world surfaces and controlled execution profiles (IDEA-0266) | — |
| 336 | [#22326](https://github.com/developing-today/code/issues/22326) | id: presentation fallback resolver choosing between rungs (IDEA-0267) | — |
| 337 | [#22328](https://github.com/developing-today/code/issues/22328) | id: recurring and cross-world scheduled events with cross-world grants (IDEA-0270) | — |
| 338 | [#22329](https://github.com/developing-today/code/issues/22329) | id: resolve the 256-participant cap against tier targets (IDEA-0271) | — |
| 339 | [#22330](https://github.com/developing-today/code/issues/22330) | id: shared agent worlds: coordination only as world actions (IDEA-0272) | — |
| 340 | [#22331](https://github.com/developing-today/code/issues/22331) | id: signed artifacts, friend removal and home servers (IDEA-0274) | — |
| 341 | [#22334](https://github.com/developing-today/code/issues/22334) | id: visible-state guest cost experiment (IDEA-0276) | — |
| 342 | [#22336](https://github.com/developing-today/code/issues/22336) | id: world dev save-to-active latency optimization (IDEA-0277) | — |
| 343 | [#22337](https://github.com/developing-today/code/issues/22337) | id: world-VM Wasm portability contract for the hosted edition (IDEA-0278) | — |
| 344 | [#22338](https://github.com/developing-today/code/issues/22338) | id: zig guest SDK conformance run (IDEA-0279) | — |
| 345 | [#22339](https://github.com/developing-today/code/issues/22339) | id: archive disposition ledger (IDEA-0281) | — |
| 346 | [#22340](https://github.com/developing-today/code/issues/22340) | id: bloom-filter tail for large holder announcements (IDEA-0282) | — |
| 347 | [#22341](https://github.com/developing-today/code/issues/22341) | id: commit-signature verification for AT Protocol live follow (IDEA-0283) | — |
| 348 | [#22342](https://github.com/developing-today/code/issues/22342) | id: content on removal: keep by default, hide only by explicit flag (IDEA-0285) | — |
| 349 | [#22344](https://github.com/developing-today/code/issues/22344) | id: contextual name resolution (IDEA-0286) | — |
| 350 | [#22345](https://github.com/developing-today/code/issues/22345) | id: cRDT evaluation per content class (IDEA-0287) | — |
| 351 | [#22346](https://github.com/developing-today/code/issues/22346) | id: cross-peer attribution, reputation, and claim spam protection (IDEA-0288) | — |
| 352 | [#22347](https://github.com/developing-today/code/issues/22347) | id: document events from snapshots of the live collab session (IDEA-0289) | — |
| 353 | [#22348](https://github.com/developing-today/code/issues/22348) | id: documents as a session frame pair for web/CLI parity (IDEA-0290) | — |
| 354 | [#22349](https://github.com/developing-today/code/issues/22349) | id: drop use-count bounds from the protocol; enforce locally at the host (IDEA-0291) | — |
| 355 | [#22350](https://github.com/developing-today/code/issues/22350) | id: ephemeral live data with intermittent signing chains (IDEA-0293) | — |
| 356 | [#22352](https://github.com/developing-today/code/issues/22352) | id: explicit group removal modes with server-policy defaults (IDEA-0295) | — |
| 357 | [#22353](https://github.com/developing-today/code/issues/22353) | id: fetch and verify URL-import library bytes against the pinned hash (IDEA-0297) | — |
| 358 | [#22354](https://github.com/developing-today/code/issues/22354) | id: floating-point determinism policy (IDEA-0298) | — |
| 359 | [#22355](https://github.com/developing-today/code/issues/22355) | id: focus preservation and stale-activation fixture (IDEA-0299) | — |
| 360 | [#22357](https://github.com/developing-today/code/issues/22357) | id: fork quarantine with manager approval (deferred alternative) (IDEA-0301) | — |
| 361 | [#22358](https://github.com/developing-today/code/issues/22358) | id: full-text search beyond tag claims (IDEA-0302) | — |
| 362 | [#22361](https://github.com/developing-today/code/issues/22361) | id: generic invite delegation with depth and leakage bounds (IDEA-0304) | — |
| 363 | [#22362](https://github.com/developing-today/code/issues/22362) | id: group membership as event-sourced delegation (IDEA-0305) | — |
| 364 | [#22363](https://github.com/developing-today/code/issues/22363) | id: group size warning tiers in every status surface (IDEA-0306) | — |
| 365 | [#22364](https://github.com/developing-today/code/issues/22364) | id: iD-set counting slice (IDEA-0307) | — |
| 366 | [#22366](https://github.com/developing-today/code/issues/22366) | id: license detection, combination checking and taxonomy (IDEA-0308) | — |
| 367 | [#22367](https://github.com/developing-today/code/issues/22367) | id: license statement states at ingest (IDEA-0309) | — |
| 368 | [#22368](https://github.com/developing-today/code/issues/22368) | id: match attestation and audit v1 (IDEA-0310) | — |
| 369 | [#22369](https://github.com/developing-today/code/issues/22369) | id: native tier vs Wasm: accepted-platforms variant (IDEA-0311) | — |
| 370 | [#22370](https://github.com/developing-today/code/issues/22370) | id: next-stage platform: foundations first, then flexibility (IDEA-0312) | — |
| 371 | [#22371](https://github.com/developing-today/code/issues/22371) | id: oCapN comparative interop experiment (IDEA-0313) | — |
| 372 | [#22372](https://github.com/developing-today/code/issues/22372) | id: p2P media: direct mesh for small groups, member as selective forwarder at scale (IDEA-0314) | — |
| 373 | [#22373](https://github.com/developing-today/code/issues/22373) | id: per-issue next-proof routing for 216 issues (IDEA-0315) | — |
| 374 | [#22374](https://github.com/developing-today/code/issues/22374) | id: phase 8 scope: causal validity only, no time and witnesses (IDEA-0316) | — |
| 375 | [#22375](https://github.com/developing-today/code/issues/22375) | id: pinned-quote branching fixture (IDEA-0317) | — |
| 376 | [#22377](https://github.com/developing-today/code/issues/22377) | id: privacy-aware history response minimum (IDEA-0319) | — |
| 377 | [#22378](https://github.com/developing-today/code/issues/22378) | id: programs as websites in id serve (IDEA-0320) | — |
| 378 | [#22379](https://github.com/developing-today/code/issues/22379) | id: proper read-only web view page (IDEA-0321) | — |
| 379 | [#22380](https://github.com/developing-today/code/issues/22380) | id: publications slice 3: live-listener wiring, control surface, and CLI commands (IDEA-0322) | — |
| 380 | [#22381](https://github.com/developing-today/code/issues/22381) | id: queue/status label contradiction cleanup (IDEA-0323) | — |
| 381 | [#22383](https://github.com/developing-today/code/issues/22383) | id: receiving-side serving caps for public shares (IDEA-0324) | — |
| 382 | [#22384](https://github.com/developing-today/code/issues/22384) | id: recovering authority across interrupted effects (IDEA-0325) | — |
| 383 | [#22385](https://github.com/developing-today/code/issues/22385) | id: related path links in hash metadata (IDEA-0327) | — |
| 384 | [#22386](https://github.com/developing-today/code/issues/22386) | id: rendition recipe contract (IIIF-style) (IDEA-0328) | — |
| 385 | [#22387](https://github.com/developing-today/code/issues/22387) | id: route serve web-binding content targets (IDEA-0329) | — |
| 386 | [#22388](https://github.com/developing-today/code/issues/22388) | id: self-hosting and interop stance: conformance is proven, not library reuse (IDEA-0332) | — |
| 387 | [#22389](https://github.com/developing-today/code/issues/22389) | id: separate content and authorization positions (IDEA-0333) | — |
| 388 | [#22390](https://github.com/developing-today/code/issues/22390) | id: serve-proxy later slices: stream mapping, priority scheduling, keepalive, resumption (IDEA-0334) | — |
| 389 | [#22391](https://github.com/developing-today/code/issues/22391) | id: server-to-server file sending (TODO.md) (IDEA-0335) | — |
| 390 | [#22392](https://github.com/developing-today/code/issues/22392) | id: source-map sidecar for direct authoring (IDEA-0336) | — |
| 391 | [#22393](https://github.com/developing-today/code/issues/22393) | id: standing approvals for an action class in owner review (IDEA-0337) | — |
| 392 | [#22394](https://github.com/developing-today/code/issues/22394) | id: standing-population caps and per-role event-rate budgets for agent profiles (IDEA-0338) | — |
| 393 | [#22395](https://github.com/developing-today/code/issues/22395) | id: superseded signed-artifacts reconciliation (IDEA-0339) | — |
| 394 | [#22396](https://github.com/developing-today/code/issues/22396) | id: tUF-style rollback as a new channel decision (IDEA-0341) | — |
| 395 | [#22397](https://github.com/developing-today/code/issues/22397) | id: use the Roc platform ABI version to negotiate versions (IDEA-0342) | — |
| 396 | [#22402](https://github.com/developing-today/code/issues/22402) | id: views with explicit rejection reasons and frontier-based "as of" (IDEA-0343) | — |
| 397 | [#22404](https://github.com/developing-today/code/issues/22404) | id: bold font asset in the native shell renderer (IDEA-0345) | — |

## Review ownership or PR

18 issues.

| Rank | Issue | Work | Open prerequisites |
| ---: | --- | --- | --- |
| 398 | [#21852](https://github.com/developing-today/code/issues/21852) | id(apps,sync): declare bounded offline working sets and show local readiness (IDEA-0369) | — |
| 399 | [#21846](https://github.com/developing-today/code/issues/21846) | id(input): negotiate two-contact pinch-to-zoom for graph navigation across Android and web (IDEA-0662) | — |
| 400 | [#21847](https://github.com/developing-today/code/issues/21847) | feat(id): present an unchanged Sketch world in Godot desktop and web exports | — |
| 401 | [#13710](https://github.com/developing-today/code/issues/13710) | impl(id): keyless-custody login — OIDC account-pointer binding and OPAQUE password login over a client-held ID key | — |
| 402 | [#13843](https://github.com/developing-today/code/issues/13843) | main-broken: developing-today/code id e2e nightly — layered breaks (bevy pin split, fmt drift, harness E0277/E0308; cache-throttle cause disproven) | — |
| 403 | [#7938](https://github.com/developing-today/code/issues/7938) | id: implement: native Android client v1 — slices from the #5780 design | — |
| 404 | [#10187](https://github.com/developing-today/code/issues/10187) | Cloud-backed storage evidence run with strict preflight validator | — |
| 405 | [#795](https://github.com/developing-today/code/issues/795) | id phase-3: P3.7 real-network holepunch and n0 QAD results — phone leg via #1831 + labelled VM emulation | — |
| 406 | [#2803](https://github.com/developing-today/code/issues/2803) | id: implement: pkgs/id currency client API — the §7 app-facing function surface from #2041 (gated on #2251 spec) | — |
| 407 | [#5528](https://github.com/developing-today/code/issues/5528) | id: implement Jurisdiction-partitioned hosted worlds and world blobs (design #3397) | — |
| 408 | [#5536](https://github.com/developing-today/code/issues/5536) | id: implement ID conversion engine - linked transfer pairs and rate authorisation (design #2063) | — |
| 409 | [#5753](https://github.com/developing-today/code/issues/5753) | id: research/design: fork a Rust KDL stack for ID — universal + multiple annotations, upstream archaeology, fork-base selection (extends #5688) | — |
| 410 | [#8546](https://github.com/developing-today/code/issues/8546) | id: implement program update channels + update flow into worlds (from #6293) | — |
| 411 | [#10070](https://github.com/developing-today/code/issues/10070) | id(currency): production currencies v1 — remainder after the graph-native fold (#5522 successor) | — |
| 412 | [#13107](https://github.com/developing-today/code/issues/13107) | impl(atlas): D1 hot-cache measurement report for the storage-economics prototype | — |
| 413 | [#13816](https://github.com/developing-today/code/issues/13816) | Board theme rendering follow-ups (post-#6163) | — |
| 414 | [#15056](https://github.com/developing-today/code/issues/15056) | id(phase-14): hub open-worlds ceiling (256) makes the 10x stress tier unreachable in the harness — tier-sized hub limits for world_bench, then re-run | — |
| 415 | [#18039](https://github.com/developing-today/code/issues/18039) | deps(pkgs/id): iroh stack bump (blobs 0.105 / gossip 0.103) blocked until iroh-docs moves — PR #17714 verified non-compiling | — |

## Start with a child

16 issues.

| Rank | Issue | Work | Open prerequisites |
| ---: | --- | --- | --- |
| 416 | [#21848](https://github.com/developing-today/code/issues/21848) | feat(id): add a Phaser browser presenter with scene restart and input parity coverage | — |
| 417 | [#8983](https://github.com/developing-today/code/issues/8983) | epic: Atlas program — unified search and memory index over every corpus | — |
| 418 | [#18437](https://github.com/developing-today/code/issues/18437) | ID research fan-out: corpus mining, research tracks, aggregation, book expansion, build-out | — |
| 419 | [#13658](https://github.com/developing-today/code/issues/13658) | story: our own OIDC/SAML/SSO identity provider | — |
| 420 | [#21555](https://github.com/developing-today/code/issues/21555) | feat(id): bidirectional Website Equivalents — 3-tier site ingestion + explicit public-anonymous id-platform-html mode | — |
| 421 | [#6312](https://github.com/developing-today/code/issues/6312) | id: Phase 14 — hosted, federated, local-first (plan of record) | — |
| 422 | [#8987](https://github.com/developing-today/code/issues/8987) | epic: Turso + Cloudflare integration — databases, edge, gateway, and DNS | — |
| 423 | [#9078](https://github.com/developing-today/code/issues/9078) | epic: hosted editions — PM service, ID service, and fleet tool as workable Cloudflare Workers equivalents (multi-tenant Turso/R2 architecture) | — |
| 424 | [#9106](https://github.com/developing-today/code/issues/9106) | epic: ID/Atlas extensible primitives, federation, namespaces — major design iteration (2026-11-12 directive) | — |
| 425 | [#12238](https://github.com/developing-today/code/issues/12238) | plan: results first — priorities and order of work (2026-11-21) | — |
| 426 | [#20785](https://github.com/developing-today/code/issues/20785) | Spec-gen producer programme — work fitted to a no-compile, high-iteration worker | — |
| 427 | [#21513](https://github.com/developing-today/code/issues/21513) | ID research supplements — deepening the Phase 1 research topics with sourced, annotated documentation | — |
| 428 | [#21554](https://github.com/developing-today/code/issues/21554) | feat(id-apps): everyday utility gap suite (checklists, iroh file drop, collaborative whiteboard, standalone polls, timers, pastebin, RSS reader, contact book) | — |
| 429 | [#8989](https://github.com/developing-today/code/issues/8989) | epic: SaaS service — ID, Atlas, and fleet as a managed service | — |
| 430 | [#12462](https://github.com/developing-today/code/issues/12462) | epic(id): maintenance | — |
| 431 | [#13240](https://github.com/developing-today/code/issues/13240) | ID program — full investigation, design completion & build-out (program tracking) | — |

## Recheck hold

45 issues.

| Rank | Issue | Work | Open prerequisites |
| ---: | --- | --- | --- |
| 432 | [#12229](https://github.com/developing-today/code/issues/12229) | id: test pkgs/id changes before they merge (batched gate) | — |
| 433 | [#13632](https://github.com/developing-today/code/issues/13632) | id: embedded presenter slice 1 — round-panel hello-world presenter (GC9A01 + CST816S, bridge-fed glance card, touch back-channel) | — |
| 434 | [#13646](https://github.com/developing-today/code/issues/13646) | id: embedded presenter slice — e-paper presenter (M5Paper class): refresh discipline and ambient-first cards on monochrome e-paper | — |
| 435 | [#13647](https://github.com/developing-today/code/issues/13647) | id: embedded presenter slice — rotary-knob input: the knob as a carrier for the touch verb vocabulary (S3-Knob-Touch-LCD-1.8 / P4-Knob-Touch-AMOLED-1.75) | — |
| 436 | [#13643](https://github.com/developing-today/code/issues/13643) | id: embedded presenter slice (Tanmatsu class A) — world presenter as an AppFS app on ESP32-P4 | — |
| 437 | [#3898](https://github.com/developing-today/code/issues/3898) | id: partition-scoped world routing, names, and admission (from #3397 Phase 2) | — |
| 438 | [#10192](https://github.com/developing-today/code/issues/10192) | Implement ordered lifecycle hooks and fixed acceptance gate | — |
| 439 | [#21855](https://github.com/developing-today/code/issues/21855) | id: share a locally hosted app with one verifiable invitation and join from a second client (IDEA-0631) | — |
| 440 | [#2723](https://github.com/developing-today/code/issues/2723) | id: implement grant lifecycle per #2254 spec — registry, pending holds, attestations, clawback/debt, revocation policy | — |
| 441 | [#194](https://github.com/developing-today/code/issues/194) | Seitan V2 (P6.1): check the Keybase server side, old-style invites, and a real accept before P6.3 | — |
| 442 | [#1080](https://github.com/developing-today/code/issues/1080) | epic(cluster): hardware inventory & first-node selection | — |
| 443 | [#1083](https://github.com/developing-today/code/issues/1083) | epic(cluster): basement power & space | — |
| 444 | [#1826](https://github.com/developing-today/code/issues/1826) | P3.7 test access: #1831 Android phone peer + laptop VM NAT emulation | — |
| 445 | [#2262](https://github.com/developing-today/code/issues/2262) | id: partial-holder re-serving while downloading, under LIST 8 serving budgets | — |
| 446 | [#2292](https://github.com/developing-today/code/issues/2292) | id: build: TigerBeetle cluster provisioning — RTT mesh gate, 6-replica format, dead-replica runbook + rehearsal | — |
| 447 | [#5674](https://github.com/developing-today/code/issues/5674) | id: design: Wire format & transport adapters — postcard schema, non-UDP carriers, relays/proxies | — |
| 448 | [#5893](https://github.com/developing-today/code/issues/5893) | id: design: CI tiering for adversarial & benchmark suites (from #5685) | — |
| 449 | [#5955](https://github.com/developing-today/code/issues/5955) | id: design program: worlds — advanced Roc libraries, capabilities, permissions, dynamic user functions, licensing (2026-11-04 brief) | — |
| 450 | [#6073](https://github.com/developing-today/code/issues/6073) | ops(lab): rack Dell switch 1 — rails, firmware, initial config, config stored, labels | — |
| 451 | [#6074](https://github.com/developing-today/code/issues/6074) | ops(lab): rack Dell switch 2 — rails, firmware, initial config, config stored, labels | — |
| 452 | [#6075](https://github.com/developing-today/code/issues/6075) | ops(lab): rack Dell switch 3 — rails, firmware, initial config, config stored, labels | — |
| 453 | [#7612](https://github.com/developing-today/code/issues/7612) | id: implement native graph navigation API v1 (per #5831 decision record) | — |
| 454 | [#9098](https://github.com/developing-today/code/issues/9098) | bench(atlas): embed-storage economics — vectors+hash+metadata in Turso, raw content content-addressed (feeds #9084) | — |
| 455 | [#9109](https://github.com/developing-today/code/issues/9109) | epic(atlas): Part C — Atlas-facing: storage economics, benchmarks, ID search, recommendations | — |
| 456 | [#10284](https://github.com/developing-today/code/issues/10284) | Refine ID/Atlas sequencing as component designs land | — |
| 457 | [#10405](https://github.com/developing-today/code/issues/10405) | Design mill supplement: middle-road fleet MCP, ID graph publication, transitive capability purity | — |
| 458 | [#11213](https://github.com/developing-today/code/issues/11213) | atlas(#6666 slice 3): persistent embedded replicas for internal/public (libsql local-copy, design 5.5) | — |
| 459 | [#12819](https://github.com/developing-today/code/issues/12819) | id(phase-14): shells v2 slice 3 — native GA packaging, distribution, and release gate (#6297) | — |
| 460 | [#14056](https://github.com/developing-today/code/issues/14056) | id: implement the feature-composition plan — cargo-feature catalogue, named build profiles, Roc composer as a feature (succeeds #5788) | — |
| 461 | [#14918](https://github.com/developing-today/code/issues/14918) | id: complete serve-proxy protocol after codec and mux-credit slices | — |
| 462 | [#15112](https://github.com/developing-today/code/issues/15112) | id-world slice 4 of #14862: three-machine demonstration — Actions serves, Blacksmith and laptop play, one shared artifact | — |
| 463 | [#15577](https://github.com/developing-today/code/issues/15577) | perf(id): add a hub-level fair guest scheduler | — |
| 464 | [#15950](https://github.com/developing-today/code/issues/15950) | id(phase-14) v3 step 6 follow-up: shared-worlds spike hosted-edge parity run | — |
| 465 | [#17176](https://github.com/developing-today/code/issues/17176) | B30 implementation increment (contingent): b30_search_integrity.rs + federation_b30.rs per the #10279 threat model | — |
| 466 | [#19836](https://github.com/developing-today/code/issues/19836) | \[C-6305-S2\] id: trigger world checkpoints from journal byte growth | — |
| 467 | [#19977](https://github.com/developing-today/code/issues/19977) | Scale & performance v4: measure public world-month cost | — |
| 468 | [#21827](https://github.com/developing-today/code/issues/21827) | id: resolve hosted caller jurisdiction for Rust world sessions | — |
| 469 | [#1071](https://github.com/developing-today/code/issues/1071) | id: idea — native TUI client (ratatui) on the shell contract | — |
| 470 | [#15022](https://github.com/developing-today/code/issues/15022) | id: native GUI client — first Bevy application slice | — |
| 471 | [#1093](https://github.com/developing-today/code/issues/1093) | epic(cluster): ESP32 wing | — |
| 472 | [#5783](https://github.com/developing-today/code/issues/5783) | id: design: ESP32 hardware platform line — boards, provisioning, firmware lifecycle, OTA, power | — |
| 473 | [#6297](https://github.com/developing-today/code/issues/6297) | id(phase-14): More shells (mobile, native, hardware) — v2 — outline: native & TUI completion | — |
| 474 | [#6381](https://github.com/developing-today/code/issues/6381) | \[Innovation\] AI-Powered File Management Integration | — |
| 475 | [#7572](https://github.com/developing-today/code/issues/7572) | id: spill v2 phase 1 — pool roster, reader-then-holder eligibility, automatic lease failover (#5787) | — |
| 476 | [#10236](https://github.com/developing-today/code/issues/10236) | Evaluate query-language options without selecting one by default | — |

## Resolve prerequisite first

26 issues.

| Rank | Issue | Work | Open prerequisites |
| ---: | --- | --- | --- |
| 477 | [#21845](https://github.com/developing-today/code/issues/21845) | id(apps): tap an NFC tag to preview an existing ID object across readers (IDEA-0661) | [#7938](https://github.com/developing-today/code/issues/7938) |
| 478 | [#21849](https://github.com/developing-today/code/issues/21849) | research(id): qualify Unity and Unreal packaging for the ID shell contract | [#21467](https://github.com/developing-today/code/issues/21467) |
| 479 | [#18633](https://github.com/developing-today/code/issues/18633) | bench(atlas/A7): Worker-side fan-out and hot-shard DO arms | [#18632](https://github.com/developing-today/code/issues/18632) |
| 480 | [#9133](https://github.com/developing-today/code/issues/9133) | research(atlas): benchmark harness — D1 vs R2 vs laptop redb vs laptop Turso, shards x growth | [#10187](https://github.com/developing-today/code/issues/10187) |
| 481 | [#9135](https://github.com/developing-today/code/issues/9135) | research(atlas): tenant store placement — in-D1 vs SQLite files synced to S3/R2 | [#10187](https://github.com/developing-today/code/issues/10187) |
| 482 | [#1085](https://github.com/developing-today/code/issues/1085) | epic(cluster): storage assembly & design validation | [#1080](https://github.com/developing-today/code/issues/1080), [#1083](https://github.com/developing-today/code/issues/1083) |
| 483 | [#1086](https://github.com/developing-today/code/issues/1086) | epic(cluster): TALM + Talos bootstrap | [#1080](https://github.com/developing-today/code/issues/1080), [#1083](https://github.com/developing-today/code/issues/1083), [#1085](https://github.com/developing-today/code/issues/1085) |
| 484 | [#1087](https://github.com/developing-today/code/issues/1087) | epic(cluster): Cozystack platform | [#1086](https://github.com/developing-today/code/issues/1086), [#6077](https://github.com/developing-today/code/issues/6077) |
| 485 | [#1088](https://github.com/developing-today/code/issues/1088) | epic(cluster): platform services | [#1085](https://github.com/developing-today/code/issues/1085), [#1087](https://github.com/developing-today/code/issues/1087) |
| 486 | [#1092](https://github.com/developing-today/code/issues/1092) | epic(cluster): first workload - the ID app | [#1087](https://github.com/developing-today/code/issues/1087), [#1088](https://github.com/developing-today/code/issues/1088) |
| 487 | [#2295](https://github.com/developing-today/code/issues/2295) | id: build: grant vesting reconciler and control-plane↔ledger drift alarm | [#2294](https://github.com/developing-today/code/issues/2294) |
| 488 | [#3899](https://github.com/developing-today/code/issues/3899) | id: world lifecycle and migration — tombstone, verified export/import as new world (from #3397 Phase 4) | [#3898](https://github.com/developing-today/code/issues/3898) |
| 489 | [#5755](https://github.com/developing-today/code/issues/5755) | atlas core consumer wiring: fleet atlas-search fan-out over the TursoDB shard core (tier ceilings, merge, --expand hydration) | [#11213](https://github.com/developing-today/code/issues/11213) |
| 490 | [#6077](https://github.com/developing-today/code/issues/6077) | ops(lab): cluster interconnect — connect the dozen cluster machines + 2–3 mini PCs | [#6073](https://github.com/developing-today/code/issues/6073), [#6074](https://github.com/developing-today/code/issues/6074), [#6075](https://github.com/developing-today/code/issues/6075) |
| 491 | [#9935](https://github.com/developing-today/code/issues/9935) | id: partition-local world blobs — per-jurisdiction R2 binding, world-reference indexing, local dedup + safe GC (design #3397 Phase 3, #5528 split) | [#3898](https://github.com/developing-today/code/issues/3898) |
| 492 | [#10054](https://github.com/developing-today/code/issues/10054) | id(phase-14) v3 step 6: shared-worlds conformance + spike run (#6302) | [#15950](https://github.com/developing-today/code/issues/15950) |
| 493 | [#10214](https://github.com/developing-today/code/issues/10214) | Add durable outbox recovery and at-least-once hook delivery | [#10192](https://github.com/developing-today/code/issues/10192) |
| 494 | [#10267](https://github.com/developing-today/code/issues/10267) | Wire versioned public module exports and verify Rust/TypeScript conformance | [#10192](https://github.com/developing-today/code/issues/10192) |
| 495 | [#10665](https://github.com/developing-today/code/issues/10665) | id(phase-14 v4 step 4): host trust boundary + operator surface spike (listed, hired, drained mid-work) | [#10054](https://github.com/developing-today/code/issues/10054) |
| 496 | [#13795](https://github.com/developing-today/code/issues/13795) | SAML S3 — first real SP onboarding (blocked: consumer to be named) | [#13794](https://github.com/developing-today/code/issues/13794) |
| 497 | [#13796](https://github.com/developing-today/code/issues/13796) | SAML S4 — doors for SAML + SAML key rollover parity | [#13411](https://github.com/developing-today/code/issues/13411) |
| 498 | [#19978](https://github.com/developing-today/code/issues/19978) | Scale & performance v4: add host-class public-target CI gates | [#19977](https://github.com/developing-today/code/issues/19977) |
| 499 | [#6298](https://github.com/developing-today/code/issues/6298) | id(phase-14): More shells (mobile, native, hardware) — v3 — outline: hardware shell | [#6297](https://github.com/developing-today/code/issues/6297) |
| 500 | [#6286](https://github.com/developing-today/code/issues/6286) | id(phase-14): Hosted worlds & always-on hosting — v4 — outline: public-server operation | [#6285](https://github.com/developing-today/code/issues/6285) |
| 501 | [#7573](https://github.com/developing-today/code/issues/7573) | id: spill v2 phase 2 — read replicas with position-watermark staleness contract (#5787) | [#7572](https://github.com/developing-today/code/issues/7572) |
| 502 | [#7574](https://github.com/developing-today/code/issues/7574) | id: spill v2 phase 3 — multi-world spill admission control and fairness budgets (#5787) | [#7572](https://github.com/developing-today/code/issues/7572), [#7573](https://github.com/developing-today/code/issues/7573) |
