# Local signed-in browser checks

S5 and #27659. The optional room scenario also covers #27668. Run in a disposable Node 24 Fleet checkout with Chromium available. Start at the repository root and set CHROME_BIN if Chromium is installed elsewhere.

```sh
cd pkgs/id-explorer
npm install
npx playwright-core install --with-deps chromium --only-shell
node super/signed-smoke.mjs
node super/signed-smoke.mjs --rooms
```

The second command for the probe includes both scenarios. Use it after the private room client and server land. The probe accepts no URL, starts an isolated Miniflare worker on loopback and launches a fresh headless browser. The account service is a fixture. Two otherwise empty Chromium contexts get distinct fake HttpOnly cookies. The shipping client, signed actor digest, room admission, socket messages, UI and temporary SQLite storage exercise their actual code paths. No messages reach the live hotel. The probe does not start a production login, measure production latency or verify a real identity provider.

| Boundary               | Required evidence                                                                                                                                                                                                                                                                                       |
| ---------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| First connection       | A second tab switches the fixture cookie while the original tab waits for the store response. Check both guest to signed-in and signed-in to guest. The page must require a reload, send no movement and receive no welcome.                                                                            |
| Post office            | Reciprocal consent and successful delivery in the UI. Sender gets no inbox copy. Failed profile request produces no socket read.                                                                                                                                                                        |
| Interrupted foreground | Offline event closes the socket and dismisses a draft. Freeze and resume Chromium, reconnect as the original actor, verify no private request was replayed, explicitly reopen the inbox.                                                                                                                |
| Changed account        | Switch the fixture cookie with an inbox open. Refresh denies another socket read. Reload switches both the confirmed actor and display name. The new account sees an empty inbox.                                                                                                                       |
| Other tab              | The real browser storage event fires from a second same-origin document while Room safety is open. Reload returns to the first profile and recovers its card. Delete it and check that no text remains in the DOM or localStorage.                                                                      |
| Booth preferences      | On one browser profile, share jade seats, save gold seats personally, reload, sign in as a second visitor and then return. Only the first visitor should see gold.                                                                                                                                      |
| Route journal          | Opt in and set control preferences while sitting by the table. Restore the private recording using a fresh browser context and the shipping private-save router and SQLite store. Switch accounts and verify the old request is refused and the archive is empty.                                       |
| Private room           | Owner updates access, generates a link, and hosts the second visitor. The bearer secret disappears from the visible URL and stays out of socket URLs and Web Storage. Check delivery of a private chat, expulsion on revocation, rejection of the old link and absence of private chat on hotel return. |

The browser contexts are disposed along with the isolated authority and its temporary data. The test checks only the listed surfaces. It does not inspect disk forensics, every browser cache or persisted account revocation in a real authentication service.

## Script contract (`signed-smoke.mjs`)

- **CLI & environment**: Accepts either zero arguments or the single `--rooms` flag (`process.argv.length === (rooms ? 3 : 2)`); any other argument throws `Error('Usage: node super/signed-smoke.mjs [--rooms]')`. Honors `process.env.CHROME_BIN` to select Chromium.
- **Emitted PASS stages**:
  - Default mode emits 4 `PASS` stages: (1) first admission refused across cookie change in both directions, (2) two signed-in identities with guarded mail, offline resume, cookie switch, second-tab safety dismissal, and inbox isolation, (3) personal vs. shared booth preferences across reload/switch/return, and (4) opted-in signed route and seated control settings restored to a fresh session and denied after account change.
  - `--rooms` mode adds 2 `PASS` stages (6 total): (5) disconnected room locking on confirmed logout and signed-in visitor rejoin via invite, and (6) invitation, private chat, expulsion, revoked-link denial, and clean hotel return.
