# Feature: `id moderation` CLI for id.label/1 moderation labels

Refs #21550. Builds on the id-core `id.label/1` labels and `LabelSubscriptions` landed in #21604.

## Intent

Give labelers and readers a way to use moderation labels today, without the graph or a hosted service: a labeler signs a label into a file, anyone can verify it, and a reader resolves what their own subscriptions say about an object.

## Plan

- `id moderation sign`: sign one label with an existing raw 32-byte key file; refuse to replace the output file.
- `id moderation inspect`: verify one label envelope file and print its fields.
- `id moderation resolve`: read a subscriptions JSON file and label files, report files that do not verify, and print the resolved action and the labels behind it.
- The command is `moderation`, not `label`, because `label` is already an alias of `id tag`.

## Not in this slice

- Publishing and fetching labels through the graph (a label stream per labeler).
- Applying resolved actions in the shells, and the Level 4 Roc moderation apps.
