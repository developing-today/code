# Rune Caverns

A solo, turn-based dungeon crawl with two procedural floors. Find a key
on each floor, then use the stairs to descend or escape before your
lantern burns out. Escape quickly or take a detour for more treasure.

| Control | Action |
| --- | --- |
| V | Choose Easy, Normal or Hard before taking a turn |
| WASD | Walk, pick up an item or strike a neighboring foe |
| X | Wait for enemies to approach |
| Z | Drink a tonic and recover up to six HP |
| F | Spend a frost rune to stop enemies for the next five turns |
| reset | Restart the same seed at Normal |

The hero **@** can cross water **~** for one HP. Walls **#** block
movement. Collect gold **$**, tonics **!**, frost runes **\*** and the
floor key **k**. The stairs **>** stay shut until you have the key. The
inventory carries over between floors except for the spent key. Strikes
leave you where you stand. Gremlins **g** take one strike and inflict one
damage. Ogres **O** take two strikes, inflict two damage and avoid water.

Easy gives 15 HP and foes chase within two steps every other turn. Normal
gives 12 HP and foes act within three steps every turn. Hard gives 9 HP
and foes pursue within six steps. The lantern lasts 120 turns total.
Blocked moves and unavailable items cost nothing.

Gold is worth 25 points. A gremlin earns 15, an ogre 30, and reaching
the second floor earns 100. Escape adds 200 plus three per remaining HP
and one per unused lantern turn. Each snapshot preserves the initial
seed, level and accepted input sequence so the guest can reproduce the
score, terrain, inventory and surviving enemies.
