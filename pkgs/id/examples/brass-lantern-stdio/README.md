# Brass Lantern native player

Build the example with `bash build.sh` in ID's Roc tooling environment,
then run `./brass-lantern`. Type `help` for navigation and inventory.
Use `save` to print the portable checkpoint and `restore <checkpoint>`
to resume. The player doesn't write save files. This examples directory
does not register the game on Launchpad or deploy it.

To check the full route and a restore against the native player, run
`python3 -B smoke.py ./brass-lantern` after the build.

After the signal bell rings, `next` opens the harbor rescue. The shed log points
to the rescue channel; take the floating line and aim the tower beacon before
throwing the line from the pier. `restart` resets the current episode. `save` and
`restore` accept both original `BL1` tokens and harbor `BL2` tokens.

Use `chapters` to see your current episode and when the next opens. `hint`
gives the next useful clue for your location and inventory, without changing
progress or save data. `?` is shorthand for the command list.

Use undo to step back up to 32 state-changing actions in the current
episode. Failed moves and read-only commands (such as hints) do not
consume history. Restarting, changing episodes or successfully restoring
a checkpoint starts a new undo history. The BL1 and BL2 save formats
continue to represent only the current puzzle state.

Use `journal` to see completed, available, and pending objectives for the
current episode. It tracks your progress without revealing puzzle
solutions, adding an undo entry, or changing a BL1/BL2 checkpoint.

Finish Harbor Rescue and type next to start chapter three, The
Floodgate Watch. Restore the pump and escort the keeper. Use journal
for four objectives, save/restore for portable BL3 progress, and undo
to step back within the chapter. Earlier saves still load.
