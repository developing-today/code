# Sprite Studio and shared Roc artwork

Apps need a stable vocabulary for animation, reusable artwork and player skins. Keep graphics as data. Make time explicit in Roc so native and browser hosts can render the same pose. Resolve catalog, local, URL and graph sources at the host boundary. Preserve source hashes and record edits separately from originals. Import Kenney packs on demand so applications can ship a small selection. Use the existing ID app model for a frame editor and offer direct manipulation on web.

Verified when a Roc client can animate by name, a native editor can round trip pixel edits and frame timing, imported assets and patches resolve back to the intended pixels, and tests reject broken hashes, incompatible swaps and out-of-range edits.
