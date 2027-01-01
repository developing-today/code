# Crew Calls

Open [Crew Calls](https://id-launchpad.developing-today.workers.dev/try/crew/) and choose **Try with sample replies**. For an actual event, start a new call and choose one to five times, a duration and optionally a Drift Haven dock. Opening `/try/crew/?dock=7` preselects Dock 7.

1. Choose **Create invitation**, then **Copy invitation**. Send the link to your friends through your chat of choice. Keep the organizer tab open or choose **Save here**.
2. Each guest opens the link, checks the proposed times in their device's time zone, chooses Yes, Maybe or No, and sends their reply code back.
3. The organizer pastes one code per line into **Collect replies**. Up to 32 guests can vote. A repeated nickname replaces an earlier vote after confirmation if the choices changed. Check the sender yourself. Anyone with an invitation can make a reply under any name.
4. The time with most Yes votes comes first, then the most Maybe votes, then the earliest time. No recommendation appears when every vote is No. Confirm the chosen time with guests and download the matching calendar file. The file includes the event, UTC times and any selected dock link. Guest details stay out of it.

## Privacy and persistence

The app has no background sync. Use a browser you trust. An invitation stores the event ID, title, duration, dock and times as readable encoded data after the `#` in the URL. URL fragments stay out of HTTP requests. Links may remain in chats, history and clipboard records. The reply repeats the proposal and adds one person's name and votes. Reply import requires an exact match to the original proposal. Changing times creates a new invitation.

**Save here** writes one call and its replies to this browser profile, replacing an earlier save only after confirmation. Save again after changing the guest list. Clearing local storage removes that copy. **Forget** deletes the saved call. Dates use the organizer's local zone, with spring clock gaps rejected and the first occurrence of a repeated hour used.

## Verification

Serve only `index.html`, `style.css`, `app.mjs` and `model.mjs`. On Fleet, from `pkgs/id-explorer` with the browser tools and Playwright installed, run

```sh
node --test test/crew.test.mjs
CHROME_BIN=$(command -v chromium) node --experimental-transform-types crew/browser.mjs
```

The browser test opens two isolated profiles with Chicago and Tokyo clocks. It checks that the organizer downloads the instant selected by the guest and that neither side sends event data over the network.

## Model contract (`model.mjs`)

- **Constants**: `maxGuests` (`32`), `maxSlots` (`5`), and `durations` (`[30, 60, 90, 120, 180]` minutes).
- **Encoding & validation**: `localSlot(text)` parses `YYYY-MM-DDTHH:MM` in `2000..2099` and rejects spring DST gaps; `proposal(value)` validates `{ id, title, dock, minutes, times }` (`32`-hex `id`, `title` `<= 60` NFC chars, `dock` in `0..lastDock`, unique minute-aligned timestamps); `invitation(call)` / `openInvite(hash)` encode and decode `#crew1.` base64url UTF-8 JSON (`<= 1,200` chars); `replyCode(call, vote)` encodes `rsvp1.` replies (`name` `<= 24` chars, `votes` values `0` = No, `1` = Maybe, `2` = Yes).
- **Merging, persistence & export**: `mergeReplies(call, existing, raw)` accepts up to `40,000` chars / `32` lines matching the exact invitation and returns `{ next, changed }`; `openSaved(text)` validates saved JSON (`<= 16,000` chars); `rank(call, guests)` sorts by `yes` desc, `maybe` desc, then `time` asc; `calendar(data, index, origin, now)` emits RFC 5545 `.ics` text folded at 75 octets with optional `LOCATION` and `URL` for `/try/haven/?dock=<N>`.

## Automation & Schedule Registry

Recurring CI and delivery schedules covering `pkgs/id-explorer/`—including
`.github/workflows/id-check.yml` (`41 8 * * *`, daily 08:41 UTC) and
`.github/workflows/fleet-delivery.yml` (`7,37 * * * *`, every 30 min UTC)—are
tracked in the central [Fleet Schedule Registry](../../../doc/fleet-schedule-registry.md).
