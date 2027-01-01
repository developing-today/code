# Cabinet action parity pilot

From pkgs/id-explorer use the player-browser environment (Node 24,
playwright-core, CHROME_BIN and a local build-starter.sh stage in built/).
Run these separately from release checks.

```sh
node --test test/action-parity-unit.mjs
node test/action-parity-browser.mjs --self-test
node test/action-parity-browser.mjs
```

The self-test hides Launch then sends its Enter activation to Solo on a
throwaway page. It asserts both detections and runs checkDockyard on a
fresh page. The default command emits informational JSON lines. Each page
starts with local storage isolated, service workers blocked and requests
fulfilled from staged assets only. Narrow screens use taps, desktop uses
Enter. Step drives a normal race to completion. One Next activation must start
the next course in two-player mode and hide Next again.

Read findings as candidates. A mismatch names the guest fields that failed
to reach the expected value after one activation. Check observed values,
reproduce independently and look for host equivalents before filing.
Unsupported means no usable row, unsupported app or incomplete scenario.
Unknown tokens (including unreviewed internals) never imply a missing
control. Mapped pairs come from game/Game.roc. The host adds Reset, CPU
Blue hides second-seat controls, and a spent hint stays visible but disabled.
Desktop Castle names include the CSS keycap above the 560 px breakpoint.

To extend, add a reviewed decoder mapping and names in action-parity.mjs,
then a fresh-page scenario with before/after guest fields in the browser
driver. Use the real presenter and an explicit app branch. For another
platform supply its visible controls as {key, named, disabled}, checking
named against its accessibility tree. Feed compare the same guest state
and Buttons rows and call effect after one native activation. Keep any
presenter-specific exceptions scoped to the relevant state. Include a
negative fixture. Only selected actions have effect coverage.

Run `node test/action-parity-browser.mjs --wildfire` for a focused check
that fails on errors. A fixed clock seeds the forest. Step and reload must
hide Level, tapping Hint on mobile or pressing H on desktop must cost 50
points without advancing time, and Help must show the guest's advice.
