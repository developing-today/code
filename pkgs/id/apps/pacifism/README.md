# Pacifism (Shepard Mode)

A platform-agnostic Roc Geometry Wars Pacifism / Shepard arcade game built on deterministic fixed-point integer physics.
No weapons: fly through the center of explosive gates to detonate pursuing chasers and chain your multiplier while avoiding lethal gate posts.

- Pure game logic: `game/Game.roc`
- `roc-world` target: `program/main.roc`
- `roc-web-wasm` target: `web/main.roc`

## Choose a pilot

In Launchpad, open **Live** and choose **My sprites** to see your Sprite Studio saves. Tap a drawing to preview the pilot, then choose **Use pilot**. The game fits an independent copy into the eight-frame slot and maps its colors to the game palette. A still image stays still. Studio keeps the original dimensions, colors and frames. On Android, the offline player and an external browser each have their own storage.

Select **Packs** to browse pinned artwork. You can also start in Sprite Studio with **Play saved sprite in Pacifism**. Only the current tab receives the name of the selected drawing. Choosing it does not publish it.

Drag the stick to steer in any direction. Its distance from the center sets the speed. You can also hold two arrow keys together.

Press **C** to change the pilot and **V** to change the palette. The portrait animates on the same 100 ms clock as the arena. It appears beside the action at 68 columns or below it on narrow screens with 40 rows. Smaller views keep the original 40 × 22 board.

Your choices survive a restart and travel with the checkpoint. Older saves open with the pilot in the grove palette. The game allows only compatible heroes from [ID Sprites](../../packages/id-sprites). The portrait leaves the collision positions, score and random stream alone.

For verification on Fleet, run `roc test program/main.roc`, build both `web/build.sh` and `program/build.sh`, then run `node test-pilots.mjs` from this directory.

A host may also pass one complete IDSP1 JSON string as a player event to install a Studio skin. Use a stock hero as the base, keep the eight frames, use indexed colors and limit the serialized patch to 24 KiB. C returns to the built-in collection. The game saves a custom patch with the checkpoint and verifies it against the installed catalog on restore.
