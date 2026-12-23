# Lanterns · a second native cabinet

Epic #27657, cabinet #27663, replay #27664. Guide the floating paper lanterns through two suspended rings at a river festival. Tap the matching side as the lantern reaches its ring. A completed song always gives a score and a chance to retry.

| Feature          | Pass condition                                                                                                                                                                                   |
| ---------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| Music and timing | A repeatable 60 Hz chart has three increasingly quick sections. Both tempos can be cleared on a single touch device. Judge against the simulated tick and grade exact and near hits differently. |
| Fair controls    | Two large pads, canvas halves, keyboard and accessible clicks use the same normalized input. Repeats, wrong side and both-side spam cannot earn a perfect result.                                |
| Lifecycle        | Begin, pause, resume, single step, retry, finish, open personal records and exit. Pause when hidden. Tear down keyboard listeners, animation and audio on panel close.                           |
| Replay           | Record the chart, settings, accepted taps, restarts, offline status and every tick through the SDK. Verify before watching. Replay can pause and seek without affecting the score.               |
| Privacy          | No new remote submission. Respect profile-scoped recording preferences. Offline and manual play remain distinct. Test quota failure.                                                             |
| Appearance       | Compare dusk, shoreline and reflection treatment on a small phone and desktop. Shapes distinguish pads without relying on color. Respect reduced motion and mute.                                |

Node simulation, integration and visual checks have separate acceptance bars. Fleet results and browser checks remain pending.

## Cabinet memo

Register the local entry `{id:'lanterns',title:'Lanterns'}`, reserve that ID when importing store entries, allow it through curation and call `lanterns(api)` on launch. The optional `lanternScreen(context,t)` paints a clipped 40×29 preview at local (0,0). Keep the original Rally slot in place. Cache the module, SDK and records with the public shell. The host supplies its scoped preferences, modal lifecycle, audio settings and current connectivity. No third-party assets or remote score service are required.

Each song has 39 lanterns in three phrases. Drift lasts about 27 seconds and Rush about 20 seconds. Drift accepts a tap within nine ticks and awards perfect timing within three. Rush uses six and two ticks. Every close hit earns 55 points. Perfect hits earn 100. Each successive hit adds five bonus points up to 50. A wrong, extra or premature tap subtracts 35 points and breaks the streak. Missing the target also ends the streak. A flawless song scores 5,575.

Touch the left moon or right star pad, press the corresponding half of the court, or use F and J or the arrow keys. Both lanes have distinct symbols. Time advances automatically. Space pauses when focus is on the court. From pause, queue a single tap and use Next tick to inspect the judgment. Retry repeats the chart. The first paused retry stays in the transcript with an explicit restart. A second starts a fresh run to bound memory. After completion, replay the last song, scrub it, or review the automatically saved round in personal records. Clearing the replay preserves the score summaries.

## Authoring pattern and limits

The reducer is pure and fixed at 60 Hz. The chart is derived from a versioned mode and seed. The SDK holds the most recent input, so the cabinet tags each tap with the next simulation tick and the number of presses already queued. A held input cannot score a later note. Up to eight presses in a tick are recorded, with two or more treated as a fault. A scripted pause or network loss permanently marks the relevant run provenance. The public game indicator uses existing hotel presence. The cabinet itself never submits a score or uploads the replay. Guest profiles on a shared browser can see the last local game. The archived record is the most recent completed run. Leaving mid-song discards the unfinished attempt.

Five tests cover chart spacing, exact hit boundaries, idle and perfect full songs, offline manual replay, edited transcripts and automatic board separation. Additional checks should tap both controls on a phone, switch tasks during a run, restore without a connection, replay at the end, and verify mute and storage exhaustion. Test input-to-sound latency on real hardware before promising timing. A 60 Hz tick samples about every 16.7 ms. For a 10× finer timing model preserve event timestamps, calibrate visual and audio delay separately, judge sub-tick offsets and retain integer ticks for deterministic stepping. A long animation stall currently pauses the round at 250 ms. The device may delay or deny audio. Replay reconstructs game visuals silently. Server-hosted broadcast, multiplayer and official rankings are outside this local practice cabinet.
