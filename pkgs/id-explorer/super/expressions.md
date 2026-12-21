# Super gestures and stickers

PR #27751 supplies the motion catalog, sticker art, achievement renderer and theme presets. The hotel still draws each player’s existing profile face, coat and sewn patch. Shared clock phases drive matching dance tempos. Local sighting times drive one-shot waving and hat tips. The movement engine owns actual chairs, falls and jumps. The tube owns its passenger transformation. No new socket fields are required.

Use the hotel menu to wave, dance, rave, cheer, tip a hat, shrug, sleep or send a sticker. Walking wakes a sleeping avatar. Dance and rave end on a jump or movement. The room records the same bounded action IDs as before. The private route log only accepts menu values and the court trophy. Speech stays in the public chat flow. The latest message is announced in a polite live region. Up to three recent lines per visitor share collision-aware placement. The newest message gets priority. The transcript retains the existing limit of 40 entries and players can still mute chat.

Only the server's existing trophy pose selects Court top ten. A decorative trophy is absent from the sticker catalog presented to players. The client does not issue proofs or grant new achievements. Additional verified badges need their own server-side award predicates. There are no directed gifts, level changes or gameplay privileges in this change.

The build stages expressions.mjs and avatars/actions.mjs, bundles marks.mjs with esbuild and adds all three files to the shell cache. Rich stickers and palette overrides load after the first hotel frame. Text labels remain available if the deferred bundle fails. House, Winter glass and Lantern parade follow their corresponding preset name and speech colors. Timing uses Date.now for the common beat. Clock skew can affect dance synchrony, and a repeated action with the same ID between network samples may continue its current visual phase.

## Verification

From pkgs/id-explorer run node --test super/expressions.test.mjs super/art.test.mjs super/labels.test.mjs super/history.test.mjs test/super-cache.test.mjs. Run node super/online-smoke.mjs for two Chromium visitors, peer chat, wave, rave and goal sticker, then inspect the greeting and sticker screenshots. Use the release smoke test after staging to confirm a real offline shell reload with all three modules. A passing simulation alone does not verify a live deployment.
