# Ordered ID pickup list

## Changes after the December 12 census

Use the [18 priorities](#december-12-2026-priorities) below with these newer results. The census remains fixed at 20:43 UTC. Start the next review by checking which release a person actually receives. Then retry an interrupted order, grade or draft on a clean second host. A successful retry must produce the same result and exactly one durable change.

### New work in order of risk

| Priority | Why now | Smallest check that changes the decision |
| --- | --- | --- |
| P0 · Keep one release together | [#24498](https://github.com/developing-today/code/issues/24498) records an overwritten Explorer image tag, not an observed old running container. [#25260](https://github.com/developing-today/code/pull/25260) ran the checked-in gate against real local Git ancestry for both build orders and a docs-only tip. It rejected mixed evidence from modeled image, Worker and catalog observations. | Read the actual running container’s digest, Worker revision and public catalog together. Compare them with the release’s expected immutable image and catalog before treating a changed mutable tag as a deployment rollback. The fixture did not deploy or prove that production is pinned. |
| P0 · Reopen the world immediately | [#24487](https://github.com/developing-today/code/pull/24487) made shutdown wait for journal teardown. [#25261](https://github.com/developing-today/code/pull/25261) confirmed the sequence and eight retained events in a second process. The [128-seat repeat](#native-128-seat-repeat) showed variable deadline misses despite complete delivery. | Separate delays before sending from delays in the actor or receiver on two controlled runners. Keep the 256-seat cap unchanged; these tests cover graceful shutdown and local delivery, not crash recovery or live capacity. |
| P1 · Keep a crowded map responsive | [#25248](https://github.com/developing-today/code/pull/25248) replaced the busy world’s Node worker and reopened its SQLite checkpoint. [#25259](https://github.com/developing-today/code/pull/25259) covered 63, 64 and 65 days: 17, 17 and 18 active writes including 16 accepted orders, hall 256 accepted, and zero quiet-world writes. | Under [#24502](https://github.com/developing-today/code/issues/24502), compare overlapping orders and another viewer’s map under real transport. Separate local MessagePort evidence from Cloudflare Worker scheduling, browser latency and physical-device behavior. |
| P1 · Recover a real edit after an upgrade | [#24494](https://github.com/developing-today/code/pull/24494) exercised two player builds with the same Checklist module. A version incompatibility was simulated. | Use two different released guest schemas when available. Recover a stored copy the newer guest cannot read. Open it on a clean compatible host. A changed slot and the current edit must both survive a cancelled replacement. |
| P1 · Turn a selected date into one draft | [#24495](https://github.com/developing-today/code/pull/24495) exports only the chosen date from Atlas Notes. A copied file cannot be recalled. | Test a live, revocable offer separately from file import. Revoke between preview and confirmation, then retry a lost confirmation. Require a refusal before import or one durable draft. Never copy the surrounding note. |
| P2 · Fill missing app checks | [#24489](https://github.com/developing-today/code/pull/24489) raised historical app and host coverage from 157 to 196 of 858. A compiled guest can still have a broken mobile interface. | Partition the remaining 662 pairs by host. Run actual user tasks on each candidate, checking a visible result, refusal, reset and return to the directory. Keep historical receipts separate from the release verdict under [#24400](https://github.com/developing-today/code/issues/24400). |

### Native 128-seat repeat

The [first repeat](https://github.com/dezren39/fleet/actions/runs/49175010252/job/151274402268) and the [deadline-stage repeat](https://github.com/dezren39/fleet/actions/runs/49177579282/job/151282571704) each ran the same 128 seats at 512 inputs/s three times. Each pass committed and recovered 5,120 inputs and verified 655,360 in-process deliveries.

| Pass | Late inputs | Already late at send | Became late after send | Peak overdue slots | Slot-to-last-receiver p99 |
| --- | ---: | ---: | ---: | ---: | ---: |
| First 1 | 189 | Not measured | Not measured | 145 | 194 ms |
| First 2 | 566 | Not measured | Not measured | 254 | 440 ms |
| First 3 | 165 | Not measured | Not measured | 148 | 200 ms |
| Staged 1 | 11 | 8 | 3 | 6 | 0.918 ms |
| Staged 2 | 1 | 0 | 1 | 0 | 0.889 ms |
| Staged 3 | 0 | 0 | 0 | 0 | 0.790 ms |

The later counters cannot retrospectively classify the first run. A late send may reflect spillover from earlier work as well as wake-up scheduling. The next measurement should hold the guest, runner class, journal mode, and offered rate fixed, record dispatch, append and send-to-receiver timing, and repeat on a second runner before interpreting differences. Report complete delivery and deadline misses separately. This does not support raising the seat cap.

### Acknowledgment and receiver timing

Two separate GitHub-hosted jobs ran the [same instrumented commit](https://github.com/developing-today/code/pull/25374) on the same Ubuntu runner image. Each used 128 seats, 512 offered inputs/s, and the same journal mode. Per pass, all 5,120 inputs were recovered and all 655,360 in-process deliveries were verified.

| Pass | Late before send | Late at acknowledgment | Late during receiver drain | Slot-to-last-receiver p99 |
| --- | ---: | ---: | ---: | ---: |
| [First run](https://github.com/dezren39/fleet/actions/runs/49204231724/job/151368671361) 1 | 644 | 13 | 0 | 386.763 ms |
| First 2 | 139 | 3 | 0 | 118.929 ms |
| First 3 | 369 | 7 | 0 | 396.079 ms |
| [Matched repeat](https://github.com/dezren39/fleet/actions/runs/49205821081/job/151373858288) 1 | 324 | 3 | 0 | 246.942 ms |
| Repeat 2 | 36 | 4 | 1 | 1.216 ms |
| Repeat 3 | 288 | 2 | 1 | 405.003 ms |

In these six passes, 1,800 of 1,834 misses were already late before send. That does not identify the cause: the sequential driver can inherit delays from past acknowledgments, receiver work, or host scheduling. Separate the open-loop clock from submission and observe queue wait, acknowledgment, and drain on the same event timeline before diagnosing the actor. Keep the 256-seat cap; these are not network or production capacity measurements.

### Independent slot clock

A [paired test](https://github.com/developing-today/code/pull/25391) compared the existing sequential driver with a dedicated slot clock and a bounded queue. Both modes used 128 seats and 512 offered inputs/s. Each pass recovered all 5,120 inputs and verified 655,360 deliveries.

| Exact-head Fleet pair | Sequential misses | Independent misses | Slot-to-last-receiver p99, sequential / independent |
| --- | ---: | ---: | ---: |
| [First](https://github.com/dezren39/fleet/actions/runs/49208180213/job/151381435674) | 446 | 19 | 379.549 / 1.038 ms |
| [Repeat](https://github.com/dezren39/fleet/actions/runs/49210378541/job/151388497343) | 0 | 0 | 0.945 / 0.983 ms |

In the first independent pass, 17 misses arose before submission, despite no offer being late at the independent clock; two more were late at acknowledgment. In the repeat neither mode missed a deadline. The new instrument can separate clock drift from time waiting to submit, but the apparent improvement did not repeat. Compare both modes again with alternating run order and recorded runner contention, without raising the seat cap.

### Continuing cross-host work

| Order | User task | Evidence and next decision |
| ---: | --- | --- |
| 1 | Reopen a graded card without revealing a revoked answer | [#24395](https://github.com/developing-today/code/pull/24395) transfers a quotation. [#24436](https://github.com/developing-today/code/pull/24436) adds reader-scoped review and progress. Use the [orchard fixture](five-year-roadmap.md#one-fixture-for-the-first-month) in a native window under [#24341](https://github.com/developing-today/code/issues/24341). Compare the grade before and after revocation, replacing the source with identical text, then going offline. No background plaintext copy. |
| 2 | Carry just the date into a meeting | [#24435](https://github.com/developing-today/code/pull/24435) distinguishes local time and UTC. [#24442](https://github.com/developing-today/code/pull/24442) covers editable drafts and local receipts. Under [#22595](https://github.com/developing-today/code/issues/22595), extend the [date file](https://github.com/developing-today/code/pull/24495) to a live offer and withdraw it while the destination is open. Require one saved draft or an explicit refusal and keep the original note intact. |
| 3 | Trust the app shown on a phone | Start with the [release census](https://github.com/developing-today/code/pull/24411), then exercise the [portable apps](https://github.com/developing-today/code/pull/24443). Repeat [the Checklist upgrade check](https://github.com/developing-today/code/pull/24494) across different guest releases. Compare the next action with the old guest. Under [#24370](https://github.com/developing-today/code/issues/24370), repeat [interrupted replies](https://github.com/developing-today/code/pull/24392) and [quiet account changes](https://github.com/developing-today/code/pull/24440) on physical Android and iOS. Keep production reads separate from isolated writes. |
| 4 | Resume when the receiving process dies | [#28634](https://github.com/developing-today/code/pull/28634) connects Chromium and WebKit to an abruptly replaced receiving fixture. They retried the same attempt and the restored journal contained one durable receipt. The fixture uses a loopback mailbox, not the production browser transport. Exercise the production-equivalent adapter in an isolated environment next. Compare Toolroom's competing checkout under [#22588](https://github.com/developing-today/code/issues/22588) separately. |
| 5 | Resume a duel and identify the first limit | [#24438](https://github.com/developing-today/code/pull/24438) adds a durable test host after [#24391](https://github.com/developing-today/code/pull/24391). Start with [#24475](https://github.com/developing-today/code/pull/24475), which targets process replacement with 2 and 8 WorldService participants. Keep the command tape fixed as the number of rooms increases. Under [#24399](https://github.com/developing-today/code/issues/24399), measure one hot room beside quiet rooms and a reader that reaches transport backpressure. Compare direct and relay paths under [#22088](https://github.com/developing-today/code/issues/22088). |

#### Reproduce the form-receiver check

Dispatch `bash pkgs/id/e2e/form-receiver-check.sh` through Fleet Actions
against the exact candidate ref, using a disposable Linux runner. By default,
it runs Chromium and WebKit and requires a named success marker for each.
Pass one browser name for a focused rerun; that is not a two-browser receipt.
The script uses the lockfile and installs Playwright's browser system
dependencies on the runner. It is intentionally not an automatic check.

The browser creates a real reply frame for a host-issued form and saves its
pending attempt. The fixture kills only its own receiving test process after
one result is durable, reopens the browser profile, and sends that same attempt
to a fresh process. The restored journal must retain exactly one result;
reusing the attempt with different values must be refused. The isolated
loopback bridge does not prove the production transport, offline service
worker scheduling, device-specific behavior, or durability across power loss.

**Before starting from a Drive issue**, use the [source review](proposal-review.md) to identify its actual proposal. In particular, 64 concurrent two-seat duels and one room with 128 participants require different storage and fan-out measurements. Treat [#22839](https://github.com/developing-today/code/issues/22839) and [#22840](https://github.com/developing-today/code/issues/22840) as one measurement. Both transcribe item 11 of the same proposal, IDEA-0517. Reuse [one test](https://github.com/developing-today/code/pull/24487) and leave the native participant cap at 256 until sustained network results justify a change.

## December 12, 2026 priorities

The [twelve-week plan](five-year-roadmap.md#first-twelve-weeks) runs through March 7. Start with a task a person can finish, then reuse its test on a second host. The order below sets program priorities. The [shared example](five-year-roadmap.md#one-fixture-for-the-first-month) gives four owners the same starting data. The [census](#december-12-census) groups all 815 issues by the action to take first. Check the latest review, blockers and Fleet claim before editing. A rank or assignee never grants a lease.

**First independent tasks** are calendar handler selection [#22595](https://github.com/developing-today/code/issues/22595), graph result explanation [#22290](https://github.com/developing-today/code/issues/22290) and a form restart test [#22589](https://github.com/developing-today/code/issues/22589). Reuse a pinned fixture while shared work is in review. In parallel, start the Atlas publisher contract [#20637](https://github.com/developing-today/code/issues/20637) or hosted ingest experiment [#22087](https://github.com/developing-today/code/issues/22087) with isolated data. The two new checks [#24373](https://github.com/developing-today/code/issues/24373) and [#24370](https://github.com/developing-today/code/issues/24370) entered Fleet as tasks 28591 and 28589.

| Order | Outcome and first issue | Existing work to inspect | Next result needed |
| ---: | --- | --- | --- |
| 1 | Give each worker one coherent task [#24373](https://github.com/developing-today/code/issues/24373) | [Drive proposal comparison](#reconcile-source-before-pickup) | Reconcile the source, live issue and existing implementation. Check duplicate titles before editing or assigning. |
| 2 | Study a passage found in Atlas [#24341](https://github.com/developing-today/code/issues/24341) | [#24327](https://github.com/developing-today/code/pull/24327) and the deck v2 records in [#24366](https://github.com/developing-today/code/pull/24366) | Connect passage review to deck v2 in web and egui. Cancel cleanly, revoke before confirm, retry once after restart and inspect the export for retained answer text. |
| 3 | Open Chat and Forum on a phone [#24370](https://github.com/developing-today/code/issues/24370) | [#24337](https://github.com/developing-today/code/pull/24337) and player changes in [#24321](https://github.com/developing-today/code/pull/24321) and [#24331](https://github.com/developing-today/code/pull/24331) | Compare release and roster. Follow a room link, change room, suspend and reconnect. Verify a single reply with the right parent and no draft carried across users. Use isolated writes. |
| 4 | Keep editing through a server outage [#22798](https://github.com/developing-today/code/issues/22798) | [#24323](https://github.com/developing-today/code/pull/24323), [#24339](https://github.com/developing-today/code/pull/24339) and [#24343](https://github.com/developing-today/code/pull/24343) | Kill the process after a committed page. Reopen with durable identity, transfer actual content across devices, refuse the wrong route and return to the primary without duplicate effects. |
| 5 | Know what still opens offline [#21852](https://github.com/developing-today/code/issues/21852) | [#22610](https://github.com/developing-today/code/pull/22610) and the notebook trace | Reopen each selected item after eviction, expiry and two reconnects. Report missing, denied and over-budget items without private metadata. |
| 6 | Send a date to a calendar [#22595](https://github.com/developing-today/code/issues/22595) | [#24316](https://github.com/developing-today/code/pull/24316) | Test zero, one and two handlers. Transfer only the chosen date. Preserve the source draft, offer a portable file and commit at most once. |
| 7 | Explain a search result [#22290](https://github.com/developing-today/code/issues/22290) | [#24320](https://github.com/developing-today/code/pull/24320), [#24365](https://github.com/developing-today/code/pull/24365) and local shelf paging [#24368](https://github.com/developing-today/code/pull/24368) | Follow a link about the card’s source by ID and by ranked hit. Empty hits must stay empty. Revoke after selection. Refuse stale explanations and unauthorized content retrieval. |
| 8 | Keep a save across an offline update [#22280](https://github.com/developing-today/code/issues/22280) | [#24286](https://github.com/developing-today/code/pull/24286), [#24321](https://github.com/developing-today/code/pull/24321) and [#24331](https://github.com/developing-today/code/pull/24331) | Start with the 11 local Save & move apps. Distinguish a bookmarked release from saved progress. Move a checkpoint to a second host and reject incompatible state before replacing anything. |
| 9 | Submit a field form once [#22589](https://github.com/developing-today/code/issues/22589) | [Browser-to-receiver proof](https://github.com/developing-today/fleet/actions/runs/50684851311) | Run the opt-in oracle below for Chromium and WebKit. Use a production-equivalent transport in isolation before claiming hosted recovery. |
| 10 | Revoke warm search access [#20637](https://github.com/developing-today/code/issues/20637) | [#24329](https://github.com/developing-today/code/pull/24329) | Publish grant and epoch together. Bind the source, cover both Worker callers, inspection and purge, and test rollback without epoch reuse. |
| 11 | Reconcile hosted writes [#22087](https://github.com/developing-today/code/issues/22087) | [#24335](https://github.com/developing-today/code/pull/24335) | Repeat both uncertain commit outcomes on disposable hosted Turso. Match native state and receipts, measure rows written and show zero idle writes. |
| 12 | Recover the archived calculator [#22587](https://github.com/developing-today/code/issues/22587) | [#24328](https://github.com/developing-today/code/pull/24328) | Reopen on a clean offline host and an independent second host. Compare the tape, memory and next result. Preserve the original bytes. |
| 13 | Resolve two offline loans [#22588](https://github.com/developing-today/code/issues/22588) | [#24340](https://github.com/developing-today/code/pull/24340) | Persist checkout and show a conflict before resolution. Preserve a borrower-free availability export. NFC [#21845](https://github.com/developing-today/code/issues/21845) still depends on Android [#7938](https://github.com/developing-today/code/issues/7938). |
| 14 | Review the same deck in three Rust GUIs [#22770](https://github.com/developing-today/code/issues/22770) | [#22814](https://github.com/developing-today/code/pull/22814), [#22791](https://github.com/developing-today/code/pull/22791) and [Slint verification](https://github.com/developing-today/code/issues/22770#issuecomment-7648319320) | Check the existing branch first. Compare keyboard focus, grade, restore and a denied answer using identical guest bytes. |
| 15 | Resume a disconnected duel [#22088](https://github.com/developing-today/code/issues/22088) | [#24346](https://github.com/developing-today/code/pull/24346) and peer equivalence [#22076](https://github.com/developing-today/code/issues/22076) | Interrupt between player orders and compare both views against an uninterrupted checkpoint. Keep hidden state private. |
| 16 | Separate export cost from query cost [#24344](https://github.com/developing-today/code/issues/24344) | [#24325](https://github.com/developing-today/code/pull/24325) and dense export [#24351](https://github.com/developing-today/code/pull/24351) | Verify full state before testing checkpoint intervals. Interrupt between checkpoints and prove the same result after replay. |
| 17 | Compare group membership queries [#24348](https://github.com/developing-today/code/issues/24348) | [#24359](https://github.com/developing-today/code/pull/24359) | Vary group count separately from cache reuse. Record build, query, churn and total tick time before proposing a new index. |
| 18 | Switch a million-bird flock smoothly [#22829](https://github.com/developing-today/code/issues/22829) | [#24330](https://github.com/developing-today/code/pull/24330) and [measured trade-offs](native-platform-experiments.md#december-12-results) | Measure visible pauses and time until the requested engine takes over on a physical display. Keep synchronous switching available. |

### Parallel work after the first check

- **Graph and storage.** Keep [#22254](https://github.com/developing-today/code/issues/22254) ahead of resumable content retrieval [#22258](https://github.com/developing-today/code/issues/22258). Compare [#22047](https://github.com/developing-today/code/issues/22047) with [#22904](https://github.com/developing-today/code/issues/22904) before widening the local query language. Connect [#23012](https://github.com/developing-today/code/issues/23012) to a second Roc consumer. Coordinate [#22862](https://github.com/developing-today/code/issues/22862) with the current [#22076](https://github.com/developing-today/code/issues/22076) worker. Use [#22018](https://github.com/developing-today/code/issues/22018) and [#22932](https://github.com/developing-today/code/issues/22932) for seeded disconnects with a repeatable failure trace.
- **Hosts and engines.** Use exact case coverage [#24121](https://github.com/developing-today/code/pull/24121) under [#21467](https://github.com/developing-today/code/issues/21467). Replay physics [#22773](https://github.com/developing-today/code/issues/22773) against each solver’s own history. Pair [#22772](https://github.com/developing-today/code/issues/22772) and [#22774](https://github.com/developing-today/code/issues/22774) with a physical GPU and an independent component consumer respectively. Apply [#24196](https://github.com/developing-today/code/pull/24196) under [#21853](https://github.com/developing-today/code/issues/21853) only to signed ECS measurements. Use the [existing scalar Reef Rush core](https://github.com/developing-today/code/pull/23806) in [#23605](https://github.com/developing-today/code/issues/23605) to compare 4,096 agents across presenters before adding acceleration.
- **Devices.** Require real input for tilt [#21844](https://github.com/developing-today/code/issues/21844), switch and braille [#22577](https://github.com/developing-today/code/issues/22577), terminal [#22755](https://github.com/developing-today/code/issues/22755) and wearable [#22596](https://github.com/developing-today/code/issues/22596). The watch codec [#24298](https://github.com/developing-today/code/pull/24298) is a starting point. For ESP32, prove MQTT transport [#22128](https://github.com/developing-today/code/issues/22128) separately from rotary hardware [#13647](https://github.com/developing-today/code/issues/13647). Review Godot [#22398](https://github.com/developing-today/code/pull/22398) and TV companion [#23340](https://github.com/developing-today/code/pull/23340) before claiming [#21847](https://github.com/developing-today/code/issues/21847) or [#22594](https://github.com/developing-today/code/issues/22594).
- **Patches and research.** Carry the recovery distinction from [#24349](https://github.com/developing-today/code/pull/24349) into the restart test. [#24354](https://github.com/developing-today/code/pull/24354) and [#24355](https://github.com/developing-today/code/pull/24355) landed Drive audits, and [#24356](https://github.com/developing-today/code/pull/24356) clarified one-shot reads. Keep the historical evidence gap in [the original test batch](https://github.com/developing-today/code/issues/21054#issuecomment-7636710028) separate. Reconcile [#20788](https://github.com/developing-today/code/issues/20788) and [#21513](https://github.com/developing-today/code/issues/21513) with the existing [inventory](research-idea-inventory.md) before filing more follow-ups.

## Try the current implementations

- [Atlas Notes](https://github.com/developing-today/code/blob/main/pkgs/id/apps/atlas-notes/README.md#copy-and-reopen-a-passage) supports two current notes of up to 1,024 UTF-8 bytes each. Use non-sensitive practice text. Files are plaintext and local users can choose either demo account. A copied citation includes the selected words and context. Revoking access blocks reopening and cannot erase a copy.
- [The peer notebook](https://github.com/developing-today/code/blob/main/pkgs/id/crates/id-client/examples/notebook.rs) runs from `pkgs/id` with `cargo run --locked -p id-client --example notebook -- --interactive --restart-offline`. Signed references travel over Iroh. The rehearsal reopens the local journal in the same process and copies verified blob data locally.
- [Toolroom](https://github.com/developing-today/code/pull/24340) uses synthetic loans. Reloading clears the desk. The exported availability card is a snapshot, separate from the working app.
- [Semantic Desk](https://github.com/developing-today/code/blob/main/pkgs/id/examples/roc-semantic-desk/README.md) opens trusted local Wasm modules. F6 switches apps and clears pending input. Guest state lasts for this process.
- [Live flight](https://github.com/developing-today/code/blob/main/pkgs/id/examples/flock-view/README.md) and the [native window](https://github.com/developing-today/code/blob/main/pkgs/id/examples/flock-lab/README.md) share Roc steering. [Flight Bench](https://github.com/developing-today/code/blob/main/pkgs/id/examples/flock-view/gpu/README.md) replays recorded commands. Enable **Draw one tick per frame** for display timing. Compare with the [matched CPU samples](https://github.com/developing-today/code/blob/main/pkgs/id/examples/flock-lab/MATCHED.md) and [experiment guide](native-platform-experiments.md).
- [Save & move](https://github.com/developing-today/code/pull/24321) checks size, app, version, checksum and a restore in a separate guest before replacing local state. Use trusted files. A local save can retain past edits in plaintext. Start with Unit Price or Savings Goal.
- [Loomdeep](https://github.com/developing-today/code/tree/main/pkgs/id/apps/loomdeep) uses the same Roc update for solo play and duels. Its local save and World orders are separate paths.
- [Offline departures](https://github.com/developing-today/code/blob/main/pkgs/id/crates/id-core/examples/gtfs_stop_board.rs) offers a self-contained HTML view from a bounded schedule. Distinguish missing coverage from an empty schedule.

## December 12 census

At 20:43 UTC the [saved census](evidence/pickup-census-2026-12-12.json) covered **815 open issues** across 19 pages of 1,362 repository issues. The [December 11 census](evidence/pickup-census-2026-12-11.json) had 502. Of those, 470 were still open and 32 had closed. The 345 additions include 317 Drive suggestions. This change mostly reflects newly visible proposals. Compare the [earlier order](https://github.com/developing-today/code/blob/555ed9b3825e15ab48ca940252646ac366155936/pkgs/id/book/research/ordered-pickup.md) before interpreting growth.

| What to do first | Count |
| --- | ---: |
| [Check the queue and current work](#candidate-for-claim-check) | 633 |
| [Review an existing branch, task or status signal](#review-ownership-or-pr) | 30 |
| [Pick an epic’s child](#start-with-a-child) | 16 |
| [Check a park, block or hold](#recheck-hold) | 46 |
| [Resolve a linked prerequisite](#resolve-prerequisite-first) | 26 |
| [Reconcile conflicting scope or repeated titles](#reconcile-source-before-pickup) | 64 |

Membership includes 463 issues under the four program labels, continuing items, inventory references, selected roadmap work, program hubs and children, ID title or path matches and open local blockers. The Drive pass checked open issues updated since December 11 at 21:00 UTC for a producer header naming a suggested issue file. It found 174 from [#20788](https://github.com/developing-today/code/issues/20788), 134 from [#21513](https://github.com/developing-today/code/issues/21513), seven from [#20791](https://github.com/developing-today/code/issues/20791) and two from [#20789](https://github.com/developing-today/code/issues/20789). **315 of the 317 lacked all four program labels.** Titles and source matches are leads for review. Verify against existing issues, code and evidence before beginning work.

Classify conflicts first, then open blockers, parks or holds, trackers, review signals and all remaining work. Within a group, high-priority bugs lead, followed by the product sequence, remaining high priorities, ordinary work and low priorities. Ties use previous rank and issue number. The saved data records overlapping signals. The snapshot excludes prose-only dependencies and cannot establish live ownership.

## Candidate for claim check

633 issues.

| Rank | Issue | Work | Open prerequisites |
| ---: | --- | --- | --- |
| 1 | [#22595](https://github.com/developing-today/code/issues/22595) | id(interop): open a typed selection in a second app with a reversible handoff | — |
| 2 | [#22290](https://github.com/developing-today/code/issues/22290) | id: explain a graph result end to end (IDEA-0230) | — |
| 3 | [#22589](https://github.com/developing-today/code/issues/22589) | id(apps): collect offline field forms and reconcile interrupted submissions | — |
| 4 | [#20637](https://github.com/developing-today/code/issues/20637) | atlas-search: thread tenant and policy epoch from REST and MCP callers into the bounded cache | — |
| 5 | [#22087](https://github.com/developing-today/code/issues/22087) | id: port ingest semantics onto the Turso row layer as an EventStoreBackend (IDEA-0030) | — |
| 6 | [#22588](https://github.com/developing-today/code/issues/22588) | id(apps): lend and return shared equipment by typed code, QR or NFC | — |
| 7 | [#22088](https://github.com/developing-today/code/issues/22088) | id: roc-defined multiplayer worlds (IDEA-0031) | — |
| 8 | [#22829](https://github.com/developing-today/code/issues/22829) | id(sim): bound the visible pause when switching a live million-bird flock between hosts | — |
| 9 | [#22772](https://github.com/developing-today/code/issues/22772) | id(sim): qualify a WebGPU flock kernel with bounded memory and CPU fallback | — |
| 10 | [#22774](https://github.com/developing-today/code/issues/22774) | id(roc): compare a core Wasm guest and typed component façade for one bounded tick plan | — |
| 11 | [#21467](https://github.com/developing-today/code/issues/21467) | id(conformance): 6-suite Platform Conformance Test Kit (id-platform-conformance) and id world test-matrix app shortfall runner | — |
| 12 | [#21844](https://github.com/developing-today/code/issues/21844) | id(input): tilt-to-navigate across Android and web with an optional gyroscope provider (IDEA-0660) | — |
| 13 | [#22577](https://github.com/developing-today/code/issues/22577) | id(accessibility): prove one app workflow with OS switch scanning and a refreshable braille display | — |
| 14 | [#21853](https://github.com/developing-today/code/issues/21853) | id(caps): expose measured ECS workload classes through signed platform preflight (IDEA-0528) | — |
| 15 | [#22128](https://github.com/developing-today/code/issues/22128) | id: mQTT device bridge id.device.v1 (IDEA-0075) | — |
| 16 | [#22596](https://github.com/developing-today/code/issues/22596) | id(presenters): reopen one permitted checklist item from a Wear OS tile or watchOS complication | — |
| 17 | [#22254](https://github.com/developing-today/code/issues/22254) | id: a real event and blob access policy for shared knowledge (IDEA-0188) | — |
| 18 | [#22258](https://github.com/developing-today/code/issues/22258) | id: bitTorrent-style chunk retrieval for large graph objects (IDEA-0191) | — |
| 19 | [#22047](https://github.com/developing-today/code/issues/22047) | id: sQL/PGQ graph query as a capability boundary (IDEA-0003) | — |
| 20 | [#22018](https://github.com/developing-today/code/issues/22018) | feat(id): add id-netsim deterministic multiplayer network and crashable-storage fault simulator | — |
| 21 | [#22932](https://github.com/developing-today/code/issues/22932) | Add turmoil deterministic partition-and-heal integration tests for ID peer sync | — |
| 22 | [#22862](https://github.com/developing-today/code/issues/22862) | design(id-sync): specify hosted/native bridge sync semantics and Workers rendezvous/relay with self-host parity | — |
| 23 | [#23012](https://github.com/developing-today/code/issues/23012) | feat(roc-sdk): ship typed id-graph and id-journal Roc packages with id schema gen-roc codegen (R3) | — |
| 24 | [#21054](https://github.com/developing-today/code/issues/21054) | Land or close the 75-PR spec-gen &#96;test(...)&#96; draft pile with landing verification | — |
| 25 | [#22755](https://github.com/developing-today/code/issues/22755) | verify(id): smoke kitty keyboard negotiation on real terminals | — |
| 26 | [#24358](https://github.com/developing-today/code/issues/24358) | id: include roc-text-counter in the bytes-per-frame baseline | — |
| 27 | [#22296](https://github.com/developing-today/code/issues/22296) | id: full-fidelity knowledge interchange and export (IDEA-0234) | — |
| 28 | [#21984](https://github.com/developing-today/code/issues/21984) | feat(id): generate typed Roc CapReq/CapResult capability modules from PROVIDER_REGISTRY in platform composer | — |
| 29 | [#22035](https://github.com/developing-today/code/issues/22035) | feat(id): streaming IDBUNDLE/2 binary archive format, online whole-node id backup/restore CLI, redb compaction, and stale lock/FD hygiene | — |
| 30 | [#21460](https://github.com/developing-today/code/issues/21460) | feat(graph): GraphSub v1 live subscriptions with causal watermarks, credit backpressure, and capability-cohort coalesced fan-out | — |
| 31 | [#21470](https://github.com/developing-today/code/issues/21470) | id: design &amp; implement unified Jini-style distributed leasing (id-lease) across capabilities, grants, sessions, and namespaces | — |
| 32 | [#21498](https://github.com/developing-today/code/issues/21498) | feat(id-caps): operator-chosen &#91;storage.needs&#93;, isolated fs.scoped (cap-std/openat2), fs.host.explicit, and compound FS+HTTP disclosure | — |
| 33 | [#21508](https://github.com/developing-today/code/issues/21508) | feat(id-store): generalized petnames, multi-upstream namespace resolver chains, Jini-leased bindings, UTS #39 confusables, and anti-hijack diffing | — |
| 34 | [#21519](https://github.com/developing-today/code/issues/21519) | feat(graph): wire GraphQueryIR onto GraphIndex with authority-bound KeysetCursorV2 and retraction table | — |
| 35 | [#21527](https://github.com/developing-today/code/issues/21527) | feat(caps): unify IdCapChain v2 and id-willow/v1 profile (Meadowcap 3D areas + delegation.rs + 4-layer distributed revocation) | — |
| 36 | [#21548](https://github.com/developing-today/code/issues/21548) | feat(sync,worlds): canonical wire-invariant envelope (ID-ENV/1) over #5808 postcard schema with signed asymmetric reply_route | — |
| 37 | [#21455](https://github.com/developing-today/code/issues/21455) | feat(id-apps): Starter Conformance Library Slice 3 — Hidden-Information Card &amp; Deduction Games (Poker, Hearts, Spades, Bridge, Hanabi, Codenames, Solitaire, Battleship, Liar's Dice) | — |
| 38 | [#21983](https://github.com/developing-today/code/issues/21983) | feat(id): platform-enforced Asset Slot Contract and 3-scope visibility rules (local-only, opt-in-peers, world-broadcast) | — |
| 39 | [#21985](https://github.com/developing-today/code/issues/21985) | feat(id): add Plaza ABI v2 per-viewer projections (view_for, layout_for, records_for) and opaque Secret(a) | — |
| 40 | [#21986](https://github.com/developing-today/code/issues/21986) | feat(id): pure Roc graph-query, live-subscription, and linked-list journal SDK (id-graph, id-journal) + schema codegen | — |
| 41 | [#21990](https://github.com/developing-today/code/issues/21990) | feat(id): upgrade Roc toolchain pin to 0.1.0 and activate plaza_abi_version negotiation + binary ABI v2 | — |
| 42 | [#22003](https://github.com/developing-today/code/issues/22003) | perf(id-worlds): waiter-coalescing zero-loss group commit and O(1)-memory streaming journal compaction | — |
| 43 | [#22004](https://github.com/developing-today/code/issues/22004) | perf(id-worlds): add isolated RuntimeProfile::PooledHubV1 engine pool (PoolingAllocationConfig, memory_init_cow=true, turn hibernation) | — |
| 44 | [#22017](https://github.com/developing-today/code/issues/22017) | feat(id): packaged ticket-based friend hosting flow (id share / id join + QR + dumb-relay fallback) | — |
| 45 | [#22045](https://github.com/developing-today/code/issues/22045) | id: capability model: requested vs discovered-used sets (IDEA-0001) | — |
| 46 | [#22046](https://github.com/developing-today/code/issues/22046) | id: iD core v1: app model and minimum capabilities (IDEA-0002) | — |
| 47 | [#22048](https://github.com/developing-today/code/issues/22048) | id: the provider registry and declaration lifecycle (IDEA-0004) | — |
| 48 | [#22049](https://github.com/developing-today/code/issues/22049) | id: accept-all ingest with writer-set views as the trust model (IDEA-0005) | — |
| 49 | [#22059](https://github.com/developing-today/code/issues/22059) | id: writer sets v2: view-as-object and set algebra (IDEA-0008) | — |
| 50 | [#22060](https://github.com/developing-today/code/issues/22060) | id: namespace resolution contract (IDEA-0009) | — |
| 51 | [#22064](https://github.com/developing-today/code/issues/22064) | id: pin the guest/library profile (#5955) (IDEA-0010) | — |
| 52 | [#22070](https://github.com/developing-today/code/issues/22070) | id: store port boundaries: separate ports per store kind, no flattening (IDEA-0014) | — |
| 53 | [#22075](https://github.com/developing-today/code/issues/22075) | id: residency framework: declarations, evidence, enforcement (IDEA-0020) | — |
| 54 | [#21464](https://github.com/developing-today/code/issues/21464) | id(caps): honest platform specialization declarations (id.specialization-manifest.v1) and 4-transport pre-connect API | — |
| 55 | [#21537](https://github.com/developing-today/code/issues/21537) | id(render): design and implement semantic/2 cross-platform component kinds (12 portable components + 7-platform degradation) | — |
| 56 | [#22593](https://github.com/developing-today/code/issues/22593) | id(shell): preserve an unfinished task across fold, resize, split view and surface change | — |
| 57 | [#22591](https://github.com/developing-today/code/issues/22591) | id(apps): triage scanned paperwork through a local inbox with reversible filing | — |
| 58 | [#22104](https://github.com/developing-today/code/issues/22104) | id: hosted edition: Cloudflare Workers equivalence (IDEA-0052) | — |
| 59 | [#22041](https://github.com/developing-today/code/issues/22041) | feat(id): five-stage deprecation lifecycle (RFC 9745/8594), 5-year archival compat shims, and automated standing reflection gate | — |
| 60 | [#21857](https://github.com/developing-today/code/issues/21857) | id: localize one portable checklist across web and terminal with a versioned community overlay (IDEA-0641) | — |
| 61 | [#18632](https://github.com/developing-today/code/issues/18632) | bench(atlas/A6): search latency at fixed recall — monolith vs service fan-out vs D1 | — |
| 62 | [#21539](https://github.com/developing-today/code/issues/21539) | id(caps): implement Capability-Requirement Expression Language (id-cap-expr/1) and RocCap runtime probe ABI | — |
| 63 | [#6276](https://github.com/developing-today/code/issues/6276) | id(phase-14): Hosted worlds &amp; always-on hosting — core topic (research + design) | — |
| 64 | [#2294](https://github.com/developing-today/code/issues/2294) | id: build: grant service — pending-transfer grants (register/vest/void) with control-plane grant records | — |
| 65 | [#5523](https://github.com/developing-today/code/issues/5523) | id: implement Jurisdiction-aware per-user hosted stores (design #2283) | — |
| 66 | [#5685](https://github.com/developing-today/code/issues/5685) | design(id): DoS suite &amp; performance benchmark programme — adversarial CI coverage and per-interface regression gates | — |
| 67 | [#5964](https://github.com/developing-today/code/issues/5964) | id: design: dynamic user functions — server-compiled DLLs, hot-swap into running worlds without world recompile | — |
| 68 | [#6513](https://github.com/developing-today/code/issues/6513) | id: implement Notion importer per #6436 design | — |
| 69 | [#9092](https://github.com/developing-today/code/issues/9092) | impl(atlas-search): search v1 — build-out, Workers fan-out, shard benchmarks, cache policy, second embedder | — |
| 70 | [#10697](https://github.com/developing-today/code/issues/10697) | id(phase-14): hosted worlds v1 P5 — basement-cluster deployment pack | — |
| 71 | [#13411](https://github.com/developing-today/code/issues/13411) | SSO (#9077): GitHub federated login | — |
| 72 | [#13794](https://github.com/developing-today/code/issues/13794) | SAML S2 — conformance: SAMLtest.id validation for the minimal IdP | — |
| 73 | [#14862](https://github.com/developing-today/code/issues/14862) | id-world: Rock checkers and chess with weak AI and id-network multiplayer | — |
| 74 | [#18843](https://github.com/developing-today/code/issues/18843) | id: pre-join world facts surface (IDEA-0479) | — |
| 75 | [#18847](https://github.com/developing-today/code/issues/18847) | id: the six-cliff load-test programme (IDEA-0516) | — |
| 76 | [#19744](https://github.com/developing-today/code/issues/19744) | id: restore routine signed world-surface Chromium and NixOS VM coverage | — |
| 77 | [#20312](https://github.com/developing-today/code/issues/20312) | Android client slice 5 follow-up: relay pan/fling as scroll | — |
| 78 | [#20793](https://github.com/developing-today/code/issues/20793) | Spec-derived test tables for deterministic ID components | — |
| 79 | [#21451](https://github.com/developing-today/code/issues/21451) | feat(graph,web): optional feature-gated id-graphql read/subscription server adapter with capability filtering, AST DoS caps, and pure-Roc client | — |
| 80 | [#21453](https://github.com/developing-today/code/issues/21453) | id-worlds: specify and implement ID-PCAP-v1 Phase Capture and Offline Replay Verifier for L6 Gatherer Pipelines | — |
| 81 | [#21458](https://github.com/developing-today/code/issues/21458) | feat(id-apps): new graph-manipulating app kinds (Live Dashboard, External Creator, Namespace Curator, External Bridge, L6 Tournament Gatherer) | — |
| 82 | [#21477](https://github.com/developing-today/code/issues/21477) | id: add KeyKOS Discreet Factory pre-flight verifier and transitive Sense-Key read-only capability attenuation | — |
| 83 | [#21479](https://github.com/developing-today/code/issues/21479) | id: implement E-style Membrane transitive revocation across embedded sub-worlds and capability bridges | — |
| 84 | [#21481](https://github.com/developing-today/code/issues/21481) | id: define VRChat-style static Performance Rank ceilings and petname-trust-tiered client safety shields | — |
| 85 | [#21488](https://github.com/developing-today/code/issues/21488) | id: design declarative PennMUSH-style boolean admission locks (@lock) and granular @power scopes | — |
| 86 | [#21495](https://github.com/developing-today/code/issues/21495) | id: implement #6015 land/parcel capability domains and LambdaMOO/Habitat world-constitution governance template | — |
| 87 | [#21500](https://github.com/developing-today/code/issues/21500) | feat(id-graph-blas): prototype optional capability-masked GraphAcceleratorPort over Apache-2.0 SuiteSparse:GraphBLAS + LAGraph | — |
| 88 | [#21503](https://github.com/developing-today/code/issues/21503) | feat(id-worlds): add flat-file high-frequency capture to graph-journal batch-ingest bridge | — |
| 89 | [#21506](https://github.com/developing-today/code/issues/21506) | feat(id-store): define generic graph BlobObject (id.blob/v1) with typed lineage links and unified Bao/GC wiring | — |
| 90 | [#21512](https://github.com/developing-today/code/issues/21512) | feat(id-store): implement tiered Parquet + Iceberg cold-history compactor and S3/R2 SQLite Litestream/HTTP-VFS adapters | — |
| 91 | [#21521](https://github.com/developing-today/code/issues/21521) | feat(graph): external typed object/entity/link creation pipeline with open versioned schema registry and AppendAdmission | — |
| 92 | [#21524](https://github.com/developing-today/code/issues/21524) | feat(graph): add bounded stratified Datalog rule surface over GraphQueryIR | — |
| 93 | [#21531](https://github.com/developing-today/code/issues/21531) | feat(sync): implement WGPS Confidential Sync (PIO + 3D-RBSR) on /id-sync/1 and CapTP promise-pipelining stream (/id-captp/1) | — |
| 94 | [#21533](https://github.com/developing-today/code/issues/21533) | feat(web,sync): sender-constrained REST/WS capability gateway (RFC 9421/DPoP), ActivityPub bridge, and plain-web fragment-to-DPoP gateway | — |
| 95 | [#21541](https://github.com/developing-today/code/issues/21541) | id(tui): Kitty graphics fast-path extensions (POSIX SHM t=s, dirty-rect a=f/a=c, sync output ?2026, keyboard CSI &gt; 3 u) and id-companion/1 two-process protocol | — |
| 96 | [#21542](https://github.com/developing-today/code/issues/21542) | id(worlds): two-plane ECS execution, hybrid spatial+graph interest management, zone/instance handoff, and multi-bot scale harness | — |
| 97 | [#21543](https://github.com/developing-today/code/issues/21543) | feat(web): support credentialed remote access on /v1/runs and /v1/sessions/&#42; | — |
| 98 | [#21544](https://github.com/developing-today/code/issues/21544) | feat(web): standardize /api/&#42; and /v1/&#42; REST contracts beyond world routes (RFC 9457 errors, cursor pagination, Idempotency-Key) | — |
| 99 | [#21547](https://github.com/developing-today/code/issues/21547) | feat(caps,worlds): implement outbound ws.connect world capability and net.connect executor | — |
| 100 | [#21549](https://github.com/developing-today/code/issues/21549) | feat(cli,caps): additive &#91;platforms.transport&#93; suitability declarations in app.toml and pre-flight upgrade advisories | — |
| 101 | [#21550](https://github.com/developing-today/code/issues/21550) | feat(id): define id.label/1 moderation labeler protocol and composable Level 4 Roc moderation apps (queues, mute lists, appeals) | — |
| 102 | [#21553](https://github.com/developing-today/code/issues/21553) | feat(id-apps): Starter Conformance Library Slice 4 — Board, Dice &amp; Real-Time Multiplayer Arcade Gap Games | — |
| 103 | [#21732](https://github.com/developing-today/code/issues/21732) | id: implement compound-part lifecycle design (#21484 slices) | — |
| 104 | [#21988](https://github.com/developing-today/code/issues/21988) | feat(id): typed declarative semantic UI, layout, and asset-slot DSL (id-ui v2 replacing stringly-typed Ui.roc) | — |
| 105 | [#21989](https://github.com/developing-today/code/issues/21989) | feat(id): pure Roc deterministic simulation SDK (id-sim-sdk: BitBoard, DenseGrid, SparseSet ECS, fixed-point math) | — |
| 106 | [#21992](https://github.com/developing-today/code/issues/21992) | id-caps: implement 6-level PurityLevel lattice, 58-provider level map, and Dual-Vector World Purity Contract | — |
| 107 | [#21993](https://github.com/developing-today/code/issues/21993) | id-worlds: add isolated DeterminismProfile::StrictV1 engine pool (NaN canonicalization, deterministic SIMD, memory_init_cow=false) in sandbox.rs | — |
| 108 | [#21997](https://github.com/developing-today/code/issues/21997) | id-worlds: implement RuntimeMemoCache (L1-L6 content-ID memoization) with zero-trust verification and singleflight | — |
| 109 | [#21999](https://github.com/developing-today/code/issues/21999) | id-caps / id-cli: declare L5 fetch_allow policy, L2 pinned dep.read closure, and purity_level manifest gate | — |
| 110 | [#22001](https://github.com/developing-today/code/issues/22001) | id-worlds: implement L3 JournalPure nondeterminism capture interceptor and periodic signed checkpoint memoization | — |
| 111 | [#22002](https://github.com/developing-today/code/issues/22002) | benches(id): add world_bench benchmarks for StrictV1 NaN determinism, L1-L6 memoization, and ID-PCAP-v1 | — |
| 112 | [#22006](https://github.com/developing-today/code/issues/22006) | feat(id-sync): thundering-herd-proof namespace resolution (signed snapshots, jittered leases, negative LRU, offline petnames) | — |
| 113 | [#22021](https://github.com/developing-today/code/issues/22021) | feat(id): implement content-addressed bidirectional schema lens runtime (Cambria lineage) | — |
| 114 | [#22023](https://github.com/developing-today/code/issues/22023) | feat(id): add throttled background expand-contract migration runner for multi-TB hubs | — |
| 115 | [#22025](https://github.com/developing-today/code/issues/22025) | feat(id): add KERI pre-rotation commitments, threshold archive-KEK recovery, and guided key-backup/recovery drills | — |
| 116 | [#22027](https://github.com/developing-today/code/issues/22027) | feat(id): replace static AccountQuotas with 6-vector attenuatable, leasable QuotaCap tokens | — |
| 117 | [#22028](https://github.com/developing-today/code/issues/22028) | fix(id-render): remediate WCAG 2.2 AA, UAX #9 BiDi isolation/Trojan-Source, and UAX #29/#11 cell widths | — |
| 118 | [#22030](https://github.com/developing-today/code/issues/22030) | feat(id): support community localization overlays (l10n.bundle/1, Fluent FTL / MF2) as Track B blobs | — |
| 119 | [#22031](https://github.com/developing-today/code/issues/22031) | feat(id): add declarative audio, music, spatial sound, and speech primitives to Ui.roc and id-render | — |
| 120 | [#22032](https://github.com/developing-today/code/issues/22032) | feat(id): implement media.manifest/1 chunked ABR streaming over Bao-tree and CMAF/fMP4 | — |
| 121 | [#22034](https://github.com/developing-today/code/issues/22034) | feat(id): add low-latency QUIC Opus / MoQ live voice transport with mesh-to-SFU scaling | — |
| 122 | [#22039](https://github.com/developing-today/code/issues/22039) | feat(id): upgrade OwnerReport to v2 with pre-flight shortfalls, specialization mix, cost attribution, and PPM privacy | — |
| 123 | [#22078](https://github.com/developing-today/code/issues/22078) | id: first provider family: kv, blob, http.fetch, notify (IDEA-0022) | — |
| 124 | [#22079](https://github.com/developing-today/code/issues/22079) | id: long-term path to decentralised capabilities (OCapN/keyhive direction) (IDEA-0023) | — |
| 125 | [#22081](https://github.com/developing-today/code/issues/22081) | id: speech capabilities family (IDEA-0024) | — |
| 126 | [#22082](https://github.com/developing-today/code/issues/22082) | id: id-client later slices: hosting, remote drive, recovery, phone surfaces, push, presence (IDEA-0026) | — |
| 127 | [#22085](https://github.com/developing-today/code/issues/22085) | id: iD apps on one graph: the unifying epic (IDEA-0029) | — |
| 128 | [#22089](https://github.com/developing-today/code/issues/22089) | id: staged store decomposition: Redis hot store to system of record (IDEA-0032) | — |
| 129 | [#22090](https://github.com/developing-today/code/issues/22090) | id: adapter certification fixture pack (#5814 §7) (IDEA-0033) | — |
| 130 | [#22091](https://github.com/developing-today/code/issues/22091) | id: hot-world sharding escalation ladder (IDEA-0034) | — |
| 131 | [#22092](https://github.com/developing-today/code/issues/22092) | id: scale programme: measured limits at 10x and 100x (IDEA-0035) | — |
| 132 | [#22093](https://github.com/developing-today/code/issues/22093) | id: discovery, registry and federation v1 completion (IDEA-0040) | — |
| 133 | [#22094](https://github.com/developing-today/code/issues/22094) | id: hosted worlds v1 and discovery, then agents in worlds (IDEA-0041) | — |
| 134 | [#22095](https://github.com/developing-today/code/issues/22095) | id: iD/Atlas extensible primitives, federation and namespaces (IDEA-0042) | — |
| 135 | [#22096](https://github.com/developing-today/code/issues/22096) | id: program ecosystem ladder v1: share and fork (IDEA-0043) | — |
| 136 | [#22097](https://github.com/developing-today/code/issues/22097) | id: currencies v1: graph-native and ledger-anchored bindings (IDEA-0044) | — |
| 137 | [#22099](https://github.com/developing-today/code/issues/22099) | id: market and escrow contract with offer safety (IDEA-0045) | — |
| 138 | [#22100](https://github.com/developing-today/code/issues/22100) | id: metered fuel budget lifecycle (IDEA-0046) | — |
| 139 | [#22101](https://github.com/developing-today/code/issues/22101) | id: product lines held behind named triggers (IDEA-0047) | — |
| 140 | [#22102](https://github.com/developing-today/code/issues/22102) | id: program ecosystem v2/v3: gallery, updates, public gallery (IDEA-0049) | — |
| 141 | [#22103](https://github.com/developing-today/code/issues/22103) | id: jurisdiction fenced migration and resumable transfer (IDEA-0050) | — |
| 142 | [#22105](https://github.com/developing-today/code/issues/22105) | id: group encryption and authorization, long term (TODO.md) (IDEA-0054) | — |
| 143 | [#22106](https://github.com/developing-today/code/issues/22106) | id: the #5685 programme as a tiered CI system (IDEA-0055) | — |
| 144 | [#21848](https://github.com/developing-today/code/issues/21848) | feat(id): add a Phaser browser presenter with scene restart and input parity coverage | — |
| 145 | [#21555](https://github.com/developing-today/code/issues/21555) | feat(id): bidirectional Website Equivalents — 3-tier site ingestion + explicit public-anonymous id-platform-html mode | — |
| 146 | [#6312](https://github.com/developing-today/code/issues/6312) | id: Phase 14 — hosted, federated, local-first (plan of record) | — |
| 147 | [#22012](https://github.com/developing-today/code/issues/22012) | feat(id): 4-shape world graduation/evacuation (id world migrate / evacuate) and hosted-worker POST /v1/import parity | — |
| 148 | [#22834](https://github.com/developing-today/code/issues/22834) | feat(id-store): add S3-compatible blob tier behind content_store.rs and cross-namespace journal-reachability GC | — |
| 149 | [#22836](https://github.com/developing-today/code/issues/22836) | docs(id-programme): institutionalise recurring 3m/1y/2y/5y user-expectation reflection memo in aggregation cadence | — |
| 150 | [#22841](https://github.com/developing-today/code/issues/22841) | Spec KeyKOS-style SpaceBank/Meter resource caps and jittered TTLs for id-lease | — |
| 151 | [#22842](https://github.com/developing-today/code/issues/22842) | perf(id-store): measure phase-isolated 10^6-10^7 journal replay times to calibrate checkpoint cadence | — |
| 152 | [#22843](https://github.com/developing-today/code/issues/22843) | Spec /id-captp/1 per-session export-table ceilings and leased live handles | — |
| 153 | [#22848](https://github.com/developing-today/code/issues/22848) | Define shallow-snapshot compaction boundaries for long-lived collaborative text CRDTs | — |
| 154 | [#22852](https://github.com/developing-today/code/issues/22852) | Spec unified World Retention &amp; Shallow-Compaction policy plus CDC packfile layer for recurring id backup | — |
| 155 | [#22853](https://github.com/developing-today/code/issues/22853) | Specify WASI 0.2 WIT world and epoch/fuel preemption budgets for untrusted ID guest components | — |
| 156 | [#22855](https://github.com/developing-today/code/issues/22855) | feat(id-worlds): wire attachment-dispatch live verb/migration/registry persistence and seccomp-confined native Roc tier | — |
| 157 | [#22856](https://github.com/developing-today/code/issues/22856) | docs(id-ops): define per-shape quiet-cost budgets (directory size, backup windows, GC passes) for many small worlds | — |
| 158 | [#22860](https://github.com/developing-today/code/issues/22860) | Add NFSv4-style reboot grace period for leased capability reclamation in ID hubs | — |
| 159 | [#22863](https://github.com/developing-today/code/issues/22863) | feat(id-store,id-graph): maintain VFS/graph projections incrementally from journal diffs and unify live subscription machinery | — |
| 160 | [#22864](https://github.com/developing-today/code/issues/22864) | Add reference-model Proptest stateful harness for ID directory and fold index invariants | — |
| 161 | [#22865](https://github.com/developing-today/code/issues/22865) | feat(id-graph,id-caps): enforce and journal declared per-query capability budgets (rows scanned, fan-out, time) | — |
| 162 | [#22866](https://github.com/developing-today/code/issues/22866) | Adopt RFC 9498 blinded-key zone lookups, DNSSEC dual-signed key rollover, and Unicode UTS #39 skeleton() confusable defense in id.ns.&#42;/v1 | — |
| 163 | [#22867](https://github.com/developing-today/code/issues/22867) | feat(id-sync,id-worlds): implement federation peer trust classes, replication inventory entitlement, and replica phase 5 operator CLI | — |
| 164 | [#22869](https://github.com/developing-today/code/issues/22869) | Bound read-transaction lifetimes in embedded SQLite WAL and CoW B-tree query handlers | — |
| 165 | [#22870](https://github.com/developing-today/code/issues/22870) | design(id-store): specify hosted journal fan-out projection with consumer-group cursors and evaluate broker-class log transports | — |
| 166 | [#22872](https://github.com/developing-today/code/issues/22872) | feat(id-core): implement portable id:// URI scheme parser, formatter, and per-namespace handler encodings | — |
| 167 | [#22893](https://github.com/developing-today/code/issues/22893) | Unified BridgeEnvelopeAdapter trait and capability-handle isolation for external protocol bridges | — |
| 168 | [#22894](https://github.com/developing-today/code/issues/22894) | feat(id-cli,id-worlds): execute and bind discovered app manifests (resources.files, program.source, route confinement) | — |
| 169 | [#22895](https://github.com/developing-today/code/issues/22895) | fix(id): enforce cumulative artifact byte ceiling on MediaStream::push_frame before buffering | — |
| 170 | [#22896](https://github.com/developing-today/code/issues/22896) | feat(id-sync,id-core): enforce comms abuse refusal contract, waiting-pool Sybil total cap, and guest-burn per-account quotas | — |
| 171 | [#22897](https://github.com/developing-today/code/issues/22897) | Enforce HLC max_offset clock-drift quarantine on incoming ID sync envelopes | — |
| 172 | [#22898](https://github.com/developing-today/code/issues/22898) | RFC 5545 iCalendar golden recurrence-set conformance vectors (cal-personal / cal-shared) | — |
| 173 | [#22900](https://github.com/developing-today/code/issues/22900) | feat(id): implement permission UX pre-connect disclosure, broadening/revocation oracle, and local authority decision records | — |
| 174 | [#22901](https://github.com/developing-today/code/issues/22901) | Standardize 16 KiB Bao outboard trees and private world-salted AEAD split in id.blob/v1 | — |
| 175 | [#22903](https://github.com/developing-today/code/issues/22903) | feat(id-caps): complete platform conformance kit fixture corpus and self-certification report format | — |
| 176 | [#22904](https://github.com/developing-today/code/issues/22904) | feat(id-caps,graph): enforce SQL/PGQ capability boundaries, wire graph reads to ceiling_audit, and add NI-1 non-interference suite | — |
| 177 | [#22905](https://github.com/developing-today/code/issues/22905) | Document transactional SQLite FTS5 vs. derived Tantivy index lifecycle for local ID search | — |
| 178 | [#22906](https://github.com/developing-today/code/issues/22906) | PubGrub-style minimal RefusalNode diagnostics and frozen-snapshot runtime probes for pre-flight negotiation | — |
| 179 | [#22907](https://github.com/developing-today/code/issues/22907) | feat(id-caps): detect SpecializationManifest parity drift across sequential PlatformDeclaration epochs | — |
| 180 | [#22908](https://github.com/developing-today/code/issues/22908) | feat(id-worlds,id-caps): enforce remix purity-delta whole-closure re-certification and zero-trust-inheritance gate | — |
| 181 | [#22909](https://github.com/developing-today/code/issues/22909) | feat(id-caps): complete 6-level PurityLevel lattice, &#91;&#91;purity.fetch_allow&#93;&#93;, Embed breach detector, and purity-envelope regression gate | — |
| 182 | [#22910](https://github.com/developing-today/code/issues/22910) | Boundary-tagged salted BLAKE3 redaction sentinels and Wasm NaN canonicalization for ID-PCAP-v1 | — |
| 183 | [#22916](https://github.com/developing-today/code/issues/22916) | feat(roc-composer): generate closed typed CapReq/CapResult capability profiles (R1) and id-term-http-scoped@1 | — |
| 184 | [#22917](https://github.com/developing-today/code/issues/22917) | Add a Nix dockerTools.buildLayeredImage target for reproducible ID relay containers | — |
| 185 | [#22919](https://github.com/developing-today/code/issues/22919) | impl(id-caps,worlds): wire server-generated session capability sets, journaled SessionCapabilityAgreement handshake, and silent-narrowing policy | — |
| 186 | [#22921](https://github.com/developing-today/code/issues/22921) | Per-port storage conformance test suite for id.storage-needs/v1 backends | — |
| 187 | [#22924](https://github.com/developing-today/code/issues/22924) | perf(id-worlds,id-store): implement waiter-coalescing zero-loss group commit, streaming FileJournal compaction, and phase-isolated RSS harness | — |
| 188 | [#22925](https://github.com/developing-today/code/issues/22925) | feat(id-ui,id-shell): publish component translatability catalogue with named degradations and guarantee presence/chat/notes shell services | — |
| 189 | [#22926](https://github.com/developing-today/code/issues/22926) | LEAKPROOF optimization barrier and MAC-bound keyset cursors in GraphQueryIR | — |
| 190 | [#22928](https://github.com/developing-today/code/issues/22928) | chore(id-caps): generate provider-registry crosswalk and enforce catalogue regeneration + cap_class coverage | — |
| 191 | [#22933](https://github.com/developing-today/code/issues/22933) | docs(id): backfill issues/status in idea-inventory.toml for 12 capabilities entries already filed or landed | — |
| 192 | [#22934](https://github.com/developing-today/code/issues/22934) | feat(id-l10n): add decentralized l10n.bundle/1 signed Track B localization overlays (Fluent FTL and Unicode MF2) | — |
| 193 | [#22935](https://github.com/developing-today/code/issues/22935) | design(id-store): resolve prune_entries_tx headers-vs-bodies semantics and enforce causal-cut snapshot retention | — |
| 194 | [#22936](https://github.com/developing-today/code/issues/22936) | Specify pinned vs. floating revision semantics for ID transclusion edges | — |
| 195 | [#22937](https://github.com/developing-today/code/issues/22937) | Unknown-field preservation (BTreeMap&lt;Key, CborValue&gt;) and Cambria-style bidirectional lenses for P2P schema evolution | — |
| 196 | [#22938](https://github.com/developing-today/code/issues/22938) | fix(id): detect and safely clear stale .iroh-serve.lock left by dead process | — |
| 197 | [#22939](https://github.com/developing-today/code/issues/22939) | test(conformance): add Gecko and WebKit conformance drivers and codify test-proven self-hosting interop stance | — |
| 198 | [#22941](https://github.com/developing-today/code/issues/22941) | Content-addressed host-ABI interface digests (Mesa DEFINITIONS pattern) and replayable live-edit history | — |
| 199 | [#22942](https://github.com/developing-today/code/issues/22942) | Space-Scoped FastCDC Pack-File Blob Store and Two-Phase GC Spec | — |
| 200 | [#22945](https://github.com/developing-today/code/issues/22945) | spike(ocapn): run OCapN comparative interop experiment via Glowcap (sturdy refs, pipelining, 3-party handoff) | — |
| 201 | [#22947](https://github.com/developing-today/code/issues/22947) | feat(id-store): build throttled background expand-contract schema migration runner with watermark checkpoints and rollback | — |
| 202 | [#22949](https://github.com/developing-today/code/issues/22949) | impl(id): wire residency evaluator into live send, accept, persist, queue, execute, and retry routes (#5683) | — |
| 203 | [#22950](https://github.com/developing-today/code/issues/22950) | feat(id-core): enforce unified receipt/sign-time contract (#3231), ship signed-record id walk slice (#9106), and reconcile superseded clauses | — |
| 204 | [#22951](https://github.com/developing-today/code/issues/22951) | feat(id-core,id-store): implement boundary evidence/enforcement, derived-visibility reader profiles, and grant-authority persistence | — |
| 205 | [#22954](https://github.com/developing-today/code/issues/22954) | feat(id-directory): add KERI next_key_digest pre-rotation commitments and CONIKS-style observed keyset head consistency | — |
| 206 | [#22955](https://github.com/developing-today/code/issues/22955) | feat(id-groups): implement event-sourced group delegation, named removal modes, keep-by-default content policy, and size warning tiers | — |
| 207 | [#22956](https://github.com/developing-today/code/issues/22956) | AutoNAT Client-Default DHT Discovery with Signed Pointer Records and Subnet Diversity Caps | — |
| 208 | [#22957](https://github.com/developing-today/code/issues/22957) | design(id-store,id-sync): specify private inbox mailbox profile with scoped authority, deposit/read separation, and expiry retention | — |
| 209 | [#22958](https://github.com/developing-today/code/issues/22958) | Distinguish data-coupled Embed vs. viewport-only Embed in id-caps purity lattice evaluation | — |
| 210 | [#22961](https://github.com/developing-today/code/issues/22961) | Structured Concurrency and Cancel-Safety Audit for ID Async Daemons | — |
| 211 | [#22962](https://github.com/developing-today/code/issues/22962) | feat(id-store): implement head-based backlink projections, provenance note forks, and local/cross-store friendly-name resolution | — |
| 212 | [#22963](https://github.com/developing-today/code/issues/22963) | impl(id-directory,id-sync): add signed directory replication, journaled SessionOpened/SessionClosed replay, and per-server key pinning | — |
| 213 | [#22967](https://github.com/developing-today/code/issues/22967) | fix(id-sync,id-store): wire ConflictStore::expire into persisted federation Replica and add concurrent file save reservations | — |
| 214 | [#22968](https://github.com/developing-today/code/issues/22968) | impl(id-worlds): pin guest/library profile (ABI, compiler dialect, app identity, state codec) with incompatibility refusal | — |
| 215 | [#22969](https://github.com/developing-today/code/issues/22969) | Prototype capability-equivalence fan-out coalescing and bounded slow-consumer cutoffs for live queries | — |
| 216 | [#22970](https://github.com/developing-today/code/issues/22970) | CALM Monotonicity Classification and Compact Consensus Boundary Spec | — |
| 217 | [#22971](https://github.com/developing-today/code/issues/22971) | feat(id-core,id-caps): add durable-intent receipt recovery across interrupted effects and TUF-style explicit channel rollback decisions | — |
| 218 | [#22972](https://github.com/developing-today/code/issues/22972) | feat(id-worlds,id-caps): add runtime world memory charge sites, authorised builder/moderator frames, and staged release promotion evidence | — |
| 219 | [#22975](https://github.com/developing-today/code/issues/22975) | feat(id-worlds): implement match attestation and audit v1 (log format, replay validation, mutual concession, offline witness) | — |
| 220 | [#22976](https://github.com/developing-today/code/issues/22976) | feat(id-store,id-cli): build streaming IDBUNDLE/2 whole-world archive format, whole-node backup/restore verbs, and old-bytes import contract | — |
| 221 | [#22977](https://github.com/developing-today/code/issues/22977) | docs(id): backfill issues/status in idea-inventory.toml for 14 identity &amp; sovereignty entries already filed or landed | — |
| 222 | [#22978](https://github.com/developing-today/code/issues/22978) | Add composed-flow disclosure (source_scope -&gt; sink_scope) to pre-flight capability manifests (#14056) | — |
| 223 | [#22979](https://github.com/developing-today/code/issues/22979) | Universal Fallback Inspector and Moldable Custom View Registry for ID Entities | — |
| 224 | [#22982](https://github.com/developing-today/code/issues/22982) | feat(id-worlds): add host restore-drill scheduling/cross-host adoption and 302-surface failure-semantics depth ledger | — |
| 225 | [#22983](https://github.com/developing-today/code/issues/22983) | id-core: admit_canonical classifies UnsupportedVersion and UnsupportedProfile as Malformed instead of Unsupported | — |
| 226 | [#22984](https://github.com/developing-today/code/issues/22984) | Specify ID-ENV/1 protected-vs-unprotected header split and carrier framing boundaries (#5808) | — |
| 227 | [#22985](https://github.com/developing-today/code/issues/22985) | Canonical Wire Format vs. Versioned Local rkyv/bytecheck Index Cache Boundary | — |
| 228 | [#22986](https://github.com/developing-today/code/issues/22986) | feat(id-serve,id-sync): add serve-proxy scheduling/keepalive/resumption (#7569), server-to-server send (#1794), and #5800 §5 receiving caps | — |
| 229 | [#22987](https://github.com/developing-today/code/issues/22987) | feat(id-core,id-store): complete verified fast graph-journal replay (batch verify, checkpoint chains, skip-links, anti-spam index) | — |
| 230 | [#22988](https://github.com/developing-today/code/issues/22988) | Add General Decimal Arithmetic &amp; IXDTF (RFC 9557) conformance vectors for Starter Library calculator and calendar apps (IDEA-0452) | — |
| 231 | [#22989](https://github.com/developing-today/code/issues/22989) | First-Class AccessKit Semantic Tree and Headless Accessibility Assertions | — |
| 232 | [#22990](https://github.com/developing-today/code/issues/22990) | id-core: admit_transport_verified wraps PayloadLength and digest errors in Malformed instead of Payload | — |
| 233 | [#22991](https://github.com/developing-today/code/issues/22991) | feat(id-store): enforce three-tier blob dedup policy, activate hosted R2 physical GC, and add blob re-encryption/residency migration | — |
| 234 | [#22992](https://github.com/developing-today/code/issues/22992) | feat(id-web,id-cli): unify document session-frame parity, emit collab snapshot events, add quote/focus fixtures, and resolve presence.set | — |
| 235 | [#22993](https://github.com/developing-today/code/issues/22993) | Define GatherSnapshot OCI-style manifest and SLSA/in-toto provenance schema for Level 6 pipelines (IDEA-0451) | — |
| 236 | [#22994](https://github.com/developing-today/code/issues/22994) | Split musl Headless Releases from glibc-Pinned / Flatpak Desktop Builds | — |
| 237 | [#22995](https://github.com/developing-today/code/issues/22995) | design(id-sync,media): specify intermittent-signature ephemeral live chains and mesh-to-member-SFU P2P media scaling | — |
| 238 | [#22996](https://github.com/developing-today/code/issues/22996) | feat(id-core,id-store): add journal witness-set handover checkpoints, prefix-pruning tombstones, and fork-proof reconciliation UX | — |
| 239 | [#22999](https://github.com/developing-today/code/issues/22999) | Define declarative world overlay packs (themes, asset slots, localization) decoupled from guest binaries | — |
| 240 | [#23000](https://github.com/developing-today/code/issues/23000) | QUIC Stream Priority Classes and BBR vs. CUBIC Benchmark Harness | — |
| 241 | [#23001](https://github.com/developing-today/code/issues/23001) | feat(id-store): adopt IndexedDB request-batch profile v2 with multi-store atomicity proof and port-v1 conformance wiring | — |
| 242 | [#23002](https://github.com/developing-today/code/issues/23002) | feat(id-ingest): add license detection pipeline, explicit ingest states, enumerated taxonomy, and v1 combination checker | — |
| 243 | [#23003](https://github.com/developing-today/code/issues/23003) | Prototype Parquet + Iceberg manifest export and SQLite WAL/Litestream snapshot adapters for ObjectBucketPort (IDEA-0444) | — |
| 244 | [#23004](https://github.com/developing-today/code/issues/23004) | impl(id): route id-import-atproto, id-import-notion, and id-bridge-irc through AdmissionPipeline and operation-path-inventory | — |
| 245 | [#23006](https://github.com/developing-today/code/issues/23006) | feat(id-store): wire port_adapter public exports, foreign-store conformance harness, and trait-store topic-membership ops | — |
| 246 | [#23007](https://github.com/developing-today/code/issues/23007) | bench(crdt): evaluate pinned Loro, Yrs, and Automerge per content class against representative conflict fixtures | — |
| 247 | [#23008](https://github.com/developing-today/code/issues/23008) | Specify public-key delegated capability chains and journal-replicated revocation tombstones | — |
| 248 | [#23010](https://github.com/developing-today/code/issues/23010) | feat(id-sync,id-core): unify /id-sync/1 handshake with per-call lock range seam and production group-sync initiator | — |
| 249 | [#23011](https://github.com/developing-today/code/issues/23011) | impl(id): require HostedImportAdmission receipt in hosted_ingest::ingest_import (P-ING-05) | — |
| 250 | [#23013](https://github.com/developing-today/code/issues/23013) | Wire AccessKit TreeUpdate lowering and Kitty Graphics capability probes into id-render | — |
| 251 | [#23016](https://github.com/developing-today/code/issues/23016) | feat(id-worlds): complete signed read-replica journal stream (#806) with bounded staged checkpoints (#4630) and dedicated replication authorization | — |
| 252 | [#23017](https://github.com/developing-today/code/issues/23017) | Peritext Mark Expansion Schema and Ephemeral Cursor Awareness Channel | — |
| 253 | [#23018](https://github.com/developing-today/code/issues/23018) | feat(id-sync,atproto): add Bloom-filter tail option for large holder announcements and ATProto live-follow commit-signature verification | — |
| 254 | [#23019](https://github.com/developing-today/code/issues/23019) | Build open-loop HdrHistogram latency benchmark harness for 20 Hz and 60 Hz transport profiles (IDEA-0454) | — |
| 255 | [#23020](https://github.com/developing-today/code/issues/23020) | impl(id): add AdmissionPipeline adapters and inventory rows for id-directory receive, seitan invites, and keyset rotation | — |
| 256 | [#23021](https://github.com/developing-today/code/issues/23021) | AST Region Coverage (cargo-llvm-cov) and Scoped cargo-mutants Checks on Security Boundaries | — |
| 257 | [#23023](https://github.com/developing-today/code/issues/23023) | design(id-trust): specify V4 cross-peer attribution, reputation, and S1.99 claim-log spam rate limits | — |
| 258 | [#23024](https://github.com/developing-today/code/issues/23024) | Define a minimal fixed-capability fantasy-console profile (Framebuffer + Gamepad + ToneSynth + SaveSlot + Step60Hz) (IDEA-0453) | — |
| 259 | [#23025](https://github.com/developing-today/code/issues/23025) | impl(id): inventory and gate implemented id-sync federation slices (b02..b32) and record_store; update stale P-QY-01 | — |
| 260 | [#23026](https://github.com/developing-today/code/issues/23026) | Per-Space Supervision Boundaries and Restart-Intensity Budgets for ID Daemons | — |
| 261 | [#23027](https://github.com/developing-today/code/issues/23027) | feat(id-sync): add FidoNet/QWK store-and-forward offline sync profile (MSGID/SEEN-BY/PATH, .REP replies) over IDBUNDLE and /id-chained-relay/1 | — |
| 262 | [#23028](https://github.com/developing-today/code/issues/23028) | feat(id-worlds,id-caps): add agent standing-population caps/rate budgets (#10052) and evaluate owner-review standing approvals (#6301) | — |
| 263 | [#23029](https://github.com/developing-today/code/issues/23029) | Add self-hostable encrypted relay configuration and direct-upgrade telemetry to Shape 2 iroh tickets (IDEA-0455) | — |
| 264 | [#23030](https://github.com/developing-today/code/issues/23030) | Arrow RecordBatch Interchange and Capability-Scoped DataFusion TableProvider | — |
| 265 | [#23031](https://github.com/developing-today/code/issues/23031) | chore(triage): reconcile contradictory queue/status labels across 11 open issues | — |
| 266 | [#23032](https://github.com/developing-today/code/issues/23032) | feat(id-sync): specify and prototype sub-150ms QUIC Opus / MoQ live audio transport with WebRTC bridge and recording consent | — |
| 267 | [#23033](https://github.com/developing-today/code/issues/23033) | impl(id): wire id-sync envelope_net::answer_frames through AdmissionPipeline and add bypass test (P-ING-02) | — |
| 268 | [#23034](https://github.com/developing-today/code/issues/23034) | Scaffold id-sim deterministic multi-node simulation harness over Tokio turmoil and proptest | — |
| 269 | [#23035](https://github.com/developing-today/code/issues/23035) | OKLCH Design Tokens, WCAG 2.2 AA Clamping, and linebender/color Linear-Light Blending | — |
| 270 | [#23036](https://github.com/developing-today/code/issues/23036) | feat(id-ui): build typed Ui.Node(msg) declarative DSL (R4) and platform-enforced Asset Slot Contract | — |
| 271 | [#23037](https://github.com/developing-today/code/issues/23037) | test(id-worlds): add deterministic Cells (B3/S23 blinker) snapshot, ECS recreation, and stepping fixture | — |
| 272 | [#23038](https://github.com/developing-today/code/issues/23038) | Define capability lease renewal jitter and clock-skew safety margins | — |
| 273 | [#23039](https://github.com/developing-today/code/issues/23039) | impl(id): inventory and gate id-worlds import/replication/intent/registry ingress and audit id-events event_sync/graph_admission | — |
| 274 | [#23040](https://github.com/developing-today/code/issues/23040) | CI: Add cargo-deny license/advisory gate and CycloneDX release SBOM + OpenVEX attachment | — |
| 275 | [#23041](https://github.com/developing-today/code/issues/23041) | test(id-web): add browser QuotaExceeded/eviction/relaunch proofs and self-hosted adapter-only protocol parity check (#9087) | — |
| 276 | [#23043](https://github.com/developing-today/code/issues/23043) | Specify hermetic action-digest inputs for ID incremental build caching | — |
| 277 | [#23044](https://github.com/developing-today/code/issues/23044) | Networking: Publish HTTPS/SVCB DNS records and evaluate ECH on shared ID gateways/relays | — |
| 278 | [#23045](https://github.com/developing-today/code/issues/23045) | feat(id-web): add per-document collaboration sessions with graceful conflict handling and old-version GC | — |
| 279 | [#23046](https://github.com/developing-today/code/issues/23046) | impl(id): add operation-path-inventory rows and admission alignment for hosted-worker blobs/migration, hosted_binding, currency gateways, and id-pg | — |
| 280 | [#23047](https://github.com/developing-today/code/issues/23047) | feat(roc-toolchain,plaza-abi): upgrade pin to Roc 0.1.0, negotiate plaza_abi_version(), and add Postcard/CBOR host codec (R6) | — |
| 281 | [#23048](https://github.com/developing-today/code/issues/23048) | Spec bounded Kitty t=s SHM frame ring, orphan reaper, and Zone-3 escape allowlist for id-tui-shell | — |
| 282 | [#23049](https://github.com/developing-today/code/issues/23049) | design(id-web): evaluate capability-filtered GraphQL read surface (graphql-transport-ws) and document per-protocol latency budgets | — |
| 283 | [#23051](https://github.com/developing-today/code/issues/23051) | rfc(roc-upstream): draft upstream proposals for roc inspect --json and exploratory effect-row granularity (R7) | — |
| 284 | [#23052](https://github.com/developing-today/code/issues/23052) | Spec RFC 9381 ECVRF showdown proofs for Tier A view_for games and WASM-4 conformance harness | — |
| 285 | [#23054](https://github.com/developing-today/code/issues/23054) | feat(id-worlds): report operator capacity honesty (distance-to-cap forecasts for members, storage, and fan-out) | — |
| 286 | [#23055](https://github.com/developing-today/code/issues/23055) | Security: Design unified Signer trait and multi-device recovery UX for TPM 2.0 / YubiKey PIV / FIDO2 keys | — |
| 287 | [#23058](https://github.com/developing-today/code/issues/23058) | feat(id-caps,id-worlds): implement Level 2 pinned CA dependency closure (dep.read) and URL-import hash verification | — |
| 288 | [#23059](https://github.com/developing-today/code/issues/23059) | Storage/CRDT: Define snapshot compaction cadence and tombstone-GC policy for long-lived collaborative documents | — |
| 289 | [#23060](https://github.com/developing-today/code/issues/23060) | ops(mail-worker): bootstrap protected mail-worker-production GitHub environment and CLOUDFLARE_ACCOUNT_ID secret | — |
| 290 | [#23061](https://github.com/developing-today/code/issues/23061) | feat(id-worlds,id-caps): implement quote/reserve/settle fuel lifecycle, versioned host metering schedule, and Tier 2 cache charging | — |
| 291 | [#23062](https://github.com/developing-today/code/issues/23062) | Spec waiter-coalesced group commit, bounded read-txn lifetimes, and Bao outboard R2/B2 offload | — |
| 292 | [#23063](https://github.com/developing-today/code/issues/23063) | CI/Perf: Add deterministic iai-callgrind PR benchmarks for core pkgs/id CPU hot paths | — |
| 293 | [#23064](https://github.com/developing-today/code/issues/23064) | feat(id-cli,hosted-worker): implement 4-shape hosting contract (friend-by-ticket, id world migrate/evacuate, WorldMoved host succession, POST /v1/import) | — |
| 294 | [#23066](https://github.com/developing-today/code/issues/23066) | Enforce monotonic PhysicalKey(locator, g+1) and tenant-keyed dedup fence before enabling physical blob deletion | — |
| 295 | [#23068](https://github.com/developing-today/code/issues/23068) | feat(hosted-worker): implement peer/hosted differential equivalence suite and Cloudflare Workers/DO peer parity (#2046/#9078) | — |
| 296 | [#23071](https://github.com/developing-today/code/issues/23071) | feat(id-economy): implement ERTP capability asset handles, whole-fill escrow safety, and monotone cumulative partial-fill fees | — |
| 297 | [#23072](https://github.com/developing-today/code/issues/23072) | feat(id-sync,id-core): enforce event/blob read-access policy, partial replication existence privacy (#5800), and AoI-vs-B09 transcript fixture | — |
| 298 | [#23073](https://github.com/developing-today/code/issues/23073) | Storage: Benchmark inline vs. blob-separated payload threshold and evaluate pure-Rust LSM options | — |
| 299 | [#23074](https://github.com/developing-today/code/issues/23074) | feat(id-economy): add offline replica escrow allowances, provisional/queued payment receipts, and pending-hold refundable grants | — |
| 300 | [#23076](https://github.com/developing-today/code/issues/23076) | feat(id-sync,id-caps): promote long-tail ID-ENV/1 transport adapters (live MCP daemon, MQTT v5, SMTP/IMAP, IRCv3, Tor/Veilid) | — |
| 301 | [#23077](https://github.com/developing-today/code/issues/23077) | Web UI: Standardize list virtualization thresholds, scroll anchoring, and ARIA feed focus pinning | — |
| 302 | [#23081](https://github.com/developing-today/code/issues/23081) | feat(id-cli,id-web,id-caps): add symmetric client pre-flight evaluation, four-transport preflight Query API, and Parity Card UX | — |
| 303 | [#23082](https://github.com/developing-today/code/issues/23082) | Add RFC 8767 serve-stale petname fallback, RFC 2308 bounded negative LRU, and RLIMIT_NOFILE startup guard | — |
| 304 | [#23083](https://github.com/developing-today/code/issues/23083) | feat(id-sync): add #5814 §7 adapter certification fixtures, per-peer transport negotiation (#5791), and CarrierMode::HttpsLongPoll | — |
| 305 | [#23084](https://github.com/developing-today/code/issues/23084) | Config/CI: Audit Cargo feature flags vs. runtime toggles and add cargo-hack feature-matrix verification | — |
| 306 | [#23085](https://github.com/developing-today/code/issues/23085) | feat(id-web): build zero-install browser WASM join bridge and honest offline-host queue UX for id://ticket/ invites | — |
| 307 | [#23086](https://github.com/developing-today/code/issues/23086) | docs(research): Track B follow-up — semiring execution bounds and petname collision UX (IDEA-0442, IDEA-0009, IDEA-0019) | — |
| 308 | [#23087](https://github.com/developing-today/code/issues/23087) | feat(id-sync): add anti-entropy divergent-version merging, 32-head overflow cap, and recent:N lazy welcome | — |
| 309 | [#23088](https://github.com/developing-today/code/issues/23088) | Networking: Document peer-to-peer Noise/QUIC replay windows and overlay-aware bind defaults | — |
| 310 | [#23089](https://github.com/developing-today/code/issues/23089) | feat(id-cli,packaging): enforce TUI/web app packaging parity and add clean-distro Linux installation oracle | — |
| 311 | [#23090](https://github.com/developing-today/code/issues/23090) | docs(research): Track C follow-up — GraphQueryIR lowering across Datalog, SPARQL 1.1, and ISO GQL (#10236) | — |
| 312 | [#23092](https://github.com/developing-today/code/issues/23092) | Runtime/Perf: Benchmark mimalloc/jemalloc global allocators and container RSS decay tuning for pkgs/id | — |
| 313 | [#23093](https://github.com/developing-today/code/issues/23093) | test(id-store,id-sync): enforce strict per-port adapter boundaries returning structured unsupported results | — |
| 314 | [#23095](https://github.com/developing-today/code/issues/23095) | fix(id-caps,id-worlds): repair provider-registry exit proof, codify four-phase retry semantics, and enforce three-clock separation | — |
| 315 | [#23096](https://github.com/developing-today/code/issues/23096) | docs(research): Track C/B follow-up — MLS RFC 9420 vs. Double Ratchet/DCGKA and CT/Trillian checkpoint auditability (IDEA-0054, IDEA-0120) | — |
| 316 | [#23097](https://github.com/developing-today/code/issues/23097) | Auth: Enforce OAuth 2.1 + PKCE and evaluate DPoP / BFF token boundaries for ID gateways | — |
| 317 | [#23098](https://github.com/developing-today/code/issues/23098) | feat(id-sync): implement messaging/relay protocol v1 (#2036/#5813), iroh-gossip multi-hop fan-out, and 5-node gated bridge PoC (#2249) | — |
| 318 | [#23099](https://github.com/developing-today/code/issues/23099) | docs(research): Track I follow-up — SLIP-0039 social recovery, ATProto/Ozone composable moderation, and local-first UX | — |
| 319 | [#23100](https://github.com/developing-today/code/issues/23100) | feat(didit): implement app rendering and body persistence (#4837) and reconcile #3790/#12707 event-view semantics | — |
| 320 | [#23101](https://github.com/developing-today/code/issues/23101) | runtime: dual Wasmtime engine pools (DeterminismProfile::StrictV1 vs RuntimeProfile::PooledHubV1) and purity/memoization benchmarks | — |
| 321 | [#23102](https://github.com/developing-today/code/issues/23102) | Coordination: Add monotonic lease_epoch fencing checks and Idempotency-Key support to background/API writes | — |
| 322 | [#23103](https://github.com/developing-today/code/issues/23103) | docs(research): Track E follow-up — RFC 9110/6455/9114 protocol invariants, GraphQL cost bounds &amp; app.toml latency budgets (IDEA-0454) | — |
| 323 | [#23104](https://github.com/developing-today/code/issues/23104) | feat(id-render,id-tui-shell): implement WCAG 2.2 AA lowering, UAX #9 BiDi/Trojan-Source stripping, and UAX #29/#11 widths | — |
| 324 | [#23105](https://github.com/developing-today/code/issues/23105) | host: serve-attach, id host CLI, read-only operator view, and configurable hosted guest-grant seam (#3397) | — |
| 325 | [#23106](https://github.com/developing-today/code/issues/23106) | API/CI: Generate checked-in OpenAPI 3.1 snapshot with oasdiff breaking-change gate and Schemathesis fuzzing | — |
| 326 | [#23108](https://github.com/developing-today/code/issues/23108) | docs(research): Track F follow-up — Roc pure guest boundary, typed capabilities/Secret projections &amp; WIT Plaza ABI v2 (R1–R7) | — |
| 327 | [#23109](https://github.com/developing-today/code/issues/23109) | feat(id-host): populate hosted binding meter_rollup (#3811) and finalize #2046 tier parameters | — |
| 328 | [#23110](https://github.com/developing-today/code/issues/23110) | worlds: bounded recurring and cross-world scheduled events plus signed home-server friendship/removal artifacts | — |
| 329 | [#23111](https://github.com/developing-today/code/issues/23111) | Docs/UX: Design plain-text reactive query/chart blocks with content-addressed output caching for ID documents | — |
| 330 | [#23112](https://github.com/developing-today/code/issues/23112) | docs(research): Track I follow-up — id-sim deterministic simulation (FoundationDB/Turmoil/VOPR) &amp; journal time-travel debugging (IDEA-0456) | — |
| 331 | [#23115](https://github.com/developing-today/code/issues/23115) | feat(id-shell): settle native reference shell WIT boundary, wire bold font asset, and define Android/v2 shell contract targets | — |
| 332 | [#23116](https://github.com/developing-today/code/issues/23116) | Telemetry: Enforce low-cardinality metric label guardrails and evaluate bounded local TSDB ring buffer | — |
| 333 | [#23118](https://github.com/developing-today/code/issues/23118) | runtime: dynamic user functions (#5964), v1 hot-swap (#5996), and fuel-fair per-user function mapping | — |
| 334 | [#23121](https://github.com/developing-today/code/issues/23121) | feat(id-render): add fixture-based native/web parity preview consumer and portable theme format | — |
| 335 | [#23123](https://github.com/developing-today/code/issues/23123) | Ops/Linux: Add Tokio/Axum WebSocket drain deadlines, systemd LISTEN_FDS socket activation, and sd_notify | — |
| 336 | [#23124](https://github.com/developing-today/code/issues/23124) | test(id-worlds,id-identity): add Burrow blocked-dig oracle test and capture real-client Seitan accept sample (#194) | — |
| 337 | [#23125](https://github.com/developing-today/code/issues/23125) | clients: multi-world client coordinator, presentation fallback resolver, portable surface profiles, and multi-touch gestures | — |
| 338 | [#23126](https://github.com/developing-today/code/issues/23126) | docs(research): Track I follow-up — Tantivy/FTS5/HNSW realm partitioning &amp; Zanzibar checkpoint-consistent search | — |
| 339 | [#23130](https://github.com/developing-today/code/issues/23130) | ops: deterministic network/storage simulator (id-netsim) and cross-platform id world test-matrix harness | — |
| 340 | [#23131](https://github.com/developing-today/code/issues/23131) | HTTP/Security: Default Axum routes to Cache-Control: private, no-store and expose BLAKE3 strong ETags on blobs | — |
| 341 | [#23132](https://github.com/developing-today/code/issues/23132) | feat(id-platforms): add TIC-80 and Pyxel fantasy-console platform declarations as fixed-capability test targets | — |
| 342 | [#23137](https://github.com/developing-today/code/issues/23137) | docs(research): Track I follow-up — Plaza Editions, SemVer runtime pinning &amp; RFC 9745/8594 deprecation/sunset headers | — |
| 343 | [#23139](https://github.com/developing-today/code/issues/23139) | feat(id-caps): enforce explicit platform context parameters and mechanical capability ceilings for pure libraries | — |
| 344 | [#23140](https://github.com/developing-today/code/issues/23140) | ops: privacy-preserving OwnerReport v2 author observability (shortfall histograms, 6-vector QuotaCap, k-anonymity, OTLP/DAP) | — |
| 345 | [#23141](https://github.com/developing-today/code/issues/23141) | docs(research): Track F follow-up — progressive-enhanced web projection, SRI digests &amp; CSP Level 3 asset confinement (IDEA-0450) | — |
| 346 | [#23142](https://github.com/developing-today/code/issues/23142) | Track H (H43-H45) - Transactional outbox &amp; idempotent relay contract for multi-store updates | — |
| 347 | [#23143](https://github.com/developing-today/code/issues/23143) | docs(research): Track A follow-up — Plan 9 per-process namespaces/9P union overlays &amp; Pharo/PARC live inspection without image drift | — |
| 348 | [#23145](https://github.com/developing-today/code/issues/23145) | security(id): migrate remaining production serde_json parse sites to duplicate-key-refusing gate | — |
| 349 | [#23147](https://github.com/developing-today/code/issues/23147) | docs(research): Track A follow-up — LambdaMOO quotas vs. ocap, Habitat semantic deltas &amp; Inform/Glk portable I/O | — |
| 350 | [#23148](https://github.com/developing-today/code/issues/23148) | runtime: content-addressed RuntimeMemoCache (L1–L6) and L3 JournalPure nondeterminism interceptor | — |
| 351 | [#23149](https://github.com/developing-today/code/issues/23149) | fix(id-economy,id-store): replace saturating u128 supply-audit arithmetic and reconcile cumulative media-retention finding | — |
| 352 | [#23150](https://github.com/developing-today/code/issues/23150) | docs(research): Track G follow-up — BLAKE3 domain-separated PhaseRecord commitments, SLSA v1.0 provenance &amp; Bazel/Nix memoization | — |
| 353 | [#23151](https://github.com/developing-today/code/issues/23151) | Track A (A49-A51) - Rebuildable ID-keyed backlink index and W3C TextQuoteSelector anchoring | — |
| 354 | [#23152](https://github.com/developing-today/code/issues/23152) | feat(id-economy): implement Currencies v1 definitions (#2251), graph token formats, zero-cap issuance, and per-ID conversion rates | — |
| 355 | [#23153](https://github.com/developing-today/code/issues/23153) | ops: versioned release pipeline (id-&lt;product&gt;-&lt;platform&gt;-v&lt;version&gt;), id serve daemon/systemd units, and book custom domain | — |
| 356 | [#23154](https://github.com/developing-today/code/issues/23154) | docs(research): Track H follow-up — OCI host packaging, Litestream SQLite WAL graduation &amp; Iroh ticket evacuation (IDEA-0455, IDEA-0021) | — |
| 357 | [#23157](https://github.com/developing-today/code/issues/23157) | worlds: Croquet TeaTime stateless input-reflector mode and visible-state guest fuel experiment | — |
| 358 | [#23158](https://github.com/developing-today/code/issues/23158) | Specify pull/credit backpressure and Parquet/Iceberg field-ID schema evolution for IDEA-0014 streaming &amp; archive store ports | — |
| 359 | [#23159](https://github.com/developing-today/code/issues/23159) | feat(id-economy): build currency control plane (registry/factory/gateway), abuse budgets (#2032/#2033), and minter-signed issue events | — |
| 360 | [#23160](https://github.com/developing-today/code/issues/23160) | runtime: guest-owned Roc model state, compiler digest metadata, Worker Wasm portability contract, and Zig SDK F12.7 conformance | — |
| 361 | [#23161](https://github.com/developing-today/code/issues/23161) | Track F (F46-F48) - Origin-tagged local-only undo history with remote-sync step rebasing | — |
| 362 | [#23162](https://github.com/developing-today/code/issues/23162) | Specify fail-closed operator binding and zero-leak error sentinels for id.storage-needs/v1 and Falcor path-set fetching (#7612) | — |
| 363 | [#23163](https://github.com/developing-today/code/issues/23163) | runtime: hub-wide per-account quota aggregation and lazy FileJournal FD pooling with RLIMIT_NOFILE startup guard | — |
| 364 | [#23164](https://github.com/developing-today/code/issues/23164) | feat(id-apps): ship everyday utility gap apps (CRDT checklists, leased file drop, whiteboard, polls, timers, pastebin, RSS, bookmarks, contacts) | — |
| 365 | [#23165](https://github.com/developing-today/code/issues/23165) | Track G (G46-G48) - Enforce #&#91;tracing::instrument(skip_all)&#93; and secrecy redaction in pkgs/id | — |
| 366 | [#23166](https://github.com/developing-today/code/issues/23166) | Define GraphSub SSE Last-Event-ID resync_required sentinel and RFC 9635 (GNAP) non-ID gateway profile | — |
| 367 | [#23168](https://github.com/developing-today/code/issues/23168) | worlds: agent citizen quota ledgers (#6301/#6302), 3-record listing suspension, and curator-accountable registry search | — |
| 368 | [#23169](https://github.com/developing-today/code/issues/23169) | Add transcript-bound downgrade protection and JSON Schema 2020-12 golden vectors to Track D pre-flight and id-platform-conformance | — |
| 369 | [#23170](https://github.com/developing-today/code/issues/23170) | perf(id-core): wire GraphQueryIR join evaluator directly onto GraphIndex with keyset pagination | — |
| 370 | [#23171](https://github.com/developing-today/code/issues/23171) | Add reliable_ordered vs ephemeral_latest lane tags, WebTransport support, and RFC 8470 0-RTT replay guard to ID-ENV/1 | — |
| 371 | [#23172](https://github.com/developing-today/code/issues/23172) | security(id-query): bind navigation cursors to policy epoch, enforce disclosure-identical projections, and add result explanations | — |
| 372 | [#23174](https://github.com/developing-today/code/issues/23174) | Mandate exact decimal/rational arithmetic and pinned IANA TZDB versions in the IDEA-0452 starter conformance library | — |
| 373 | [#23175](https://github.com/developing-today/code/issues/23175) | feat(id-core): add versioned schema registry and capability-scoped AppendAdmission typed GraphRecord write pipeline | — |
| 374 | [#23176](https://github.com/developing-today/code/issues/23176) | Emit automated SPDX license + parent-CID provenance edges on every Track G Embed/Reuse/Remix/Transpose operation | — |
| 375 | [#23177](https://github.com/developing-today/code/issues/23177) | feat(id-schema): build pure bidirectional schema lens runtime addressed by BLAKE3 lens_hash | — |
| 376 | [#23178](https://github.com/developing-today/code/issues/23178) | Operationalize Track H's 3m/1y/2y/5y reflection loop with SRE error budgets, quarterly evacuation game days, and ADR supersession links | — |
| 377 | [#23180](https://github.com/developing-today/code/issues/23180) | feat(id-core): define explicit embedder compatibility boundary fixture and compose reusable #2031/#3788 first-app slices | — |
| 378 | [#23182](https://github.com/developing-today/code/issues/23182) | design(id-apps): specify five-level HyperCard authoring gradient and declarative app task profiles | — |
| 379 | [#23183](https://github.com/developing-today/code/issues/23183) | feat(id-apps): build IRC-first graph-linked chat ALPN and Roclet reactive notebook ID app | — |
| 380 | [#23184](https://github.com/developing-today/code/issues/23184) | docs(adr,id-web): settle web/dist compile-time embedding decision (#6377) and wire #6381 Atlas file-tag views | — |
| 381 | [#23185](https://github.com/developing-today/code/issues/23185) | security(id-search): implement capability-partitioned Tantivy/FTS5/vector search with zero BM25/ANN leakage (#13583) and atomic embedding migrations | — |
| 382 | [#23187](https://github.com/developing-today/code/issues/23187) | spike(id-query): evaluate existing Rust Falcor implementation against ID path-set navigation requirements | — |
| 383 | [#23188](https://github.com/developing-today/code/issues/23188) | chore(triage): run PR-09 graph-hygiene remediation (prune 17 stale blockedBy edges, reparent 18 open issues) | — |
| 384 | [#23189](https://github.com/developing-today/code/issues/23189) | feat(id-import): wire id-import-notion production caller (#6513) and ship Obsidian/Evernote/Logseq/Joplin/OneNote importers (#5845-#5848) | — |
| 385 | [#23190](https://github.com/developing-today/code/issues/23190) | feat(id-apps): build end-to-end research gatherer app exercising IDEA-0475 phase records | — |
| 386 | [#23191](https://github.com/developing-today/code/issues/23191) | feat(id-chat): implement chat v1 durable anchors (#2051), History::Causal, and message-level Recent windows | — |
| 387 | [#23192](https://github.com/developing-today/code/issues/23192) | feat(id-boards): add curated-board intake queues with reversible unadmit and playable board posts with succession saves | — |
| 388 | [#23193](https://github.com/developing-today/code/issues/23193) | test(id-apps): add Colony ore-conservation and Orbit Arcade tick-ordered shooting conformance oracles | — |
| 389 | [#23194](https://github.com/developing-today/code/issues/23194) | test(id-apps): add Mind Map acyclic-tree convergence and Sketch offline-undo/attributed-redo conformance oracles | — |
| 390 | [#23196](https://github.com/developing-today/code/issues/23196) | id: define grant-level cost and audience abuse terms | — |
| 391 | [#23251](https://github.com/developing-today/code/issues/23251) | verify(id): prove refreshed Cargo.lock with locked workspace commands | — |
| 392 | [#23395](https://github.com/developing-today/code/issues/23395) | feat(id-graph): implement Falcor-style path-set graph reads with per-path error and journal-sequence staleness semantics | — |
| 393 | [#23396](https://github.com/developing-today/code/issues/23396) | feat(id-graph,id-caps): add per-namespace revocation-freshness contracts (Zanzibar-style position tokens without global sequencer) | — |
| 394 | [#23398](https://github.com/developing-today/code/issues/23398) | feat(id-worlds,id-cli): complete program ecosystem ladder v1 (signed bundle export/import, attribution fork, world templates) | — |
| 395 | [#23399](https://github.com/developing-today/code/issues/23399) | feat(id-core,id-sync): add authenticated bounded peer announcements and private-world holder discovery protocol | — |
| 396 | [#23400](https://github.com/developing-today/code/issues/23400) | Specify token-bucket conservation algebra, signed neg: true label retractions, and hybrid vouching/PoW Sybil defense for Track I §4 | — |
| 397 | [#23401](https://github.com/developing-today/code/issues/23401) | Declarative world-asset performance budgets (app.toml cost header + shell cutoffs) | — |
| 398 | [#23402](https://github.com/developing-today/code/issues/23402) | Assign stable AccessKit semantic node IDs in the native ID shell renderer | — |
| 399 | [#23403](https://github.com/developing-today/code/issues/23403) | Add unprivileged Landlock + seccomp-bpf confinement wrapper for Linux native import helpers | — |
| 400 | [#23598](https://github.com/developing-today/code/issues/23598) | ID Midway 1/8 · Arcade timing and momentum — eight Roc games | — |
| 401 | [#23599](https://github.com/developing-today/code/issues/23599) | ID Midway 2/8 · Couch racing and sports — eight Roc games | — |
| 402 | [#23600](https://github.com/developing-today/code/issues/23600) | ID Midway 3/8 · Living settlements and logistics — eight Roc games | — |
| 403 | [#23601](https://github.com/developing-today/code/issues/23601) | ID Midway 4/8 · Boards and asynchronous play — eight Roc games | — |
| 404 | [#23603](https://github.com/developing-today/code/issues/23603) | ID Midway 6/8 · Puzzles and accessible play — eight Roc games | — |
| 405 | [#23604](https://github.com/developing-today/code/issues/23604) | ID Midway 7/8 · Cooperative and party games — eight Roc games | — |
| 406 | [#24004](https://github.com/developing-today/code/issues/24004) | perf(id-worlds): avoid full journal reads for replication version resets | — |
| 407 | [#24253](https://github.com/developing-today/code/issues/24253) | fix(scripts): five more pkgs/id/scripts test suites accept empty mktemp output — root-path writes (prod-lines-check tmp+out, build-sh, test-shard-sandbox, key-parity, term-parity) | — |
| 408 | [#22144](https://github.com/developing-today/code/issues/22144) | id: cloudflare Workers rendezvous/relay component with self-host parity (IDEA-0090) | — |
| 409 | [#6279](https://github.com/developing-today/code/issues/6279) | id(phase-14): More shells (mobile, native, hardware) — core topic (research + design) | — |
| 410 | [#6281](https://github.com/developing-today/code/issues/6281) | id(phase-14): Scale &amp; performance hardening — core topic (research + design) | — |
| 411 | [#6285](https://github.com/developing-today/code/issues/6285) | id(phase-14): Hosted worlds &amp; always-on hosting — v3 — outline: many nodes | — |
| 412 | [#10175](https://github.com/developing-today/code/issues/10175) | Add Postgres capability profile without core changes | — |
| 413 | [#10185](https://github.com/developing-today/code/issues/10185) | Evidence-based ratings and explicit way reputation affects prioritization/class changes | — |
| 414 | [#20411](https://github.com/developing-today/code/issues/20411) | impl(id): shared native setup and generation-1 RecoverySet API for firmware provisioning | — |
| 415 | [#20629](https://github.com/developing-today/code/issues/20629) | id(phase-14): hosted worlds v3 R3 — hosted worlds joining multi-node sessions (F12.11) | — |
| 416 | [#21492](https://github.com/developing-today/code/issues/21492) | id: add PARC Smalltalk/Masterscope live read-only inspector and Inform/Glk gestalt semantic I/O + Quetzal snapshot profile | — |
| 417 | [#22107](https://github.com/developing-today/code/issues/22107) | id: attenuated capabilities: delegation only narrows (IDEA-0056) | — |
| 418 | [#22108](https://github.com/developing-today/code/issues/22108) | id: bounded offline delegation exposure interval (IDEA-0057) | — |
| 419 | [#22110](https://github.com/developing-today/code/issues/22110) | id: capability-certification exception policy (IDEA-0059) | — |
| 420 | [#22115](https://github.com/developing-today/code/issues/22115) | id: capability-style friend and document authorization (keyhive/p2panda research) (IDEA-0063) | — |
| 421 | [#22116](https://github.com/developing-today/code/issues/22116) | id: capTP bridge spike as a watched candidate (IDEA-0064) | — |
| 422 | [#22117](https://github.com/developing-today/code/issues/22117) | id: catalogue regeneration discipline (IDEA-0065) | — |
| 423 | [#22118](https://github.com/developing-today/code/issues/22118) | id: client-side capability providers under a ceiling model (IDEA-0066) | — |
| 424 | [#22119](https://github.com/developing-today/code/issues/22119) | id: diagnostic envelope with field allowlist (IDEA-0067) | — |
| 425 | [#22121](https://github.com/developing-today/code/issues/22121) | id: generated provider-registry crosswalk (IDEA-0069) | — |
| 426 | [#22122](https://github.com/developing-today/code/issues/22122) | id: group-commit batching for the durable-append ceiling (IDEA-0070) | — |
| 427 | [#22124](https://github.com/developing-today/code/issues/22124) | id: hostable-by-anyone portable import (IDEA-0071) | — |
| 428 | [#22125](https://github.com/developing-today/code/issues/22125) | id: keep reference and research in sync on publish (IDEA-0072) | — |
| 429 | [#22126](https://github.com/developing-today/code/issues/22126) | id: knowledge-layer sharing and permissions (IDEA-0073) | — |
| 430 | [#22127](https://github.com/developing-today/code/issues/22127) | id: location capabilities with per-use consent (IDEA-0074) | — |
| 431 | [#22129](https://github.com/developing-today/code/issues/22129) | id: plain audio-out provider in the capability catalog (IDEA-0076) | — |
| 432 | [#22130](https://github.com/developing-today/code/issues/22130) | id: presentation capability tiers with in-band terminal detection (IDEA-0077) | — |
| 433 | [#22131](https://github.com/developing-today/code/issues/22131) | id: program update apply act and signed bundle metadata (IDEA-0078) | — |
| 434 | [#22132](https://github.com/developing-today/code/issues/22132) | id: provider discovery and negotiation protocol (IDEA-0079) | — |
| 435 | [#22133](https://github.com/developing-today/code/issues/22133) | id: shared world-terminal module for the SSH and iroh adapters (IDEA-0082) | — |
| 436 | [#22135](https://github.com/developing-today/code/issues/22135) | id: web UI 1:1 capability parity with the CLI, plus web REPL (TODO.md) (IDEA-0083) | — |
| 437 | [#22136](https://github.com/developing-today/code/issues/22136) | id: world capability ceilings with operator CLI controls (IDEA-0084) | — |
| 438 | [#22137](https://github.com/developing-today/code/issues/22137) | id: world function host: crash recovery, draining, per-function budgets, persistence (IDEA-0085) | — |
| 439 | [#22139](https://github.com/developing-today/code/issues/22139) | id: world isolation modes and named cross-world writes (IDEA-0086) | — |
| 440 | [#22141](https://github.com/developing-today/code/issues/22141) | id: android physical-device acceptance (IDEA-0087) | — |
| 441 | [#22142](https://github.com/developing-today/code/issues/22142) | id: attachment dispatch: live verb dispatch, declared migrations, registry persistence (IDEA-0088) | — |
| 442 | [#22143](https://github.com/developing-today/code/issues/22143) | id: bridge semantics between hosted (HTTPS/WS) edition and native iroh nodes (IDEA-0089) | — |
| 443 | [#22146](https://github.com/developing-today/code/issues/22146) | id: comms abuse controls: blocks, rate limits, per-counterparty budgets (IDEA-0091) | — |
| 444 | [#22147](https://github.com/developing-today/code/issues/22147) | id: compile service for world modules (IDEA-0092) | — |
| 445 | [#22148](https://github.com/developing-today/code/issues/22148) | id: define the searchable corpus (IDEA-0093) | — |
| 446 | [#22149](https://github.com/developing-today/code/issues/22149) | id: end-to-end board-post proof (IDEA-0094) | — |
| 447 | [#22150](https://github.com/developing-today/code/issues/22150) | id: grant service later phases: post/void resolution sweep and revocation enforcement (IDEA-0095) | — |
| 448 | [#22151](https://github.com/developing-today/code/issues/22151) | id: group join: implement admission behind the stub (IDEA-0096) | — |
| 449 | [#22152](https://github.com/developing-today/code/issues/22152) | id: guest-burn admission and per-account quotas (IDEA-0097) | — |
| 450 | [#22153](https://github.com/developing-today/code/issues/22153) | id: hosted agent services and the listing registry (IDEA-0099) | — |
| 451 | [#22154](https://github.com/developing-today/code/issues/22154) | id: iD boards v1: signed boards, portable themes, playable posts (IDEA-0100) | — |
| 452 | [#22155](https://github.com/developing-today/code/issues/22155) | id: iD boards: a modern phpBB on ID identity (IDEA-0101) | — |
| 453 | [#22156](https://github.com/developing-today/code/issues/22156) | id: least-authority denial and revocation proof (IDEA-0102) | — |
| 454 | [#22157](https://github.com/developing-today/code/issues/22157) | id: local authority decision record (IDEA-0103) | — |
| 455 | [#22159](https://github.com/developing-today/code/issues/22159) | id: migrate production callers onto the signed-envelope admission pipeline (IDEA-0104) | — |
| 456 | [#22160](https://github.com/developing-today/code/issues/22160) | id: module trust: admin trust list and install-time signature check (IDEA-0105) | — |
| 457 | [#22162](https://github.com/developing-today/code/issues/22162) | id: native Roc tier with seccomp allowlist (IDEA-0106) | — |
| 458 | [#22163](https://github.com/developing-today/code/issues/22163) | id: peer trust classes for federation (IDEA-0107) | — |
| 459 | [#22165](https://github.com/developing-today/code/issues/22165) | id: permission broadening and revocation oracle (IDEA-0108) | — |
| 460 | [#22166](https://github.com/developing-today/code/issues/22166) | id: permission UX: pre-connect disclosure, grant modes and memory (IDEA-0109) | — |
| 461 | [#22167](https://github.com/developing-today/code/issues/22167) | id: replica phase 5 remainder: operator fetch CLI and resilience exercises (IDEA-0111) | — |
| 462 | [#22168](https://github.com/developing-today/code/issues/22168) | id: replication metadata entitlement per peer class (IDEA-0112) | — |
| 463 | [#22169](https://github.com/developing-today/code/issues/22169) | id: shared threat-list feeds: versioned, signed, subscribable, locally overridable (IDEA-0113) | — |
| 464 | [#22171](https://github.com/developing-today/code/issues/22171) | id: source-only world installs with dual provenance (IDEA-0114) | — |
| 465 | [#22172](https://github.com/developing-today/code/issues/22172) | id: transactional app upgrade and post-commit downgrade (IDEA-0115) | — |
| 466 | [#22173](https://github.com/developing-today/code/issues/22173) | id: waiting-pool total cap against Sybil floods (IDEA-0116) | — |
| 467 | [#22175](https://github.com/developing-today/code/issues/22175) | id: writer-set objects as signed event kinds with view projection (IDEA-0117) | — |
| 468 | [#22178](https://github.com/developing-today/code/issues/22178) | id: chat rejoin across hosts (IDEA-0119) | — |
| 469 | [#22179](https://github.com/developing-today/code/issues/22179) | id: cONIKS-style head consistency for recovered identities (IDEA-0120) | — |
| 470 | [#22180](https://github.com/developing-today/code/issues/22180) | id: crate split of pkgs/id into a facade plus single-port crates (IDEA-0121) | — |
| 471 | [#22183](https://github.com/developing-today/code/issues/22183) | id: directory replication between servers (IDEA-0122) | — |
| 472 | [#22187](https://github.com/developing-today/code/issues/22187) | id: directory session persistence in the journal (IDEA-0123) | — |
| 473 | [#22189](https://github.com/developing-today/code/issues/22189) | id: directory sync via signed friend envelopes (IDEA-0124) | — |
| 474 | [#22191](https://github.com/developing-today/code/issues/22191) | id: four-signal operational monitoring (IDEA-0127) | — |
| 475 | [#22192](https://github.com/developing-today/code/issues/22192) | id: hosted provisioning with SSO-to-ID binding and delayed rebind (IDEA-0128) | — |
| 476 | [#22193](https://github.com/developing-today/code/issues/22193) | id: iD chat v1 (IDEA-0129) | — |
| 477 | [#22194](https://github.com/developing-today/code/issues/22194) | id: iD recovery codes (custody variant c) (IDEA-0130) | — |
| 478 | [#22195](https://github.com/developing-today/code/issues/22195) | id: journaled region-seam handoff for worlds (IDEA-0131) | — |
| 479 | [#22196](https://github.com/developing-today/code/issues/22196) | id: key custody variants and guardian social recovery (IDEA-0132) | — |
| 480 | [#22197](https://github.com/developing-today/code/issues/22197) | id: key recovery for hosted users when the SSO account is lost (IDEA-0133) | — |
| 481 | [#22198](https://github.com/developing-today/code/issues/22198) | id: local passphrase-wrapped identity key envelope (IDEA-0135) | — |
| 482 | [#22200](https://github.com/developing-today/code/issues/22200) | id: missing inventories as separate ledgers (IDEA-0136) | — |
| 483 | [#22202](https://github.com/developing-today/code/issues/22202) | id: native ID creation and setup ceremony (IDEA-0139) | — |
| 484 | [#22203](https://github.com/developing-today/code/issues/22203) | id: native shell: audio output, widget activation, richer directory surfaces (IDEA-0140) | — |
| 485 | [#22204](https://github.com/developing-today/code/issues/22204) | id: observable placement contract states (IDEA-0141) | — |
| 486 | [#22205](https://github.com/developing-today/code/issues/22205) | id: on-device confirmation of Android Keystore Ed25519 support (IDEA-0142) | — |
| 487 | [#22207](https://github.com/developing-today/code/issues/22207) | id: open discovery v4: curation without a central index (IDEA-0143) | — |
| 488 | [#22208](https://github.com/developing-today/code/issues/22208) | id: per-server identity key pinned on first contact (IDEA-0144) | — |
| 489 | [#22209](https://github.com/developing-today/code/issues/22209) | id: per-world memory budget and many-world scale accounting (IDEA-0145) | — |
| 490 | [#22210](https://github.com/developing-today/code/issues/22210) | id: petnames with Unicode confusable-skeleton anti-mimicry (IDEA-0146) | — |
| 491 | [#22213](https://github.com/developing-today/code/issues/22213) | id: recovery lifecycle fixtures (IDEA-0147) | — |
| 492 | [#22214](https://github.com/developing-today/code/issues/22214) | id: schema migration as read projection (IDEA-0148) | — |
| 493 | [#22215](https://github.com/developing-today/code/issues/22215) | id: serverless storage contracts: journal, world state, indexes (IDEA-0149) | — |
| 494 | [#22216](https://github.com/developing-today/code/issues/22216) | id: sSO loss must not lose the ID key (IDEA-0150) | — |
| 495 | [#22218](https://github.com/developing-today/code/issues/22218) | id: tags provenance and uploaded-file origin (TODO.md) (IDEA-0152) | — |
| 496 | [#22219](https://github.com/developing-today/code/issues/22219) | id: threshold-objection cancellation rule for key recovery (IDEA-0153) | — |
| 497 | [#22220](https://github.com/developing-today/code/issues/22220) | id: app packaging: app.toml manifest and pkgs/id/apps/ layout (IDEA-0155) | — |
| 498 | [#22223](https://github.com/developing-today/code/issues/22223) | id: backlinks as head-based projections and edit/fork graphs (IDEA-0156) | — |
| 499 | [#22224](https://github.com/developing-today/code/issues/22224) | id: batched-append throughput versus ack latency (IDEA-0157) | — |
| 500 | [#22225](https://github.com/developing-today/code/issues/22225) | id: boundary design later steps: storage, evidence evaluation, enforcement (IDEA-0158) | — |
| 501 | [#22227](https://github.com/developing-today/code/issues/22227) | id: browser transaction atomicity proof (IDEA-0159) | — |
| 502 | [#22228](https://github.com/developing-today/code/issues/22228) | id: builder and moderator authority through world-session frames (IDEA-0160) | — |
| 503 | [#22229](https://github.com/developing-today/code/issues/22229) | id: derived-visibility profiles per reader class (IDEA-0161) | — |
| 504 | [#22230](https://github.com/developing-today/code/issues/22230) | id: dynamic hosting: spin up ID servers on demand (IDEA-0162) | — |
| 505 | [#22231](https://github.com/developing-today/code/issues/22231) | id: event-store pruning: headers-only or bodies-only open design question (IDEA-0163) | — |
| 506 | [#22232](https://github.com/developing-today/code/issues/22232) | id: fetch Notion comment attachment blobs (IDEA-0164) | — |
| 507 | [#22233](https://github.com/developing-today/code/issues/22233) | id: foreign-store adapter contract and conformance harness (IDEA-0165) | — |
| 508 | [#22234](https://github.com/developing-today/code/issues/22234) | id: friendly names with cross-store fan-out (IDEA-0166) | — |
| 509 | [#22235](https://github.com/developing-today/code/issues/22235) | id: friendly-name references resolved against a local store (IDEA-0167) | — |
| 510 | [#22236](https://github.com/developing-today/code/issues/22236) | id: host restore-drill scheduling, missing-success alarm, and cross-host adoption (IDEA-0168) | — |
| 511 | [#22238](https://github.com/developing-today/code/issues/22238) | id: hosted blob garbage collection (IDEA-0169) | — |
| 512 | [#22239](https://github.com/developing-today/code/issues/22239) | id: indexedDB fixture and conformance changes (IDEA-0171) | — |
| 513 | [#22240](https://github.com/developing-today/code/issues/22240) | id: later-phase charge sites for the per-world memory budget (IDEA-0173) | — |
| 514 | [#22241](https://github.com/developing-today/code/issues/22241) | id: native-spill write lease protocol (#2819) (IDEA-0174) | — |
| 515 | [#22243](https://github.com/developing-today/code/issues/22243) | id: old-bytes import contract (IDEA-0175) | — |
| 516 | [#22244](https://github.com/developing-today/code/issues/22244) | id: persist grants in the store layer (IDEA-0177) | — |
| 517 | [#22245](https://github.com/developing-today/code/issues/22245) | id: phase-isolated compaction RSS experiment (IDEA-0178) | — |
| 518 | [#22246](https://github.com/developing-today/code/issues/22246) | id: private inbox profile (IDEA-0179) | — |
| 519 | [#22247](https://github.com/developing-today/code/issues/22247) | id: release promotion evidence per stage (IDEA-0180) | — |
| 520 | [#22248](https://github.com/developing-today/code/issues/22248) | id: retention and pruning behind a causal-cut snapshot (IDEA-0181) | — |
| 521 | [#22250](https://github.com/developing-today/code/issues/22250) | id: surface ledger depth pass (IDEA-0183) | — |
| 522 | [#22251](https://github.com/developing-today/code/issues/22251) | id: topic-membership operations on the trait store (IDEA-0184) | — |
| 523 | [#22256](https://github.com/developing-today/code/issues/22256) | id: alternative transports beyond iroh (TODO.md) (IDEA-0189) | — |
| 524 | [#22257](https://github.com/developing-today/code/issues/22257) | id: anti-entropy merging mechanism (IDEA-0190) | — |
| 525 | [#22259](https://github.com/developing-today/code/issues/22259) | id: bounded checkpoints so oversized journal entries can replicate (IDEA-0192) | — |
| 526 | [#22260](https://github.com/developing-today/code/issues/22260) | id: browser quota, eviction and process-restart proofs (IDEA-0193) | — |
| 527 | [#22261](https://github.com/developing-today/code/issues/22261) | id: cells — deterministic cellular simulation (IDEA-0194) | — |
| 528 | [#22262](https://github.com/developing-today/code/issues/22262) | id: enforce per-entry version requirements at replication accept time (IDEA-0196) | — |
| 529 | [#22263](https://github.com/developing-today/code/issues/22263) | id: five-node gated bridge proof of concept (IDEA-0197) | — |
| 530 | [#22264](https://github.com/developing-today/code/issues/22264) | id: heads rule: cap 32, author's latest always named, merge on overflow (IDEA-0198) | — |
| 531 | [#22265](https://github.com/developing-today/code/issues/22265) | id: iD messaging and relay protocol v1 (IDEA-0199) | — |
| 532 | [#22267](https://github.com/developing-today/code/issues/22267) | id: iD relay and proxy protocol: lookup, publish/home relay, multiple relays (IDEA-0200) | — |
| 533 | [#22268](https://github.com/developing-today/code/issues/22268) | id: journal replication as signed read replicas (IDEA-0201) | — |
| 534 | [#22269](https://github.com/developing-today/code/issues/22269) | id: lazy history with recent:N welcome (default 32, 128 churn preset) (IDEA-0202) | — |
| 535 | [#22270](https://github.com/developing-today/code/issues/22270) | id: multi-hop relay fan-out over iroh-gossip broadcast trees (IDEA-0205) | — |
| 536 | [#22271](https://github.com/developing-today/code/issues/22271) | id: partial replication with existence privacy (IDEA-0206) | — |
| 537 | [#22272](https://github.com/developing-today/code/issues/22272) | id: production group-sync initiator with a difference estimator (IDEA-0207) | — |
| 538 | [#22273](https://github.com/developing-today/code/issues/22273) | id: range sync wired through a per-call lock store seam (IDEA-0208) | — |
| 539 | [#22276](https://github.com/developing-today/code/issues/22276) | id: real-time per-document collaboration sessions in the web UI (TODO.md) (IDEA-0209) | — |
| 540 | [#22277](https://github.com/developing-today/code/issues/22277) | id: resolver disclosure fixture (IDEA-0210) | — |
| 541 | [#22278](https://github.com/developing-today/code/issues/22278) | id: route-pair parity oracle (IDEA-0211) | — |
| 542 | [#22279](https://github.com/developing-today/code/issues/22279) | id: self-hosted tier differs by adapters, not protocol (IDEA-0212) | — |
| 543 | [#22282](https://github.com/developing-today/code/issues/22282) | id: sync method crossover: Range above ~3.5%, LogSync below (IDEA-0216) | — |
| 544 | [#22283](https://github.com/developing-today/code/issues/22283) | id: transport negotiation and fallback ordering with per-peer memory (IDEA-0217) | — |
| 545 | [#22284](https://github.com/developing-today/code/issues/22284) | id: world replication authorization (IDEA-0220) | — |
| 546 | [#22285](https://github.com/developing-today/code/issues/22285) | id: aI over notes inside the asker's read set (IDEA-0221) | — |
| 547 | [#22286](https://github.com/developing-today/code/issues/22286) | id: cross-server resolution for board graph edges (IDEA-0225) | — |
| 548 | [#22287](https://github.com/developing-today/code/issues/22287) | id: delta and binary frames for graph updates (IDEA-0226) | — |
| 549 | [#22288](https://github.com/developing-today/code/issues/22288) | id: disclosure-identical low-visibility projection (IDEA-0227) | — |
| 550 | [#22289](https://github.com/developing-today/code/issues/22289) | id: embedding model generation migration (IDEA-0228) | — |
| 551 | [#22291](https://github.com/developing-today/code/issues/22291) | id: explicit embedder compatibility boundary (IDEA-0231) | — |
| 552 | [#22292](https://github.com/developing-today/code/issues/22292) | id: first app: sticky notes and did-it on reusable slices (IDEA-0232) | — |
| 553 | [#22295](https://github.com/developing-today/code/issues/22295) | id: front-door query parity and federated query fan-out (IDEA-0233) | — |
| 554 | [#22297](https://github.com/developing-today/code/issues/22297) | id: graph-hygiene remediation toolkit (PR-09) (IDEA-0235) | — |
| 555 | [#22298](https://github.com/developing-today/code/issues/22298) | id: iRC-first chat on ID (IDEA-0236) | — |
| 556 | [#22299](https://github.com/developing-today/code/issues/22299) | id: kitty graphics: unicode placeholders, animation, sixel, more image formats (IDEA-0237) | — |
| 557 | [#22301](https://github.com/developing-today/code/issues/22301) | id: querying local and remote ID servers (v1) (IDEA-0239) | — |
| 558 | [#22302](https://github.com/developing-today/code/issues/22302) | id: ranking statistics must not leak private rows (IDEA-0240) | — |
| 559 | [#22303](https://github.com/developing-today/code/issues/22303) | id: roclet reactive notebooks as an ID app (IDEA-0241) | — |
| 560 | [#22304](https://github.com/developing-today/code/issues/22304) | id: session headers and segment checkpoints in the event graph (IDEA-0242) | — |
| 561 | [#22305](https://github.com/developing-today/code/issues/22305) | id: versioned schema registry and cross-schema derivatives (IDEA-0243) | — |
| 562 | [#22306](https://github.com/developing-today/code/issues/22306) | id: web asset embedding decision for #6377/#6381 (IDEA-0244) | — |
| 563 | [#22307](https://github.com/developing-today/code/issues/22307) | id: admin role path on the wire executor so declared role_config applies (IDEA-0245) | — |
| 564 | [#22308](https://github.com/developing-today/code/issues/22308) | id: agent listing suspension semantics (IDEA-0246) | — |
| 565 | [#22309](https://github.com/developing-today/code/issues/22309) | id: agents as citizens: roles, grants and persistent quota ledgers (IDEA-0247) | — |
| 566 | [#22310](https://github.com/developing-today/code/issues/22310) | id: aggregate per-account quota across all of an account's worlds at the hub (IDEA-0249) | — |
| 567 | [#22312](https://github.com/developing-today/code/issues/22312) | id: concurrent world sessions via a client coordinator (IDEA-0251) | — |
| 568 | [#22313](https://github.com/developing-today/code/issues/22313) | id: curator accountability in registry search (IDEA-0253) | — |
| 569 | [#22315](https://github.com/developing-today/code/issues/22315) | id: dynamic user functions and hot-swap (IDEA-0254) | — |
| 570 | [#22316](https://github.com/developing-today/code/issues/22316) | id: enable the hosted guest-grant seam once guest-membership policy settles (IDEA-0256) | — |
| 571 | [#22318](https://github.com/developing-today/code/issues/22318) | id: host serve-attach and the &#96;id host&#96; CLI surface (IDEA-0257) | — |
| 572 | [#22319](https://github.com/developing-today/code/issues/22319) | id: id world dev authoring loop (IDEA-0260) | — |
| 573 | [#22320](https://github.com/developing-today/code/issues/22320) | id: manifest role tables: wire the SetRoles executor (IDEA-0262) | — |
| 574 | [#22321](https://github.com/developing-today/code/issues/22321) | id: multi-touch input in the world session gesture subset (IDEA-0263) | — |
| 575 | [#22322](https://github.com/developing-today/code/issues/22322) | id: per-user function mapping: bot battles and human+AI composition (IDEA-0264) | — |
| 576 | [#22323](https://github.com/developing-today/code/issues/22323) | id: per-world guest instance holding Roc model state (IDEA-0265) | — |
| 577 | [#22324](https://github.com/developing-today/code/issues/22324) | id: portable world surfaces and controlled execution profiles (IDEA-0266) | — |
| 578 | [#22326](https://github.com/developing-today/code/issues/22326) | id: presentation fallback resolver choosing between rungs (IDEA-0267) | — |
| 579 | [#22328](https://github.com/developing-today/code/issues/22328) | id: recurring and cross-world scheduled events with cross-world grants (IDEA-0270) | — |
| 580 | [#22329](https://github.com/developing-today/code/issues/22329) | id: resolve the 256-participant cap against tier targets (IDEA-0271) | — |
| 581 | [#22330](https://github.com/developing-today/code/issues/22330) | id: shared agent worlds: coordination only as world actions (IDEA-0272) | — |
| 582 | [#22331](https://github.com/developing-today/code/issues/22331) | id: signed artifacts, friend removal and home servers (IDEA-0274) | — |
| 583 | [#22334](https://github.com/developing-today/code/issues/22334) | id: visible-state guest cost experiment (IDEA-0276) | — |
| 584 | [#22336](https://github.com/developing-today/code/issues/22336) | id: world dev save-to-active latency optimization (IDEA-0277) | — |
| 585 | [#22337](https://github.com/developing-today/code/issues/22337) | id: world-VM Wasm portability contract for the hosted edition (IDEA-0278) | — |
| 586 | [#22339](https://github.com/developing-today/code/issues/22339) | id: archive disposition ledger (IDEA-0281) | — |
| 587 | [#22340](https://github.com/developing-today/code/issues/22340) | id: bloom-filter tail for large holder announcements (IDEA-0282) | — |
| 588 | [#22341](https://github.com/developing-today/code/issues/22341) | id: commit-signature verification for AT Protocol live follow (IDEA-0283) | — |
| 589 | [#22342](https://github.com/developing-today/code/issues/22342) | id: content on removal: keep by default, hide only by explicit flag (IDEA-0285) | — |
| 590 | [#22344](https://github.com/developing-today/code/issues/22344) | id: contextual name resolution (IDEA-0286) | — |
| 591 | [#22345](https://github.com/developing-today/code/issues/22345) | id: cRDT evaluation per content class (IDEA-0287) | — |
| 592 | [#22346](https://github.com/developing-today/code/issues/22346) | id: cross-peer attribution, reputation, and claim spam protection (IDEA-0288) | — |
| 593 | [#22347](https://github.com/developing-today/code/issues/22347) | id: document events from snapshots of the live collab session (IDEA-0289) | — |
| 594 | [#22348](https://github.com/developing-today/code/issues/22348) | id: documents as a session frame pair for web/CLI parity (IDEA-0290) | — |
| 595 | [#22349](https://github.com/developing-today/code/issues/22349) | id: drop use-count bounds from the protocol; enforce locally at the host (IDEA-0291) | — |
| 596 | [#22350](https://github.com/developing-today/code/issues/22350) | id: ephemeral live data with intermittent signing chains (IDEA-0293) | — |
| 597 | [#22352](https://github.com/developing-today/code/issues/22352) | id: explicit group removal modes with server-policy defaults (IDEA-0295) | — |
| 598 | [#22353](https://github.com/developing-today/code/issues/22353) | id: fetch and verify URL-import library bytes against the pinned hash (IDEA-0297) | — |
| 599 | [#22354](https://github.com/developing-today/code/issues/22354) | id: floating-point determinism policy (IDEA-0298) | — |
| 600 | [#22355](https://github.com/developing-today/code/issues/22355) | id: focus preservation and stale-activation fixture (IDEA-0299) | — |
| 601 | [#22357](https://github.com/developing-today/code/issues/22357) | id: fork quarantine with manager approval (deferred alternative) (IDEA-0301) | — |
| 602 | [#22358](https://github.com/developing-today/code/issues/22358) | id: full-text search beyond tag claims (IDEA-0302) | — |
| 603 | [#22361](https://github.com/developing-today/code/issues/22361) | id: generic invite delegation with depth and leakage bounds (IDEA-0304) | — |
| 604 | [#22362](https://github.com/developing-today/code/issues/22362) | id: group membership as event-sourced delegation (IDEA-0305) | — |
| 605 | [#22363](https://github.com/developing-today/code/issues/22363) | id: group size warning tiers in every status surface (IDEA-0306) | — |
| 606 | [#22366](https://github.com/developing-today/code/issues/22366) | id: license detection, combination checking and taxonomy (IDEA-0308) | — |
| 607 | [#22367](https://github.com/developing-today/code/issues/22367) | id: license statement states at ingest (IDEA-0309) | — |
| 608 | [#22368](https://github.com/developing-today/code/issues/22368) | id: match attestation and audit v1 (IDEA-0310) | — |
| 609 | [#22369](https://github.com/developing-today/code/issues/22369) | id: native tier vs Wasm: accepted-platforms variant (IDEA-0311) | — |
| 610 | [#22370](https://github.com/developing-today/code/issues/22370) | id: next-stage platform: foundations first, then flexibility (IDEA-0312) | — |
| 611 | [#22371](https://github.com/developing-today/code/issues/22371) | id: oCapN comparative interop experiment (IDEA-0313) | — |
| 612 | [#22372](https://github.com/developing-today/code/issues/22372) | id: p2P media: direct mesh for small groups, member as selective forwarder at scale (IDEA-0314) | — |
| 613 | [#22373](https://github.com/developing-today/code/issues/22373) | id: per-issue next-proof routing for 216 issues (IDEA-0315) | — |
| 614 | [#22375](https://github.com/developing-today/code/issues/22375) | id: pinned-quote branching fixture (IDEA-0317) | — |
| 615 | [#22377](https://github.com/developing-today/code/issues/22377) | id: privacy-aware history response minimum (IDEA-0319) | — |
| 616 | [#22378](https://github.com/developing-today/code/issues/22378) | id: programs as websites in id serve (IDEA-0320) | — |
| 617 | [#22381](https://github.com/developing-today/code/issues/22381) | id: queue/status label contradiction cleanup (IDEA-0323) | — |
| 618 | [#22383](https://github.com/developing-today/code/issues/22383) | id: receiving-side serving caps for public shares (IDEA-0324) | — |
| 619 | [#22384](https://github.com/developing-today/code/issues/22384) | id: recovering authority across interrupted effects (IDEA-0325) | — |
| 620 | [#22386](https://github.com/developing-today/code/issues/22386) | id: rendition recipe contract (IIIF-style) (IDEA-0328) | — |
| 621 | [#22387](https://github.com/developing-today/code/issues/22387) | id: route serve web-binding content targets (IDEA-0329) | — |
| 622 | [#22388](https://github.com/developing-today/code/issues/22388) | id: self-hosting and interop stance: conformance is proven, not library reuse (IDEA-0332) | — |
| 623 | [#22389](https://github.com/developing-today/code/issues/22389) | id: separate content and authorization positions (IDEA-0333) | — |
| 624 | [#22390](https://github.com/developing-today/code/issues/22390) | id: serve-proxy later slices: stream mapping, priority scheduling, keepalive, resumption (IDEA-0334) | — |
| 625 | [#22391](https://github.com/developing-today/code/issues/22391) | id: server-to-server file sending (TODO.md) (IDEA-0335) | — |
| 626 | [#22392](https://github.com/developing-today/code/issues/22392) | id: source-map sidecar for direct authoring (IDEA-0336) | — |
| 627 | [#22393](https://github.com/developing-today/code/issues/22393) | id: standing approvals for an action class in owner review (IDEA-0337) | — |
| 628 | [#22394](https://github.com/developing-today/code/issues/22394) | id: standing-population caps and per-role event-rate budgets for agent profiles (IDEA-0338) | — |
| 629 | [#22396](https://github.com/developing-today/code/issues/22396) | id: tUF-style rollback as a new channel decision (IDEA-0341) | — |
| 630 | [#22402](https://github.com/developing-today/code/issues/22402) | id: views with explicit rejection reasons and frontier-based "as of" (IDEA-0343) | — |
| 631 | [#22404](https://github.com/developing-today/code/issues/22404) | id: bold font asset in the native shell renderer (IDEA-0345) | — |
| 632 | [#1071](https://github.com/developing-today/code/issues/1071) | id: idea — native TUI client (ratatui) on the shell contract | — |
| 633 | [#23492](https://github.com/developing-today/code/issues/23492) | id web: add accessible name to Show deleted filter checkbox | — |

## Review ownership or PR

30 issues.

| Rank | Issue | Work | Open prerequisites |
| ---: | --- | --- | --- |
| 634 | [#24373](https://github.com/developing-today/code/issues/24373) | id(research): reconcile 60 mismatched Drive suggestion bodies and three repeated title pairs before pickup | — |
| 635 | [#24341](https://github.com/developing-today/code/issues/24341) | id(apps): turn one authorized Atlas quotation into a source-linked Study Card across hosts | — |
| 636 | [#24370](https://github.com/developing-today/code/issues/24370) | id(Launchpad): verify Chat and Forum room links, drafts and reconnects on real phones | — |
| 637 | [#22798](https://github.com/developing-today/code/issues/22798) | id(client): keep an active notebook usable across primary loss, peer sync and automatic return | — |
| 638 | [#21852](https://github.com/developing-today/code/issues/21852) | id(apps,sync): declare bounded offline working sets and show local readiness (IDEA-0369) | — |
| 639 | [#22280](https://github.com/developing-today/code/issues/22280) | id: service-worker offline and local-first web apps (IDEA-0213) | — |
| 640 | [#22587](https://github.com/developing-today/code/issues/22587) | id(preservation): recover one archived app on a clean offline host using its rights-cleared dependencies | — |
| 641 | [#22770](https://github.com/developing-today/code/issues/22770) | id(gui): compare Iced and software-rendered Slint with the same Study Cards guest | — |
| 642 | [#24344](https://github.com/developing-today/code/issues/24344) | id(sim): compare dense slot export with sorting and periodic replay checkpoints | — |
| 643 | [#24348](https://github.com/developing-today/code/issues/24348) | id(sim): separate relationship indexing, cache reuse and group fragmentation in Flecs | — |
| 644 | [#22773](https://github.com/developing-today/code/issues/22773) | id(sim): test fixed-step contact replay in Rapier and Avian across a peer handoff | — |
| 645 | [#21847](https://github.com/developing-today/code/issues/21847) | feat(id): present an unchanged Sketch world in Godot desktop and web exports | — |
| 646 | [#22076](https://github.com/developing-today/code/issues/22076) | id: peer/hosted equivalence fixture (IDEA-0021) | — |
| 647 | [#22594](https://github.com/developing-today/code/issues/22594) | id(presenters): navigate a shared TV and private companion with D-pad only | — |
| 648 | [#22590](https://github.com/developing-today/code/issues/22590) | id(apps): organize permitted references into a portable reading shelf with collections and tags | — |
| 649 | [#3125](https://github.com/developing-today/code/issues/3125) | atlas: provenance registry (chunk occurrences), content-addressed extracts, multi-DB vector resolution | — |
| 650 | [#13710](https://github.com/developing-today/code/issues/13710) | impl(id): keyless-custody login — OIDC account-pointer binding and OPAQUE password login over a client-held ID key | — |
| 651 | [#13843](https://github.com/developing-today/code/issues/13843) | main-broken: developing-today/code id e2e nightly — layered breaks (bevy pin split, fmt drift, harness E0277/E0308; cache-throttle cause disproven) | — |
| 652 | [#7938](https://github.com/developing-today/code/issues/7938) | id: implement: native Android client v1 — slices from the #5780 design | — |
| 653 | [#10187](https://github.com/developing-today/code/issues/10187) | Cloud-backed storage evidence run with strict preflight validator | — |
| 654 | [#795](https://github.com/developing-today/code/issues/795) | id phase-3: P3.7 real-network holepunch and n0 QAD results — phone leg via #1831 + labelled VM emulation | — |
| 655 | [#2803](https://github.com/developing-today/code/issues/2803) | id: implement: pkgs/id currency client API — the §7 app-facing function surface from #2041 (gated on #2251 spec) | — |
| 656 | [#5528](https://github.com/developing-today/code/issues/5528) | id: implement Jurisdiction-partitioned hosted worlds and world blobs (design #3397) | — |
| 657 | [#5536](https://github.com/developing-today/code/issues/5536) | id: implement ID conversion engine - linked transfer pairs and rate authorisation (design #2063) | — |
| 658 | [#5753](https://github.com/developing-today/code/issues/5753) | id: research/design: fork a Rust KDL stack for ID — universal + multiple annotations, upstream archaeology, fork-base selection (extends #5688) | — |
| 659 | [#8546](https://github.com/developing-today/code/issues/8546) | id: implement program update channels + update flow into worlds (from #6293) | — |
| 660 | [#10070](https://github.com/developing-today/code/issues/10070) | id(currency): production currencies v1 — remainder after the graph-native fold (#5522 successor) | — |
| 661 | [#13107](https://github.com/developing-today/code/issues/13107) | impl(atlas): D1 hot-cache measurement report for the storage-economics prototype | — |
| 662 | [#13816](https://github.com/developing-today/code/issues/13816) | Board theme rendering follow-ups (post-#6163) | — |
| 663 | [#18039](https://github.com/developing-today/code/issues/18039) | deps(pkgs/id): iroh stack bump (blobs 0.105 / gossip 0.103) blocked until iroh-docs moves — PR #17714 verified non-compiling | — |

## Start with a child

16 issues.

| Rank | Issue | Work | Open prerequisites |
| ---: | --- | --- | --- |
| 664 | [#23605](https://github.com/developing-today/code/issues/23605) | ID Midway 8/8 · Large simulations and strategy — eight Roc games | — |
| 665 | [#20788](https://github.com/developing-today/code/issues/20788) | Research-inventory triage into issue-ready packets | — |
| 666 | [#21513](https://github.com/developing-today/code/issues/21513) | ID research supplements — deepening the Phase 1 research topics with sourced, annotated documentation | — |
| 667 | [#20792](https://github.com/developing-today/code/issues/20792) | ID docs-versus-code drift audit | — |
| 668 | [#8983](https://github.com/developing-today/code/issues/8983) | epic: Atlas program — unified search and memory index over every corpus | — |
| 669 | [#18437](https://github.com/developing-today/code/issues/18437) | ID research fan-out: corpus mining, research tracks, aggregation, book expansion, build-out | — |
| 670 | [#13658](https://github.com/developing-today/code/issues/13658) | story: our own OIDC/SAML/SSO identity provider | — |
| 671 | [#8987](https://github.com/developing-today/code/issues/8987) | epic: Turso + Cloudflare integration — databases, edge, gateway, and DNS | — |
| 672 | [#9078](https://github.com/developing-today/code/issues/9078) | epic: hosted editions — PM service, ID service, and fleet tool as workable Cloudflare Workers equivalents (multi-tenant Turso/R2 architecture) | — |
| 673 | [#9106](https://github.com/developing-today/code/issues/9106) | epic: ID/Atlas extensible primitives, federation, namespaces — major design iteration (2026-11-12 directive) | — |
| 674 | [#12238](https://github.com/developing-today/code/issues/12238) | plan: results first — priorities and order of work (2026-11-21) | — |
| 675 | [#20785](https://github.com/developing-today/code/issues/20785) | Spec-gen producer programme — work fitted to a no-compile, high-iteration worker | — |
| 676 | [#23602](https://github.com/developing-today/code/issues/23602) | ID Midway 5/8 · Console platforming and exploration — eight Roc games | — |
| 677 | [#8989](https://github.com/developing-today/code/issues/8989) | epic: SaaS service — ID, Atlas, and fleet as a managed service | — |
| 678 | [#12462](https://github.com/developing-today/code/issues/12462) | epic(id): maintenance | — |
| 679 | [#13240](https://github.com/developing-today/code/issues/13240) | ID program — full investigation, design completion &amp; build-out (program tracking) | — |

## Recheck hold

46 issues.

| Rank | Issue | Work | Open prerequisites |
| ---: | --- | --- | --- |
| 680 | [#22592](https://github.com/developing-today/code/issues/22592) | id(apps): show next departures offline from a bounded GTFS schedule | — |
| 681 | [#13647](https://github.com/developing-today/code/issues/13647) | id: embedded presenter slice — rotary-knob input: the knob as a carrier for the touch verb vocabulary (S3-Knob-Touch-LCD-1.8 / P4-Knob-Touch-AMOLED-1.75) | — |
| 682 | [#12229](https://github.com/developing-today/code/issues/12229) | id: test pkgs/id changes before they merge (batched gate) | — |
| 683 | [#3898](https://github.com/developing-today/code/issues/3898) | id: partition-scoped world routing, names, and admission (from #3397 Phase 2) | — |
| 684 | [#10192](https://github.com/developing-today/code/issues/10192) | Implement ordered lifecycle hooks and fixed acceptance gate | — |
| 685 | [#15056](https://github.com/developing-today/code/issues/15056) | id(phase-14): hub open-worlds ceiling (256) makes the 10x stress tier unreachable in the harness — tier-sized hub limits for world_bench, then re-run | — |
| 686 | [#13643](https://github.com/developing-today/code/issues/13643) | id: embedded presenter slice (Tanmatsu class A) — world presenter as an AppFS app on ESP32-P4 | — |
| 687 | [#21855](https://github.com/developing-today/code/issues/21855) | id: share a locally hosted app with one verifiable invitation and join from a second client (IDEA-0631) | — |
| 688 | [#2723](https://github.com/developing-today/code/issues/2723) | id: implement grant lifecycle per #2254 spec — registry, pending holds, attestations, clawback/debt, revocation policy | — |
| 689 | [#194](https://github.com/developing-today/code/issues/194) | Seitan V2 (P6.1): check the Keybase server side, old-style invites, and a real accept before P6.3 | — |
| 690 | [#1080](https://github.com/developing-today/code/issues/1080) | epic(cluster): hardware inventory &amp; first-node selection | — |
| 691 | [#1083](https://github.com/developing-today/code/issues/1083) | epic(cluster): basement power &amp; space | — |
| 692 | [#1826](https://github.com/developing-today/code/issues/1826) | P3.7 test access: #1831 Android phone peer + laptop VM NAT emulation | — |
| 693 | [#2262](https://github.com/developing-today/code/issues/2262) | id: partial-holder re-serving while downloading, under LIST 8 serving budgets | — |
| 694 | [#2292](https://github.com/developing-today/code/issues/2292) | id: build: TigerBeetle cluster provisioning — RTT mesh gate, 6-replica format, dead-replica runbook + rehearsal | — |
| 695 | [#5674](https://github.com/developing-today/code/issues/5674) | id: design: Wire format &amp; transport adapters — postcard schema, non-UDP carriers, relays/proxies | — |
| 696 | [#5893](https://github.com/developing-today/code/issues/5893) | id: design: CI tiering for adversarial &amp; benchmark suites (from #5685) | — |
| 697 | [#5955](https://github.com/developing-today/code/issues/5955) | id: design program: worlds — advanced Roc libraries, capabilities, permissions, dynamic user functions, licensing (2026-11-04 brief) | — |
| 698 | [#6073](https://github.com/developing-today/code/issues/6073) | ops(lab): rack Dell switch 1 — rails, firmware, initial config, config stored, labels | — |
| 699 | [#6074](https://github.com/developing-today/code/issues/6074) | ops(lab): rack Dell switch 2 — rails, firmware, initial config, config stored, labels | — |
| 700 | [#6075](https://github.com/developing-today/code/issues/6075) | ops(lab): rack Dell switch 3 — rails, firmware, initial config, config stored, labels | — |
| 701 | [#7612](https://github.com/developing-today/code/issues/7612) | id: implement native graph navigation API v1 (per #5831 decision record) | — |
| 702 | [#9098](https://github.com/developing-today/code/issues/9098) | bench(atlas): embed-storage economics — vectors+hash+metadata in Turso, raw content content-addressed (feeds #9084) | — |
| 703 | [#9109](https://github.com/developing-today/code/issues/9109) | epic(atlas): Part C — Atlas-facing: storage economics, benchmarks, ID search, recommendations | — |
| 704 | [#10284](https://github.com/developing-today/code/issues/10284) | Refine ID/Atlas sequencing as component designs land | — |
| 705 | [#10405](https://github.com/developing-today/code/issues/10405) | Design mill supplement: middle-road fleet MCP, ID graph publication, transitive capability purity | — |
| 706 | [#11213](https://github.com/developing-today/code/issues/11213) | atlas(#6666 slice 3): persistent embedded replicas for internal/public (libsql local-copy, design 5.5) | — |
| 707 | [#12819](https://github.com/developing-today/code/issues/12819) | id(phase-14): shells v2 slice 3 — native GA packaging, distribution, and release gate (#6297) | — |
| 708 | [#14056](https://github.com/developing-today/code/issues/14056) | id: implement the feature-composition plan — cargo-feature catalogue, named build profiles, Roc composer as a feature (succeeds #5788) | — |
| 709 | [#14918](https://github.com/developing-today/code/issues/14918) | id: complete serve-proxy protocol after codec and mux-credit slices | — |
| 710 | [#15112](https://github.com/developing-today/code/issues/15112) | id-world slice 4 of #14862: three-machine demonstration — Actions serves, Blacksmith and laptop play, one shared artifact | — |
| 711 | [#15577](https://github.com/developing-today/code/issues/15577) | perf(id): add a hub-level fair guest scheduler | — |
| 712 | [#15950](https://github.com/developing-today/code/issues/15950) | id(phase-14) v3 step 6 follow-up: shared-worlds spike hosted-edge parity run | — |
| 713 | [#17176](https://github.com/developing-today/code/issues/17176) | B30 implementation increment (contingent): b30_search_integrity.rs + federation_b30.rs per the #10279 threat model | — |
| 714 | [#19836](https://github.com/developing-today/code/issues/19836) | &#91;C-6305-S2&#93; id: trigger world checkpoints from journal byte growth | — |
| 715 | [#19977](https://github.com/developing-today/code/issues/19977) | Scale &amp; performance v4: measure public world-month cost | — |
| 716 | [#21827](https://github.com/developing-today/code/issues/21827) | id: resolve hosted caller jurisdiction for Rust world sessions | — |
| 717 | [#13632](https://github.com/developing-today/code/issues/13632) | id: embedded presenter slice 1 — round-panel hello-world presenter (GC9A01 + CST816S, bridge-fed glance card, touch back-channel) | — |
| 718 | [#13646](https://github.com/developing-today/code/issues/13646) | id: embedded presenter slice — e-paper presenter (M5Paper class): refresh discipline and ambient-first cards on monochrome e-paper | — |
| 719 | [#15022](https://github.com/developing-today/code/issues/15022) | id: native GUI client — first Bevy application slice | — |
| 720 | [#1093](https://github.com/developing-today/code/issues/1093) | epic(cluster): ESP32 wing | — |
| 721 | [#5783](https://github.com/developing-today/code/issues/5783) | id: design: ESP32 hardware platform line — boards, provisioning, firmware lifecycle, OTA, power | — |
| 722 | [#6297](https://github.com/developing-today/code/issues/6297) | id(phase-14): More shells (mobile, native, hardware) — v2 — outline: native &amp; TUI completion | — |
| 723 | [#6381](https://github.com/developing-today/code/issues/6381) | &#91;Innovation&#93; AI-Powered File Management Integration | — |
| 724 | [#7572](https://github.com/developing-today/code/issues/7572) | id: spill v2 phase 1 — pool roster, reader-then-holder eligibility, automatic lease failover (#5787) | — |
| 725 | [#10236](https://github.com/developing-today/code/issues/10236) | Evaluate query-language options without selecting one by default | — |

## Resolve prerequisite first

26 issues.

| Rank | Issue | Work | Open prerequisites |
| ---: | --- | --- | --- |
| 726 | [#21845](https://github.com/developing-today/code/issues/21845) | id(apps): tap an NFC tag to preview an existing ID object across readers (IDEA-0661) | [#7938](https://github.com/developing-today/code/issues/7938) |
| 727 | [#21849](https://github.com/developing-today/code/issues/21849) | research(id): qualify Unity and Unreal packaging for the ID shell contract | [#21467](https://github.com/developing-today/code/issues/21467) |
| 728 | [#18633](https://github.com/developing-today/code/issues/18633) | bench(atlas/A7): Worker-side fan-out and hot-shard DO arms | [#18632](https://github.com/developing-today/code/issues/18632) |
| 729 | [#9133](https://github.com/developing-today/code/issues/9133) | research(atlas): benchmark harness — D1 vs R2 vs laptop redb vs laptop Turso, shards x growth | [#10187](https://github.com/developing-today/code/issues/10187) |
| 730 | [#9135](https://github.com/developing-today/code/issues/9135) | research(atlas): tenant store placement — in-D1 vs SQLite files synced to S3/R2 | [#10187](https://github.com/developing-today/code/issues/10187) |
| 731 | [#1085](https://github.com/developing-today/code/issues/1085) | epic(cluster): storage assembly &amp; design validation | [#1080](https://github.com/developing-today/code/issues/1080), [#1083](https://github.com/developing-today/code/issues/1083) |
| 732 | [#1086](https://github.com/developing-today/code/issues/1086) | epic(cluster): TALM + Talos bootstrap | [#1080](https://github.com/developing-today/code/issues/1080), [#1083](https://github.com/developing-today/code/issues/1083), [#1085](https://github.com/developing-today/code/issues/1085) |
| 733 | [#1087](https://github.com/developing-today/code/issues/1087) | epic(cluster): Cozystack platform | [#1086](https://github.com/developing-today/code/issues/1086), [#6077](https://github.com/developing-today/code/issues/6077) |
| 734 | [#1088](https://github.com/developing-today/code/issues/1088) | epic(cluster): platform services | [#1085](https://github.com/developing-today/code/issues/1085), [#1087](https://github.com/developing-today/code/issues/1087) |
| 735 | [#1092](https://github.com/developing-today/code/issues/1092) | epic(cluster): first workload - the ID app | [#1087](https://github.com/developing-today/code/issues/1087), [#1088](https://github.com/developing-today/code/issues/1088) |
| 736 | [#2295](https://github.com/developing-today/code/issues/2295) | id: build: grant vesting reconciler and control-plane↔ledger drift alarm | [#2294](https://github.com/developing-today/code/issues/2294) |
| 737 | [#3899](https://github.com/developing-today/code/issues/3899) | id: world lifecycle and migration — tombstone, verified export/import as new world (from #3397 Phase 4) | [#3898](https://github.com/developing-today/code/issues/3898) |
| 738 | [#5755](https://github.com/developing-today/code/issues/5755) | atlas core consumer wiring: fleet atlas-search fan-out over the TursoDB shard core (tier ceilings, merge, --expand hydration) | [#11213](https://github.com/developing-today/code/issues/11213) |
| 739 | [#6077](https://github.com/developing-today/code/issues/6077) | ops(lab): cluster interconnect — connect the dozen cluster machines + 2–3 mini PCs | [#6073](https://github.com/developing-today/code/issues/6073), [#6074](https://github.com/developing-today/code/issues/6074), [#6075](https://github.com/developing-today/code/issues/6075) |
| 740 | [#9935](https://github.com/developing-today/code/issues/9935) | id: partition-local world blobs — per-jurisdiction R2 binding, world-reference indexing, local dedup + safe GC (design #3397 Phase 3, #5528 split) | [#3898](https://github.com/developing-today/code/issues/3898) |
| 741 | [#10054](https://github.com/developing-today/code/issues/10054) | id(phase-14) v3 step 6: shared-worlds conformance + spike run (#6302) | [#15950](https://github.com/developing-today/code/issues/15950) |
| 742 | [#10214](https://github.com/developing-today/code/issues/10214) | Add durable outbox recovery and at-least-once hook delivery | [#10192](https://github.com/developing-today/code/issues/10192) |
| 743 | [#10267](https://github.com/developing-today/code/issues/10267) | Wire versioned public module exports and verify Rust/TypeScript conformance | [#10192](https://github.com/developing-today/code/issues/10192) |
| 744 | [#10665](https://github.com/developing-today/code/issues/10665) | id(phase-14 v4 step 4): host trust boundary + operator surface spike (listed, hired, drained mid-work) | [#10054](https://github.com/developing-today/code/issues/10054) |
| 745 | [#13795](https://github.com/developing-today/code/issues/13795) | SAML S3 — first real SP onboarding (blocked: consumer to be named) | [#13794](https://github.com/developing-today/code/issues/13794) |
| 746 | [#13796](https://github.com/developing-today/code/issues/13796) | SAML S4 — doors for SAML + SAML key rollover parity | [#13411](https://github.com/developing-today/code/issues/13411) |
| 747 | [#19978](https://github.com/developing-today/code/issues/19978) | Scale &amp; performance v4: add host-class public-target CI gates | [#19977](https://github.com/developing-today/code/issues/19977) |
| 748 | [#6298](https://github.com/developing-today/code/issues/6298) | id(phase-14): More shells (mobile, native, hardware) — v3 — outline: hardware shell | [#6297](https://github.com/developing-today/code/issues/6297) |
| 749 | [#6286](https://github.com/developing-today/code/issues/6286) | id(phase-14): Hosted worlds &amp; always-on hosting — v4 — outline: public-server operation | [#6285](https://github.com/developing-today/code/issues/6285) |
| 750 | [#7573](https://github.com/developing-today/code/issues/7573) | id: spill v2 phase 2 — read replicas with position-watermark staleness contract (#5787) | [#7572](https://github.com/developing-today/code/issues/7572) |
| 751 | [#7574](https://github.com/developing-today/code/issues/7574) | id: spill v2 phase 3 — multi-world spill admission control and fairness budgets (#5787) | [#7572](https://github.com/developing-today/code/issues/7572), [#7573](https://github.com/developing-today/code/issues/7573) |

## Reconcile source before pickup

64 issues.

The December 12 rows are a historical snapshot. The December 13 seed dispositions are recorded in [proposal-review.md](proposal-review.md) and [the row-by-row reconciliation](evidence/proposal-reconciliation-2026-12-13.csv): one body correction, four duplicate closures, and three title pairs reconciled; 56 mismatched filings remain.

Under [#24373](https://github.com/developing-today/code/issues/24373), compare the proposal in the body with the candidate source for the GitHub title. Source columns show the batch suffix in SUGGESTED_ISSUES and the item number or ordinal. A match only identifies text to review. At the December 12 census, [#23042](https://github.com/developing-today/code/issues/23042) named a simulation SDK while its text matched the storage proposal in [#23041](https://github.com/developing-today/code/issues/23041). [#22899](https://github.com/developing-today/code/issues/22899) named ECS workload classes while its body described clock drift. The December 13 dispositions are linked above.

The comparison used the title field or leading proposal heading before a topic suffix, ignoring case, punctuation and spacing. Of 60 differing headings, 52 also repeat the matched issue’s proposal text before the metadata footer. The other eight need direct source checks because the linked issue itself can have a different body. Three pairs repeat a GitHub title. Two members of those pairs also have heading conflicts, giving 64 distinct rows. No title match alone is a reason to close or overwrite an issue.

| Rank | Issue and GitHub title | Filed source | Candidate source for title | Body heading matches | Same GitHub title |
| ---: | --- | --- | --- | --- | --- |
| 752 | [#22839](https://github.com/developing-today/code/issues/22839) perf(id-worlds): measure 64/128/256-member hot-world fan-out and batched-append curve before raising 256 cap | 20788-b10 · 11 | Check duplicate | Same row | [#22840](https://github.com/developing-today/code/issues/22840) |
| 753 | [#22840](https://github.com/developing-today/code/issues/22840) perf(id-worlds): measure 64/128/256-member hot-world fan-out and batched-append curve before raising 256 cap | 20788-b10 · 11 | Check duplicate | Same row | [#22839](https://github.com/developing-today/code/issues/22839) |
| 754 | [#22844](https://github.com/developing-today/code/issues/22844) test(id-store): add two-host-plus-backstop mid-partition blob GC safety proof | 20788-b10 · 13 | Check duplicate | Same row | [#22851](https://github.com/developing-today/code/issues/22851) |
| 755 | [#22845](https://github.com/developing-today/code/issues/22845) Spec verified filtered sync streams and adaptive PoW for public rendezvous | 21513-b1 · 3 | Check duplicate | Same row | [#22849](https://github.com/developing-today/code/issues/22849) |
| 756 | [#22849](https://github.com/developing-today/code/issues/22849) Spec verified filtered sync streams and adaptive PoW for public rendezvous | 21513-b20 · 1 | 21513-b1 · 3 | [#22848](https://github.com/developing-today/code/issues/22848) | [#22845](https://github.com/developing-today/code/issues/22845) |
| 757 | [#22850](https://github.com/developing-today/code/issues/22850) feat(id-core): implement versioned signed threat-list feeds (FeedHead/FeedDelta) with local overrides | 21513-b20 · 1 | 20788-b3 · 10 | [#22848](https://github.com/developing-today/code/issues/22848) | — |
| 758 | [#22851](https://github.com/developing-today/code/issues/22851) test(id-store): add two-host-plus-backstop mid-partition blob GC safety proof | 21513-b20 · 1 | 20788-b10 · 13 | [#22848](https://github.com/developing-today/code/issues/22848) | [#22844](https://github.com/developing-today/code/issues/22844) |
| 759 | [#22861](https://github.com/developing-today/code/issues/22861) Standardize petname vs. remote nickname UI distinction in shared ID spaces | 21513-b10 · 1 | 21513-b20 · 3 | [#22860](https://github.com/developing-today/code/issues/22860) | — |
| 760 | [#22871](https://github.com/developing-today/code/issues/22871) Add bounded-range bit quantization and MTU-capped priority accumulators to Track D ECS snapshot delta replication (IDEA-0457) | 20788-b10 · 2 | 21513-b10 · 3 | [#22870](https://github.com/developing-today/code/issues/22870) | — |
| 761 | [#22888](https://github.com/developing-today/code/issues/22888) feat(id): implement signed world/app listing records, discovery v4 budgets/attestations, and arithmetic v1 recommendations | 20788-b1 · 1 | 20788-b3 · 18 | [#22895](https://github.com/developing-today/code/issues/22895) | — |
| 762 | [#22889](https://github.com/developing-today/code/issues/22889) Willow-style 3D (subspace, path_prefix, time_range) AreaOfInterest + Negentropy/RBSR catch-up sync | 20788-b1 · 1 | 21513-b11 · 2 | [#22895](https://github.com/developing-today/code/issues/22895) | — |
| 763 | [#22891](https://github.com/developing-today/code/issues/22891) feat(id-caps): add platform operand and optional specialization degradation to embed/integrate composition algebra | 20788-b1 · 1 | 20788-b10 · 5 | [#22895](https://github.com/developing-today/code/issues/22895) | — |
| 764 | [#22892](https://github.com/developing-today/code/issues/22892) Design multi-slot DEK key-wrapping for WebAuthn PRF passkeys and SLIP-0039 recovery shares | 20788-b1 · 1 | 21513-b22 · 2 | [#22895](https://github.com/developing-today/code/issues/22895) | — |
| 765 | [#22899](https://github.com/developing-today/code/issues/22899) feat(id-caps,id-worlds): declare ECS workload performance classes in PlatformDeclaration and scan component-access sets | 21513-b23 · 1 | 20788-b10 · 6 | [#22897](https://github.com/developing-today/code/issues/22897) | — |
| 766 | [#22902](https://github.com/developing-today/code/issues/22902) Add HDR Histogram p50/p95/p99 latency reporting to local ID fold and search benchmarks | 21513-b12 · 1 | 21513-b23 · 2 | [#22901](https://github.com/developing-today/code/issues/22901) | — |
| 767 | [#22911](https://github.com/developing-today/code/issues/22911) feat(id-core,id-store): enforce reconstruction-as-admission and zero-trust shared memo cache verification with B18 probe isolation | 21513-b12 · 3 | 20788-b3 · 5 | [#22910](https://github.com/developing-today/code/issues/22910) | — |
| 768 | [#22912](https://github.com/developing-today/code/issues/22912) Preserve UTF-8 cluster-offset mapping for BiDi and ligature cursor hit-testing in the native shell | 21513-b12 · 3 | 21513-b24 · 1 | [#22910](https://github.com/developing-today/code/issues/22910) | — |
| 769 | [#22913](https://github.com/developing-today/code/issues/22913) feat(id-worlds): build Habitat Oracle-style operator-as-participant tooling with visible, bounded in-world powers | 21513-b12 · 3 | 20788-b10 · 9 | [#22910](https://github.com/developing-today/code/issues/22910) | — |
| 770 | [#22914](https://github.com/developing-today/code/issues/22914) feat(id-store,id-sync): build thundering-herd-proof namespace resolution and four-layer zero-monopoly discovery fabric | 20788-b7 · 1 | 20788-b3 · 6 | [#22916](https://github.com/developing-today/code/issues/22916) | — |
| 771 | [#22915](https://github.com/developing-today/code/issues/22915) singleflight coalescing, RFC 2308 negative caching, and RFC 8767 serve-stale in ID's namespace resolver | 20788-b7 · 1 | 21513-b12 · 4 | [#22916](https://github.com/developing-today/code/issues/22916) | — |
| 772 | [#22920](https://github.com/developing-today/code/issues/22920) Benchmark Negentropy range fingerprinting vs. Rateless IBLT for offline ID peer catch-up | 21513-b13 · 1 | 21513-b24 · 3 | [#22921](https://github.com/developing-today/code/issues/22921) | — |
| 773 | [#22922](https://github.com/developing-today/code/issues/22922) design(id): define reader searchable-corpus authorization boundary and end-to-end Alice/Bea/Cy board-post proof fixture | 20788-b7 · 10 | 20788-b3 · 8 | [#22923](https://github.com/developing-today/code/issues/22923) | — |
| 774 | [#22923](https://github.com/developing-today/code/issues/22923) feat(id-caps,id-worlds): unify platform specialization declarations (#18744/#18746) and add gatherer pipeline phase records | 21513-b13 · 1 | 20788-b7 · 10 | [#22921](https://github.com/developing-today/code/issues/22921) | — |
| 775 | [#22927](https://github.com/developing-today/code/issues/22927) Prototype OpenMLS epoch-exporter key derivation for encrypted ID journal chunks | 21513-b13 · 2 | 21513-b25 · 1 | [#22926](https://github.com/developing-today/code/issues/22926) | — |
| 776 | [#22929](https://github.com/developing-today/code/issues/22929) feat(id-worlds,id-cli): implement five-year runnable archive compat shims and five-stage RFC 9745/8594 deprecation lifecycle | 21513-b25 · 2 | 20788-b7 · 12 | [#22932](https://github.com/developing-today/code/issues/22932) | — |
| 777 | [#22930](https://github.com/developing-today/code/issues/22930) design(id-store): evaluate staged Redis hot-store and Redpanda graph-change feed backends behind store ports | 21513-b25 · 2 | 20788-b4 · 10 | [#22932](https://github.com/developing-today/code/issues/22932) | — |
| 778 | [#22931](https://github.com/developing-today/code/issues/22931) Static AST cost budgets, capability-isolated DataLoader, and Trusted Documents for ID's GraphQL surface | 20788-b7 · 12 | 21513-b13 · 3 | [#22929](https://github.com/developing-today/code/issues/22929) | — |
| 779 | [#22940](https://github.com/developing-today/code/issues/22940) feat(id-store): verify native-spill fenced write-lease transfer and delayed old-epoch commit guard (#2819) | 21513-b26 · 1 | 20788-b4 · 12 | [#22942](https://github.com/developing-today/code/issues/22942) | — |
| 780 | [#22946](https://github.com/developing-today/code/issues/22946) Four-tier behavioral-divergence severity tags (cosmetic / ergonomic / functional_degraded / unsupported) in pre-connect inspection | 21513-b26 · 2 | 21513-b14 · 2 | [#22948](https://github.com/developing-today/code/issues/22948) | — |
| 781 | [#22948](https://github.com/developing-today/code/issues/22948) Backend-Agnostic Retained 2D Scene Graph with Vello/WebGPU and CPU Raster Fallback | 20788-b4 · 14 | 21513-b26 · 2 | [#22947](https://github.com/developing-today/code/issues/22947) | — |
| 782 | [#22952](https://github.com/developing-today/code/issues/22952) Dual-mode fair randomness (commit-reveal P2P + RFC 9381 VRF / drand hub) helper contract for classic conformance games | 20788-b4 · 15 | 21513-b14 · 3 | [#22951](https://github.com/developing-today/code/issues/22951) | — |
| 783 | [#22953](https://github.com/developing-today/code/issues/22953) Read-Only PR vs. Trusted Publisher Split for Shared Nix and CAS Build Caches | 20788-b4 · 15 | 21513-b26 · 3 | [#22951](https://github.com/developing-today/code/issues/22951) | — |
| 784 | [#22959](https://github.com/developing-today/code/issues/22959) feat(id-caps,id-groups): bound invite delegation depth/leakage, move use-count bounds host-local, and add ID-set counting (§9 item 4) | 20788-b4 · 17 | 20788-b7 · 18 | [#22962](https://github.com/developing-today/code/issues/22962) | — |
| 785 | [#22960](https://github.com/developing-today/code/issues/22960) Define JournalEntry header/payload split and signed JournalCheckpoint schema (IDEA-0449) | 21513-b27 · 1 | 21513-b15 · 1 | [#22961](https://github.com/developing-today/code/issues/22961) | — |
| 786 | [#22964](https://github.com/developing-today/code/issues/22964) Specify stateless HTTP gateway contract (RFC 9110/9421/9457) for external entity creation | 20788-b4 · 18 | 21513-b15 · 2 | [#22967](https://github.com/developing-today/code/issues/22967) | — |
| 787 | [#22965](https://github.com/developing-today/code/issues/22965) Capability-Boundary Adapter for External VC 2.0 / SD-JWT Attestations | 21513-b15 · 2 | 21513-b27 · 2 | [#22964](https://github.com/developing-today/code/issues/22964) | — |
| 788 | [#22966](https://github.com/developing-today/code/issues/22966) feat(id-store,id-ui): separate content/auth history positions, add privacy-aware history responses, frontier views, and fork quarantine option | 21513-b15 · 2 | 20788-b7 · 19 | [#22964](https://github.com/developing-today/code/issues/22964) | — |
| 789 | [#22973](https://github.com/developing-today/code/issues/22973) Release Unwind Metadata, Open-Loop HdrHistogram Benchmarks, and dhat-rs Allocation Budgets | 21513-b15 · 4 | 21513-b27 · 4 | [#22974](https://github.com/developing-today/code/issues/22974) | — |
| 790 | [#22974](https://github.com/developing-today/code/issues/22974) Add client-side TOFU pinning and target-flip structural diff prompt for mutable upstream names | 20788-b4 · 2 | 21513-b15 · 4 | [#22976](https://github.com/developing-today/code/issues/22976) | — |
| 791 | [#22981](https://github.com/developing-today/code/issues/22981) feat(id-serve): complete publications slice 3, route #2146 web-binding content targets, and implement read-only /view/&#42;name page | 20788-b4 · 20 | 20788-b7 · 22 | [#22982](https://github.com/developing-today/code/issues/22982) | — |
| 792 | [#23005](https://github.com/developing-today/code/issues/23005) Explicit File-I/O Policy for Mutable Journals vs. Read-Only Immutable memmap2 Segments | 20788-b4 · 9 | 21513-b29 · 2 | [#23006](https://github.com/developing-today/code/issues/23006) | — |
| 793 | [#23009](https://github.com/developing-today/code/issues/23009) Hybrid X25519MLKEM768 Transport Adoption and Merkle-Batched Signature Agility | 20788-b5 · 1 | 21513-b29 · 3 | [#23010](https://github.com/developing-today/code/issues/23010) | — |
| 794 | [#23022](https://github.com/developing-today/code/issues/23022) test(id-sync): add resolver non-disclosure fixture and direct/relay/hosted route-pair parity oracle | 21513-b30 · 1 | 20788-b5 · 11 | [#23021](https://github.com/developing-today/code/issues/23021) | — |
| 795 | [#23042](https://github.com/developing-today/code/issues/23042) feat(id-sim-sdk): build pure Roc deterministic simulation SDK (R5) and declare floating-point determinism policy | 20788-b5 · 15 | 20788-b7 · 5 | [#23041](https://github.com/developing-today/code/issues/23041) | — |
| 796 | [#23050](https://github.com/developing-today/code/issues/23050) Observability: Define optional Linux eBPF/USDT latency probe conventions for storage and socket hot paths | 20788-b5 · 17 | 21513-b31 · 3 | [#23049](https://github.com/developing-today/code/issues/23049) | — |
| 797 | [#23057](https://github.com/developing-today/code/issues/23057) Pin max_memory_pages, NaN canonicalization, and SLSA v1.0 parameter split in ID-PCAP-v1 | 20788-b7 · 8 | 21513-b2 · 3 | [#23058](https://github.com/developing-today/code/issues/23058) | — |
| 798 | [#23067](https://github.com/developing-today/code/issues/23067) feat(id-economy): define invariant-tested currency backend port (Redis/multi-Turso/TigerBeetle) and ship TigerBeetle binding (#2292) | 21513-b3 · 1 | 20788-b8 · 10 | [#23066](https://github.com/developing-today/code/issues/23066) | — |
| 799 | [#23069](https://github.com/developing-today/code/issues/23069) CLI: Standardize --json/--ndjson output, stderr separation, and non-TTY behavior across ID commands | 20788-b5 · 3 | 21513-b32 · 3 | [#23068](https://github.com/developing-today/code/issues/23068) | — |
| 800 | [#23070](https://github.com/developing-today/code/issues/23070) Enforce SparseSet transient-tag placement, clamped catch-up steps, and CausalBoundaryEvents in id-ecs-sim | 20788-b8 · 11 | 21513-b3 · 2 | [#23071](https://github.com/developing-today/code/issues/23071) | — |
| 801 | [#23075](https://github.com/developing-today/code/issues/23075) Add channel-isolation conformance tests for CompositionMode::Embed and hash-bound Integrate certification | 20788-b8 · 12 | 21513-b3 · 3 | [#23074](https://github.com/developing-today/code/issues/23074) | — |
| 802 | [#23113](https://github.com/developing-today/code/issues/23113) authoring: id world dev &lt;3000ms p95 save-to-active optimization (#5541), authoring loop, and journal time-travel debugger | 21513-b5 · 3 | 20788-b6 · 12 | [#23112](https://github.com/developing-today/code/issues/23112) | — |
| 803 | [#23119](https://github.com/developing-today/code/issues/23119) docs(research): Track I follow-up — WCAG 2.2/WAI-ARIA lowering, UAX #9/Project Fluent i18n &amp; Opus/WebVTT/MoQ media | 20788-b8 · 21 | 21513-b5 · 4 | [#23121](https://github.com/developing-today/code/issues/23121) | — |
| 804 | [#23120](https://github.com/developing-today/code/issues/23120) Web UI: Standardize Cmd/Ctrl+K command palette on native dialog/inert and central declarative keymap | 21513-b5 · 4 | 21513-b35 · 2 | [#23119](https://github.com/developing-today/code/issues/23119) | — |
| 805 | [#23133](https://github.com/developing-today/code/issues/23133) docs(research): Track I follow-up — OwnerReport v2 bounded OTel schemas &amp; Prio3/IETF PPM private aggregation | 20788-b8 · 23 | 21513-b6 · 2 | [#23132](https://github.com/developing-today/code/issues/23132) | — |
| 806 | [#23134](https://github.com/developing-today/code/issues/23134) feat(id-gallery): build v2 gallery update channels (#6293) and v3 hosted public gallery (#6294) | 21513-b6 · 3 | 20788-b8 · 3 | [#23137](https://github.com/developing-today/code/issues/23137) | — |
| 807 | [#23135](https://github.com/developing-today/code/issues/23135) Track D (D46-D48) - Bounded SPSC/MPSC telemetry &amp; IPC ring buffer policy | 21513-b6 · 3 | 21513-b36 · 1 | [#23137](https://github.com/developing-today/code/issues/23137) | — |
| 808 | [#23136](https://github.com/developing-today/code/issues/23136) ops: multi-TB hub DR with store-specific PITR, non-blocking live restore drills, and monotonic lease_epoch split-brain fencing | 20788-b8 · 3 | 20788-b6 · 17 | [#23134](https://github.com/developing-today/code/issues/23134) | — |
| 809 | [#23138](https://github.com/developing-today/code/issues/23138) Track E (E43-E45) - Strict CSP, Trusted Types, and SRI enforcement for ID web UI | 20788-b8 · 4 | 21513-b36 · 2 | [#23139](https://github.com/developing-today/code/issues/23139) | — |
| 810 | [#23144](https://github.com/developing-today/code/issues/23144) ops: tiered #5685 benchmark and adversarial DoS CI gating | 20788-b8 · 5 | 20788-b6 · 19 | [#23145](https://github.com/developing-today/code/issues/23145) | — |
| 811 | [#23146](https://github.com/developing-today/code/issues/23146) Track I (I43-I45) - Differential oracle harness for ID query/storage refactors | 21513-b7 · 2 | 21513-b36 · 4 | [#23147](https://github.com/developing-today/code/issues/23147) | — |
| 812 | [#23155](https://github.com/developing-today/code/issues/23155) feat(id-economy): add issuer key rotation/compromise recovery, supply-account event marker, and cap-one collectible rules | 20788-b6 · 3 | 20788-b8 · 8 | [#23157](https://github.com/developing-today/code/issues/23157) | — |
| 813 | [#23156](https://github.com/developing-today/code/issues/23156) Track B (B49-B51) - Size-tiered FastCDC chunking and immutable packfile export for large ID blobs | 20788-b6 · 3 | 21513-b37 · 2 | [#23157](https://github.com/developing-today/code/issues/23157) | — |
| 814 | [#23167](https://github.com/developing-today/code/issues/23167) feat(id-embedded): build ESP32 glance card, Tanmatsu AppFS, e-paper ambient card, and rotary-knob presenter slices | 20788-b6 · 9 | 20788-b9 · 10 | [#23168](https://github.com/developing-today/code/issues/23168) | — |
| 815 | [#23173](https://github.com/developing-today/code/issues/23173) feat(id-sync,id-boards): ship delta/binary graph update frames (F12.11, #805) and cross-server board edge resolution | 21513-b9 · 2 | 20788-b9 · 15 | [#23174](https://github.com/developing-today/code/issues/23174) | — |
