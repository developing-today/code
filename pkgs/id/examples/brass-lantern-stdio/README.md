# Brass Lantern native player

Build the example with `bash build.sh` in ID's Roc tooling environment,
then run `./brass-lantern`. Type `help` for navigation and inventory.
Use `save` to print the portable checkpoint and `restore <checkpoint>`
to resume. The player doesn't write save files. This examples directory
does not register the game on Launchpad or deploy it.

To check the full route and a restore against the native player, run
`python3 -B smoke.py ./brass-lantern` after the build.
