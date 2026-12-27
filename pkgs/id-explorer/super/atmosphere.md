# Super • Sound, light and play

## Acceptance plan

- [ ] Walk from the desk to the garden keyboard, compose a short phrase and hear it on another client. Changes should require an explicit publish. Switch records at the bar, hear the signal soften across a wall, and verify local mute. Check both touch and keyboard, including a browser with no audio context.
- [ ] Compare two clients at the same wall-clock time. Three pools of sunlight move with the sun. Clouds, storm glow, overhead shapes and birds bring the glass to life. The den changes from low-key daytime listening to night dancing. Check reduced motion and scene visibility in winter light, muted and offline.
- [ ] Kick each ball straight and diagonally. Check goals, rails, shutters, open passageways, lofted kicks clearing low walls and ordinary furniture, and egress from the pitch. Verify a late arrival sees a settled ball in the same place and a second player can return a moving ball. Do not assign a score.
- [ ] Operate individual pitch gates and the full enclosure, including a person in the closing path. Verify the arcade is never closed on an occupant. Check that the den's inner door remains locked.
- [ ] Compare a nonalcoholic drink with a stronger one. Check temporary motion, remote tell, sober-up, persistent expiry across reload, and containment of effects to the local viewport.
- [ ] Verify test oracles in Fleet, instrument real devices and track limitations separately. Implementation and automated coverage alone do not establish multiplayer or audiovisual quality.

## Design

The hotel shares environmental time. Clients derive light and room mood from the same instant. Audio starts on a gesture. Use synthesized voices and data-defined patterns so no recording download or external sound service is required. Store music selections and short phrases as shared world state. Store each ball's kick event and compute the intervening trajectory in fixed substeps independently of rendering. Persistent mutations are interactions, never per-frame uploads. Track any authority, precision or lifecycle limitations below.

## What is wired in the module

The field model uses 120 Hz substeps. A ground kick uses 620 world units per second and a lob uses 480 with 325 vertical units per second. Gravity, bounce and drag bring the ball to rest. A visible goal pulse and a room sound acknowledge a shot. No score is stored. Contacts use object footprints and effective height. The three-sided net is open on its front edge. A kick commits one event with a ten-bit snapshot of both shutters, both sets of rails and six gate states. Clients compute the path once, sample against the event time and reuse its final frame when the shot settles. A remote arrival with different current gate states uses the kick-time snapshot.

Use `kick(true)` for a lofted shot. Position the avatar within 46 logical pixels, behind the ball relative to the desired direction. A ball above 60 units is out of reach. The floor supplies actual collision geometry. The caller is responsible for movement, jump, balance, pose broadcasting, and using `drunk()` as a bounded multiplier. A drink adds 28% or 65% to a two-minute meter. Seltzer clears the effect immediately. The local display uses a warm edge vignette.

A hotel day uses fixed UTC−6. Forecasts change in nine-minute intervals. Sky, window and den effects use the clock. Motion reduction suppresses flashes and freezes projected motion. The garden keyboard stores sixteen steps, with nine scale tones and a rest. Play a draft locally before publishing. Birdsong clears the sequence. The jukebox selects one of five shared arrangements. A muted player remains muted across reloads. Mute is local to the client. The mix uses distance falloff and ray intersections with walls, shutters and gates. No microphone permission or remote recording service is involved.

### Reskin contract

Supply `api.skin` before construction. Optional `records` entries override slots 0 through 4. Slots 2 and 3 are den day and night, and slot 4 is the garden. Each entry uses a name, two sixteen-character strings called `notes` and `bass` (digits 1 through 9 or a dot), and a numeric `beat` from 50 through 180 BPM. Optional `cues` maps event names to sequences of up to eight frequencies in Hz. Optional `drinks` holds three names from clear to strong. Simulation parameters stay fixed.

### Evidence and limits

