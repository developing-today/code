# Super on a phone

18 December 2026 · [Epic #27657](https://github.com/developing-today/code/issues/27657) · [Acceptance plan](../../pkgs/id-explorer/super/phone.md) · [Implementation #27933](https://github.com/developing-today/code/pull/27933) · [Play](https://id-launchpad.developing-today.workers.dev/try/super/)

At reception open the gear and turn on **Click or tap to walk**. Try **Wide** to see more of the route around the desk. Tap a cushion, then press **Stand**. To cancel an approach, move the stick or use a direction key. To jump while sprinting, hold Run and slide onto Jump while steering with the other thumb. The Run menu also offers a toggle or automatic running at the edge of the stick.

Walk north to the arcade. A cabinet opens its own game. Use **Options** for supported game settings, replay and offline controls. **×** returns to the same place. The viewport fills even if the browser keeps its system bars. A direct tap on **Full screen** requests native full screen where available. A game opened after an automatic walk may need this extra tap.

## Review record

The [first integrated run](https://github.com/dezren39/fleet/actions/runs/50422615105) and [final run](https://github.com/dezren39/fleet/actions/runs/50422954676) each passed 362 automated checks plus the browser scenarios. The final run exercised the code at [88a24934](https://github.com/developing-today/code/commit/88a249342ed93d9de84c4863ad6b133a5c900b49) merged as [5e496e5b](https://github.com/developing-today/code/commit/5e496e5bca652c3d8869f049d435c4e6b0a9c6fb). Separate these results from the production checks below.

| Case                   | Evidence                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                    | Limit of the result                                                                                                                                     |
| ---------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------- |
| P1 · #27926            | [Projection checks](../../pkgs/id-explorer/super/camera.test.mjs) cover fixed north, wall constraints, doorway transitions, seated and tube focus, resizing and zoom. Compare [portrait](phone/super-phone-320x568.png) and [landscape](phone/super-phone-740x320.png).                                                                                                                                                                                                                                                                                     | Player visibility takes precedence over a hard wall stop. Reduced motion snaps to the subject.                                                          |
| P2 · #27927            | [Settings](phone/super-settings.png) and [mirrored large controls](phone/super-phone-390x844.png). [Touch tests](../../pkgs/id-explorer/super/phone-smoke.mjs) check non-overlap and 44 px minimum targets, both hands, saved options, simultaneous pointers, cancellation, pad hiding, sprint modes and reset.                                                                                                                                                                                                                                             | Emulated Chromium at 320, 390 and 740 CSS pixels wide. Physical Android WebView, iOS, assistive technology and gamepad feel still need a hardware pass. |
| P3 · #27928            | [Walk tests](../../pkgs/id-explorer/super/walk.test.mjs) verify detours, movement trace validation, closing gates, retargeting and one action on arrival. The [phone journey](../../pkgs/id-explorer/super/arcade-phone.mjs) visits a chosen chair and [approaches Bricks](phone/super-arcade-approach.png).                                                                                                                                                                                                                                                | [Bounded local routes](../../pkgs/id-explorer/super/walk.md) may need a waypoint. #27935 tracks longer paths.                                           |
| P4 · #27929            | Bricks in [portrait](phone/super-bricks-390.png) and [landscape](phone/super-bricks-740.png). The browser starts, pauses, single-steps, rotates and returns to the same coordinates and canvas focus. [Player checks](../../pkgs/id-explorer/player/cabinet-smoke.mjs) enter and leave replay, exercise the isolated offline edition, and remove it. [Direct games](../../pkgs/id-explorer/test/direct-cabinet-smoke.mjs) exercise three sizes each for Wake Rush, Sky Courier and Driftline. Native Rally and Lanterns were exercised separately in Super. | The game keeps its original aspect ratio. This does not certify every game ending or every private save.                                                |
| P5 · #27930 and #27936 | [Seated pose](phone/super-chair.png), [late join and art](../../pkgs/id-explorer/super/seat-art.test.mjs) and [seat competition](../../pkgs/id-explorer/super/seat-lease.test.mjs). The server checks distance, batches, competing and neighboring claims, release and expiration. A delayed denial cannot cancel a later retry.                                                                                                                                                                                                                            | Competition was tested using worker logic and SQLite. Offline seats are provisional.                                                                    |

## Findings and corrections

- The [first pass](https://github.com/developing-today-forks/fleet/actions/runs/50419798264) clipped the joystick at the bottom of a short portrait frame. [Wake Rush at 320 × 490](phone/cabinet-reach-320.png) now fits both controls (#27944). The impact tests now distinguish falling from sitting out of range.
- A [later run](https://github.com/developing-today-forks/fleet/actions/runs/50421002176) missed Run on a mirrored layout. Hit tests now go to the button itself, independent of its inner icon. The test repeats the gesture on a fresh page.
- Route journaling now preserves the new settings and both the standing anchor and seat coordinates. The [allowlist checks](../../pkgs/id-explorer/super/controls.test.mjs) exclude unrelated text (#27943).
- Cached editions keep offline provenance even when the OS reports an active link. The final run brought the browser online while leaving the fixture server unreachable. It verified a starred event in a second game's replay (#27954). An existing offline collection may need removal and a fresh download.
- Integrated #27939, #27946 and #27950. Earlier tap preferences and legacy cabinet links are preserved. A failed partial checkout was recovered with a sparse worktree and a fast-forward push (#27957).

These five cases extend the [original review](status.md). Its counts are historical. Global capacity, complete audited replays across the catalog, device coverage and the other partial or open cases still require their own evidence.

## Timing baseline

[Benchmark source](bench/mobile-route.mjs) · [Run 50423743156](https://github.com/dezren39/fleet/actions/runs/50423743156) on 5e496e5b, Node v24.24.0 and a Xeon Platinum 8573C. Each row has 250 samples after 30 warm-ups. Camera values divide 100 calls per sample. Timings are milliseconds, rounded.

| Operation          |    p50 |    p95 |    p99 | Maximum |
| ------------------ | -----: | -----: | -----: | ------: |
| Short floor route  |  0.048 |  0.107 |  0.226 |   0.266 |
| Desk detour        |  0.238 |  0.473 |  0.625 |   0.726 |
| Reception to Rally |  0.689 |  0.937 |  1.411 |   1.652 |
| Camera projection  | 0.0004 | 0.0010 | 0.0020 |  0.0024 |

These are synchronous CPU measurements. The route measurement includes planning, basic checks and cancellation. A real phone adds touch handling, rendering, display and potentially transport latency. Profile input to first painted marker on slow devices. For the arcade path above 1 ms p99, cache the parts of the obstacle map that stay fixed and invalidate changed gates only. For ten times the reach, route over doors and lanes and refine one visible section at a time (#27935).

## Reproduce on Fleet

Use Node 24 with Playwright 1.55 Chromium and CHROME_BIN set to the headless shell. Run the timing file at the repository root. Run the following from pkgs/id-explorer in a fresh target with its npm dependencies. Fixtures read the public game binaries. Browser state and the two test accounts in the simulated room stay isolated.

```sh
node_modules/.bin/esbuild super/marks.mjs --bundle --minify --format=esm --outfile=/tmp/marks.mjs
node --test super/*.test.mjs test/super*.test.mjs test/cabinet-cache.test.mjs player/run-trail.test.mjs test/replay-cache-ui.test.mjs test/replay-chrome.test.mjs
node super/phone-smoke.mjs
node super/smoke.mjs
node super/online-smoke.mjs
node player/fixture-midway.mjs
MIDWAY_STAGE=starter-stage.cabinet node super/arcade-phone.mjs
MIDWAY_STAGE=starter-stage.cabinet node player/cabinet-smoke.mjs
node test/direct-cabinet-smoke.mjs
```

After publication run `node super/release-smoke.mjs` and `node super/cabinets-smoke.mjs --immersive`. The first uses two temporary guests and checks walking after going offline. The second blocks writes, sockets and cross-site traffic. Each player needs a rendered surface or garden plot. Direct titles need a loaded shell with no site navigation. Their actual game controls are tested separately.

## Checking the integrated release

- The [broader Explorer suite](https://github.com/dezren39/fleet/actions/runs/50424816899) on the merge commit passed 570 tests with six skips and no failures. It overlaps the targeted suites, so the counts cannot be added.
- [Retesting after #27958](https://github.com/developing-today-forks/fleet/actions/runs/50424029824) passed 373 tests and all the phone, cabinet and room scenarios on 6d46f78b. This includes the app services and league checks.
- [Two isolated Chromium phones](https://github.com/dezren39/fleet/actions/runs/50424785480) used the actual hotel UI, two guest identities, a local Worker and SQLite. Lilac sat first. Fern saw the [occupied notice](phone/super-online-seat-taken.png). After Lilac stood, Fern took the [same cushion](phone/super-online-seat-transfer.png). Only the winning pose reached the observer before release. These are generated identities in the fixture.
- To reproduce [the additional scenario](bench/two-phones.mjs), use the same Fleet setup in pkgs/id-explorer. The following creates a disposable copy of the browser harness that loads the scenario before the standard guest checks.

```sh
sed '/^  const a=await joinVisitor/i\  await (await import("../../../doc/super/bench/two-phones.mjs")).phones({joinVisitor,until,capture,count,errors})' super/online-smoke.mjs >super/phone-guests.mjs
node super/phone-guests.mjs
```

## Release tracking

[Deployment 50423555505](https://github.com/developing-today/code/actions/runs/50423555505) follows merge 5e496e5b. The public release must serve that revision or a descendant and pass both release probes. Track publication delay in #27967 and cold start latency in #27731. See [the epic](https://github.com/developing-today/code/issues/27657) for the latest production result.

## Public phone results on December 18

[Publication 50423834207](https://github.com/developing-today/code/actions/runs/50423834207) served 6d46f78b, a descendant of the phone merge. The web and Android jobs have separate outcomes. See #27979 for Android.

The [first probe](https://github.com/dezren39/fleet/actions/runs/50427578211) passed the cabinet checks but timed out during offline control testing. An [instrumented run](https://github.com/dezren39/fleet/actions/runs/50427951855) and [three unchanged repetitions](https://github.com/dezren39/fleet/actions/runs/50428208295) passed. Keep #27981 open until the cause is understood.

- Two temporary visitors saw one another. The phone saw reception and received a server acknowledgement in 826, 929 and 603 ms. Three observations cannot establish a latency percentile.
- The desktop saw the phone depart. The offline phone reloaded through the service worker, retained Wide, tap walking and toggle settings, switched Run on and off, walked to a seat, sat and stood.
- All 22 cabinets passed the immersive startup check. The probe checks 18 game surfaces, a garden and three hosted shells. It does not play through each title.
- [Three Chrome runs](https://github.com/dezren39/fleet/actions/runs/50428539716) exercised manual stepping, restart, replay, cache clearing and notebook state on the successor code. Keep device testing separate from Chromium automation.

## Frozen visitors and reconnects

[Two Chromium visitors](https://github.com/dezren39/fleet/actions/runs/50433143390) joined an isolated SQLite-backed Worker on e5a3a886. Pine walked away from reception. Fern went offline on a phone, leaving one online guest. Pine kept moving in the online room.

Fern's phone painted a stale label and grayscale artwork. **Hide frozen players** stopped those draws while the local avatar continued rendering. **Show frozen players** restored Pine at the same last-seen coordinates. Reconnection restored the live label. The fixture observes canvas drawing calls and passes them through. It exercises avatar filtering in a guest profile. Animated scenery, every shared physics object, persistence across reinstall and physical device behavior remain outside this check.

To reproduce [the fixture](bench/frozen-guest.mjs) on Fleet with the same setup as above, run from pkgs/id-explorer.

```sh
sed '/^  const a=await joinVisitor/i\  await (await import("../../../doc/super/bench/frozen-guest.mjs")).checkFrozen({joinVisitor,until,capture,count,menu,close,move,errors})' super/online-smoke.mjs >super/guest-review.mjs
node super/guest-review.mjs
```

[The merged build](https://github.com/developing-today-forks/fleet/actions/runs/50431360255) passed 414 tests with no skips, followed by two-seat arbitration, chat, warehouse travel, the mobile controls and the cabinet journeys. [The prior public release b0390509](https://github.com/developing-today-forks/fleet/actions/runs/50432769070) passed cold and warm offline phone reloads, reciprocal presence and all 22 cabinet startups. The isolated and public runs exercised different revisions.

## 19 December 2026 · Walking and recovery

The [follow-up](https://github.com/developing-today/code/pull/28141) extends the original P1–P5 checks. These cases are additional acceptance checks and do not change the historical counts in [status.md](status.md).

- **P6 · #27981.** A finger can stay on a floor tile through a reception notice change. [On main](https://github.com/developing-today-forks/fleet/actions/runs/50482784214) the hint shrank from 53 to 34 CSS pixels, moving the floor by 9 pixels. The player arrived 15 world units south of the pressed point. [With the fix](https://github.com/dezren39/fleet/actions/runs/50482938164) the point remained at the same screen position and the feet reached (−725, 3050). Project the press in the rendered camera and wait for release before walking. Ignore lost capture from a different finger. This reproduces one failure mechanism. The earlier production timeout did not capture pointer data.
- **P7 · #27935 and #28143.** Turn on **Click or tap to walk**, then choose **Hotel menu → Walk to…**. Five public fixtures and the current 24 arcade games use the same movement, collision and cancellation rules as floor taps. The service door and warehouse remain discoverable in person. [Route contract and limits](../../pkgs/id-explorer/super/walk.md).
- **P8 · #27943.** [Two phone guests](https://github.com/developing-today-forks/fleet/actions/runs/50483071822) competed for one chair, released it and transferred it. The second occupant opened the route journal and nearby history, verified the seated state and saw tap walking enabled. The same combined run identified separate failures during installation and the keyboard-help assertion (#28144). Private cloud restoration uses a fixture. Real signed-in account switching and physical phones still need coverage.
- **P9 · #28134.** Install an anonymous copy of the public shell only. Reject wrong content types, redirects and personalized responses. A failed install must retain the preceding worker. Online requests still work if local cache storage is unavailable. The scope excludes chat, account and API routes. Version pinning across edge rollouts is separate from testing a fixed revision.
- **P10 · #28150.** [Chromium recovery](https://github.com/developing-today-forks/fleet/actions/runs/50483880596) installed the worker and recovered six sampled steps, then found the offline chat error hidden while editing. Display a persistent warning next to the unsent text until the player edits or cancels. Check both phone and desktop flows, the privacy notice, no network writes, and returning to the authoritative position.

### Route timings and browser limits

[Initial measurements](https://github.com/dezren39/fleet/actions/runs/50483478426) used [the browser benchmark](bench/route-cost.mjs). Chromium 140 on a Fleet runner at 390 × 844 measures 120 trips after 10 warmups. Each trip contributes one setup and one worst steering step. This does not include rendering, input dispatch or network delays.

The reception-to-shop worst step was 1.27 ms at p95 and 1.8 ms at p99. Using octile distance for eight-direction movement, the [rerun](https://github.com/developing-today-forks/fleet/actions/runs/50483880596) measured 0.77 and 0.79 ms. Warehouse travel over 23,040 pixels measured 0.055 and 0.065 ms. Estimated retained V8 heap per request averaged 2,346 and 2,330 bytes respectively across 64 copies sharing a warm scene. This excludes temporary search buffers and native memory. Treat separate runners as independent observations. Next measure on low-end devices, bound search expansions per frame and test ten times the travel distance with a resumable route.

[Worker diagnostics](https://github.com/dezren39/fleet/actions/runs/50483785166) showed four status-200 responses followed by a stalled install. Drain each accepted response into the new cache as it arrives, cancel rejected bodies, and wait for every write before activation or cleanup. Keep the last active cache readable during the update and require a fresh generation number for a changed worker.
