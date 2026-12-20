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
