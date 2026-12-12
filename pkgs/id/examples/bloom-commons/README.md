# Bloom Commons rules

The game uses the same tile rule at all 1,048,576 locations. The release
host reads the Roc program’s table of 108 transitions once per isolate. Each
batch applies that table in order to one authoritative SQLite plot. The
host owns the UTC day, request limits and persistence.

The tile number is the flower value plus nine if today’s nectar has been
collected. Zero means soil. Species 1 through 4 grow into flowers 5 through
8. Tools 1 through 4 sow matching seeds, 5 waters a seed, and 6 collects
available nectar. Water and harvest never replace an existing flower.
At midnight UTC a plot’s harvest mask clears on its next read or write.
The nectar total persists.

The program also accepts individual tool numbers as text commands. Its
records contain the versioned transition table in row-major order, with
six entries per tile. Its snapshot is the decimal tile value.

Fleet verification from the ID starter toolchain runs the following commands
from this directory.

```sh
roc test main.roc
bash build.sh
node ../../../id-explorer/test/garden-roc.mjs
```
