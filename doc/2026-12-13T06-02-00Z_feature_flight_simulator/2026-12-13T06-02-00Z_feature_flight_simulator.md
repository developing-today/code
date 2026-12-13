# Flight Simulator

Launchpad's flight entry currently opens the recording inspector. Its sample computes positions from the playback frame. The separate Roc steering host is useful for reference comparisons but has a single flock and no editable routes. People opening the flight entry should be able to shape a live murmuration immediately, keep it, and return to it from a phone.

Preserve the flight store ID and /try/flight/ path recognized by installed Android clients. Stage the inspector as a sibling for historical IDFLOCK1 recordings. Keep the Roc/native comparison and its test oracles intact. Serve one new interactive simulator to browsers and WebView and package the same logic in an offline HTML download.

The world uses stable coordinates across orientations. Flocks own independently movable origins, counts, steering rules, and ordered centers. Each step computes neighborhood moments in spatial bins before moving the birds. Limit drawing work separately from the number of entities advanced. Use fixed time steps, bounded work per animation frame, accelerated drawing where available and a Canvas fallback.

Local named saves and automatic recovery retain the positions, velocities, route phase and configuration needed to resume. Validate imported snapshots before replacing a flight. A file export keeps flights portable even if local storage is unavailable. A recording alone lacks velocities so it stays in the inspector.

**Verified when** the default entry visibly advances while idle, bird trajectories respond to edited centers, one flock can restart from a moved origin without changing another, a checkpoint continues at the same next step, and malformed imports leave the previous flight intact. Check desktop and mobile interactions, offline use, renderer fallbacks and realistic high counts on Fleet. Report measured capacity separately from the input guard.

## Held controls on phones

Pacifism and other continuously steered games need independent pointer state for steering and actions. A gamepad should sample direction while a finger is down, allow turns without lifting, and release cleanly on interruption. Only enable it on games whose command model supports motion. Preserve the keyboard, discrete action keys, long press suppression and separate taps for turn-based games.

**Verified when** mobile browser checks see continuous steering and changing direction without a new tap, simultaneous controls remain independent, and cancellation leaves no motion key stuck. Check the actual served games, not just synthetic button events.