`atmosphere.test.mjs` includes thirty-nine named `test()` oracles. They cover calendar states, expiry, acoustic intersections, loft versus ground collisions, replay under changed geometry, directional drag, goals and misses, closure interlocks, network writes, weather continuity, acoustic falloff, mixer normalization, render state preservation, masking, perches, skylight silhouettes, dance timing, gesture-to-mute gating, trajectory fuzzing, spatial barrier caching (`#27766`), reduced-motion indicators and server clock offsets (`S8.14`, `S9.5`), Warehouse ball drawing and western boundary clamping (`#27723`), audio unlock listener disposal, `ballSignature`, live `setSkin` cue swapping, auto-closing gates and occupied-Arcade alarm/lockout (`#28270`), deferred gate cues (`#28327`), kick echo/correction convergence, alcohol stage scaling, Android `id.audio/v1` WebView bridge and adapter regressions, and Backroom alarm/dim-out/shrouded-ball culling. Fleet results and visual acceptance belong in the parent ledger. This module has no independent production measurements.

Track unresolved play and environment checks in #27662 and reskin integration in #27668.

- The current path limit is 720 outer 120 Hz steps per ball with adaptive inner substeps (clamped by `MAX_BALL_SPEED = 800` and `MAX_SUBSTEPS = 256`, keeping normal steps under 7.5 px) against nearby solids within 1,050 units of the start, plus a Warehouse western boundary clamp (`x >= -WAREHOUSE_HALF_W` when `y < 220` and `z <= 100`, rebounding east at `-0.78`, `#27723`). A gate changing after contact with the foot affects the next shot. Rebuilding the residual trajectory on timestamped fixture edits would support moving barriers. A sweep test with a spatial index can support higher speeds and denser furniture. Clients predict motion. The shared world checks nearby actors against previous ball trajectories with up to 300 ms of rewind, then stamps the accepted position, fixture mask and time. Evaluate clock drift, contention and rewind fairness before adding competitive scores.
- Client clocks can disagree. Shared time offsets and drift correction need testing under latency and sleep. The Web Audio scheduler can skip notes under severe frame drops. Move to a lookahead queue and compare event timestamps to audio output under browser throttling. No browser or hardware latency was measured in this module. Measure the 95th and 99th percentiles of local cue scheduling, aiming for under 10 ms and then under 1 ms before hardware output. Check playback overlap, clipping, obstacle attenuation and storm comfort with listeners.
- Weather is generated, not live. Solar position follows an approximate daily arc. The den changes by clock, and its shutter remains manually controlled and occupancy-checked. Seasonal illumination, dynamic partitions, automatic event shutdown and sound occlusion around corners remain open for playtesting.

### Room and accessibility pass

The initial desktop and portrait captures showed a clear reception desk, a mostly empty teal path in the atrium, and uniform gray light around the pool table. The follow-up adds botanical medallions and drifting motes under the garden walkway, reflected cabinet light in the arcade and focused pools of warm light at the desk, billiard table and bar. Their visual balance still needs a new screenshot pass.

A forecast now blends in over 45 seconds. Rain appears in individual windowpanes. Lightning stays near windows and skylights. Motion preferences are checked while drawing. The local still-lighting option freezes environmental movement, disables lightning, overhead flights, spinning balls and the drink vignette, and leaves gameplay and the changing hour intact. Still mode also pauses den tile changes, flames, cabinet previews and decorative avatar movement. Position, collision and input remain responsive.

Music, ambience and action sounds have separate persisted levels. Open Sound & light at either music station or the bar. Stereo panning uses horizontal displacement on devices with a stereo panner. Distance fades to silence at 1,750 units, and each crossed solid wall multiplies gain by 0.34. Volume and speaker balance still require device tests. The composer has numbered steps, spoken selection status and an interruptible preview. Additional oracles cover weather continuity, acoustic falloff, preference normalization and canvas state. See #27662 for remaining playback, clock, device and multi-client checks.

### S6 and S7 · Sound and movement checks

