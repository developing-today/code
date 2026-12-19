# ID schedule

A pure, zero-dependency helper for finite focus plans. It reads neither a
wall clock nor a timer. Pass elapsed whole seconds from the same plan's
start; the app decides how to measure pause or sleep time.

`Focus.position` reports working or resting with one-based block number
and remaining seconds, or finished starting at the exact end. The block
reported during rest is the one just completed. Zero break seconds skip
rest, and the final work block is not followed by rest. Valid plans have
1–31 blocks, 1–86,400 work seconds and 0–86,400 break seconds per block.
An invalid plan returns a typed error even if elapsed is already large.

Run `roc test packages/id-schedule/tests/package.roc` from `pkgs/id` on
the pinned toolchain through Fleet.
