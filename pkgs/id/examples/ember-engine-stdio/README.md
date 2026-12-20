# Ember Engine terminal workshop

Gather twice for enough ore and wood to build the kiln. Then gather
ore, fuel the kiln, and advance time with tick, work or shift (1, 4 or
20 game ticks). After four ingots, buy bellows to make two ingots per
productive tick when possible. Reach twenty lifetime ingots to hit the
first milestone. Each screen shows stored and lifetime ingots separately.

Type help for the available commands. Restart resets the whole practice
workshop. Time advances only on command, not while you're away. This is
a standalone terminal example with no hosted features or offline economy.

Use Fleet with pkgs/id-explorer/starter-tools.nix to run the native
build and python3 -B smoke.py ./ember-engine.

Use save to print a portable local EE1 checkpoint, and load <token> to
restore your workshop. A rejected token does not change the game. The
checkpoint includes stored and lifetime ingots, upgrades, and elapsed
ticks; it is not a score proof or hosted backup.

Use `gather 8`, `fuel 3`, or `advance 12` to group repeated workshop
commands. Counts run from 1 to 60. A fuel batch uses one wood per load
and is refused without any changes if it would run out of wood or
discard fuel at full capacity. The original single commands and EE1
checkpoints still work.

Use `smelt <1-60>` to make at least that many additional ingots, stopping
as soon as the target is reached or ore, fuel, or ingot storage runs out.
A bellows can produce two ingots on the final tick, so the actual total
can exceed the requested amount by one. The command reports those ticks
and stops without advancing idle time; EE1 format is unchanged.

Use forecast <1-60> to preview production and remaining ore and fuel
for an advance of that many ticks. A forecast does not change the clock,
inventory, upgrades, or save token.

Use undo to reverse the most recent command that changed the workshop,
including a batch. Forecasts, saves and rejected commands do not spend
that undo. A successful load or restart clears it. Undo is session-only;
it is not stored in the unchanged EE1 format.

Use orders to see the next commission and deliver to complete it with
available ingots. Deliveries progress from harbor lanterns to a village
pump and then an observatory. Delivered ingots cannot be used again.
An undo can reverse your last delivery. Before any delivery, save still
emits EE1. After a delivery it emits EO1, which restores production and
order progress together. Both formats can be loaded. Delivered units
count toward the original workshop inventory ceiling; this is a local
campaign, not an online score.
