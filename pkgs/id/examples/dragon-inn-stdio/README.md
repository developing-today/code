# Dragon Inn terminal restoration

Earn four renown to open the cellar. Each day gives three turns for
foraging, brewing a batch, repairing the inn, or hosting a story night.
Repair and story can each happen only once per day. Type tomorrow when
your turns run out. Failed commands leave supplies and turns untouched.

Type cellar to check the first restoration milestone, help for commands,
and restart for a fresh inn. This standalone example does not use a
real-time clock, account, or hosted BBS service.

Build through Fleet using pkgs/id-explorer/starter-tools.nix, then run
bash build.sh and python3 -B smoke.py ./dragon-inn.

Use save to print a local DI1 checkpoint and load <token> to restore it.
Loading preserves the current day, remaining turns, supplies and daily
action limits. An invalid token leaves the inn unchanged. The token is
a local practice save, not public score proof or a hosted backup.

When the cellar opens, orders shows three commissions with their stock
costs and payouts. Use dispatch provisions, dispatch preserves, or
dispatch crates. A completed order uses one turn. Looking at the board
or attempting an order that cannot be filled never consumes supplies.

Use journal for a read-only run summary: cellar renown, today's repair
and story, and the number of commissions currently possible. Commissions
are hidden until the cellar opens. The same action rules decide whether
something is ready, including the turn budget and stock. Reading the
journal does not advance a turn or change the DI1 checkpoint.

At the counter, use `talk` to see today's repair and story-night options.
`talk next` / `talk previous` cycle available choices; `talk choose` applies
the focused action if it is still available. Disabled choices explain why
and can't be selected. Browsing doesn't spend a turn. Counter focus isn't
saved in DI1; the existing direct commands still work.
