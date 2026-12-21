# Clockwork Courier

Deliver the parcel K to the goal G on three short routing puzzles.
Walk east or west with e/w. A dash jumps a gap, then recharges over
three successful simulation turns. Pulse opens gates for two further
turns and recharges independently. Wait to deliberately spend time.
Blocked moves and attempts with no charge do not spend a turn.

Choose causeway, sluice, or viaduct. Plans may take up to 200 turns
before restart is required. This is a standalone line-mode game with
nothing hosted, no wall-clock timing, and no online score. Build and
verify it in Fleet.

Use `undo` to reverse the last successful turn, even after delivery.
Rejected commands do not enter history. Restarting or switching routes
clears history. Undo reconstructs cooldowns and gates from at most 200
accepted turns, so no external clock or files are needed.

Type `checkpoint` to print a portable CC1 token. Paste it in a new run\nas `load|CC1|route|moves`. Loading replays at most 200 accepted turns,
rejects malformed or impossible commands, and leaves the existing run
unchanged on error. It is a local save format, not a score attestation.

Type `scores` to view the best completed turn count per route in
the current terminal session. Restart, route changes, and undo preserve
those records. Importing a checkpoint alone does not create a record.

Type moves to inspect which gameplay commands currently advance a turn.
The preview respects walls, gates and charges and does not change the game.
It shows no gameplay moves after delivery or at the turn limit.
