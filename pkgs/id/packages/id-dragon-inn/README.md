# Dragon Inn restoration

Use the three turns in each fictional day to forage supplies, brew a
batch for coins, repair the inn, or host a story night. Repairs spend
wood and earn coins and renown. Story nights cost coins and build
renown. Do each at most once per day. At four renown the cellar opens.

Advance manually when all daily turns are used. The next day preserves
supplies, coins, and renown but resets the once-per-day actions. Refused
actions cost nothing. Counters are bounded and the calendar ends on
day 366. There is no real-time clock, online economy, host, or deployment.

The local DI1 snapshot preserves day, turns, resources, renown and both
once-per-day flags. Restore rejects noncanonical fields and incompatible
turn/renown combinations; it does not attest to the original action
history. A restored day does not grant new turns until normal rollover.

Once the cellar opens, dispatch a provisions, preserves, or crates order.
Each order uses one turn and the listed stock, paying its fixed coin
quote. A locked cellar, short stock, exhausted turns, or a payout above
the purse limit refuses the whole order. Orders do not spend renown or
alter repair/story flags, and their results fit existing DI1 saves.
