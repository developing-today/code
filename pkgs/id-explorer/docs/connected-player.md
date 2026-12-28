# Private connected player

A trusted host with an authenticated private port can include the isolated
command player when it calls `showConnectedRelease`. Supply the existing
local reader, trust roots, policy and budget. Only the host opts in.

```js
const close = await showConnectedRelease(region, port, query, {
  ...runtime,
  interactive: { observe: interactiveMeter.observe },
});
```

Use a separate interactive meter for the admitted principal, build, variant
and budget source. A general runtime observer already sees raw runs. Avoid
registering the same meter twice. The interactive observer receives one
receipt per returned action, including budget refusals. A launch measures
the time from the trusted Start or Restart action through the first
verified view with enabled input. The signed closure is already local at
that point. This is a warm launch measurement. The interval excludes the
initial listing transfer and does not estimate paint or network time.

The app supplies a text view and a save snapshot. Each input or touch
reopens an isolated worker, restores the latest snapshot, applies the
command and checks the new view. Restart discards the snapshot. Closing
the session or withdrawing the listing clears the controls, source text
and local snapshot. There is no persistent or cross-account save here.
The player adds no effect grants, public endpoints or upload eligibility.

## Fleet proof

Use the built Checklist player and its matching catalog. From the Explorer
directory run `ID_OWNED_PLAYER=/tmp/owned-32438 node test/connected-listing-browser.mjs`.
This starts a private SQLite authority with ephemeral credentials. The
trusted Chromium page receives only the public verifier, release query
and scoped port replies. The test exercises real sandbox workers, keyboard
and touch commands, text-only output, restart, signed demo verification,
authorized source access and immediate withdrawal. The test bridge's byte
count includes its own encoding. It is unsuitable for release download
estimates.
