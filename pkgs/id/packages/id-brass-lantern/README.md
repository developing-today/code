# Brass Lantern

An original three-room interactive-fiction episode. Restore a harbor
signal bell through exploration and inventory. The pure engine accepts
normalized lowercase command lines, returns new state and text, and
supports `look`, `inventory`, and `help` without changing the run.

The engine has no clock, random state, I/O, host registration, or deploy.
The target host, replay format, and further episodes are separate work.

`Checkpoint.snapshot` and `Checkpoint.restore` exchange a canonical
nine-byte save: `BL1:`, room `E`/`W`/`V`, then four binary flags
(lantern, oil, lit, won). For example, a fresh run saves as `BL1:E0000`.
The parser rejects other versions, padding and impossible inventory or
goal states. A host still needs to decide where to persist the string.