- Compare the same room with shutters open and closed, a row of cabinets in the way and multiple audible sources. Verify local action sounds stay intelligible and mute stops all channels.
- Walk through the atrium, the hall and the southern windows in clear daylight and in a storm. Look for ground birds, perched birds, and distinct silhouettes under the three skylights.
- Verify den floor timing against instrument changes over several musical sections. Check both daytime and nighttime. Toggle still lighting while music is playing and change device motion preferences without reloading.

The three garden finches hop between fixed feeding spots by day. Clear windows have independent 31-second perch intervals. Calls come from those same spots, while rain taps replace calls at wet windows. The skylights admit a passing flock, a slower hawk and a rarer long-tailed shape at night during storms. Thunder follows a flash. The nearest audible opening determines its direction. Still mode omits the silhouettes and reduces thunder.

Den day music uses sustained notes and quiet harmonies. At night, club, half-time, pop and rock arrangements rotate every eight bars. Each uses the skin's melody, bass and tempo. A single clock drives sixteenth notes, a quarter-note diagonal on the dance floor, and a sixteen-beat spotlight orbit. Local preferences show the arrangement at opening time.

At most once per 80 ms in normal forward time, the mixer traces audible sources against walls, cabinet bodies, furniture and gates. Nearby sounds reduce the gain of weaker room sounds according to their squared levels. Local actions and preview notes remain independent. This is a direct-path approximation. It does not account for reflections, diffraction, or the detailed frequency spectrum. Inactive moments in a pattern still contribute to masking. The 80 ms interval is a scheduling choice for updating room gain, not a latency measurement. Instrument movement-to-gain delay and CPU cost under #27662. For a 10 ms target, invalidate on listener movement and door changes, cache the static ray candidates by cell, and automate ongoing gain nodes on the audio clock. Check sub-millisecond mixer computation separately from output latency.

### Additional exported helpers

- **Spatial barrier cache (`#27766`)**: `createBarrierCache(objects = [], cellSize = 512)` caches grid-bucketed acoustic/wall barriers for `audible()` and `soundField()` and invalidates on fixture, rail, or gate changes.
- **Auto-close gates and occupancy lockout (`#28270`, `#28327`)**: `AUTO_CLOSE_MS = 1000`, `AUTO_CLOSE_RETRY_MS = 2500` (retry/pending-cue window), and `AUTO_CLOSE_GATES` (`gate1w`, `gate1s`, `gate1e`, `gate2w`, `gate2s`, `gate2e`) govern automatic closing once thresholds clear, with occupied-Arcade lockout escalation and confirmation-deferred gate cues.
- **Proximity chat channels**: `CHAT_CHANNELS` (`global`/`/g`, `room`/`/r`, `say`/`/s` radius 420 / closeRadius 96, `yell`/`/y` radius 960 / closeRadius 140, `whisper`/`/w` radius 140 / closeRadius 48 with `bubble: false`, `cabinet`/`/c` `radius: Infinity` / `closeRadius: Infinity` with `bubble: true` matched on non-empty `speaker.game === listener.game`), `parseChatChannel(rawText, explicitChannel = '')`, and `canHearMessage(speaker, listener, channel = 'say', opts = {})`.
- **Alcohol and reduced-motion staging (`S8.14`)**: `alcoholStage(drunkDegree = 0, prefersReducedMotion = false)` (`sober` / `moderate` / `heavy` tiers with steady-view badges under reduced motion) and `reducedMotionIndicator(drunkDegree = 0, prefersReducedMotion = false)`.
- **Android WebView audio bridge (`id.audio/v1`)**: `ANDROID_AUDIO_PROTOCOL = 'id.audio/v1'` and `ANDROID_AUDIO_MAX_CHARS = 4096` govern handshake, `setPrefs`, mute, haptics, and bounded bridge payloads.

Automated tests in `atmosphere.test.mjs` (39 total, including masking, perches, silhouettes, synchronized floor timing, and the gesture-to-mute path with a simulated audio device) do not establish browser playback quality. Verify the above checklist with two browsers, headphones and a phone speaker before treating the mix as final.
