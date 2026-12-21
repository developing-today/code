# Text Counter

Enter `count` followed by pasted text to see its word, character, sentence, paragraph and line counts, reading time at 200 words per minute, speaking time at 150 words per minute, and the most frequent word. For example, `count The quick brown fox jumps over the lazy dog. The dog was not amused.` reports 14 words, 68 characters, 2 sentences, a 4.2 second reading time, and "the" as the top word with 3 occurrences.

Word frequency ignores case and trailing sentence punctuation, so "Dog." and "dog" count as the same word. Characters include the single spaces between words. Text arrives one line at a time, so a submission is always one paragraph on one line. Invalid entries leave the previous count intact.

## Hosts and checks

Use `example` to try it and `reset` to start over. Each host uses the same pure Roc program and requests no permissions. A host can save the snapshot string, which contains the original text in plain form.

Run these commands in the pinned ID build environment on a Fleet runner, starting in this app's directory.

```sh
roc test core/main.roc
bash program/build.sh
bash web/build.sh
bash stdio/build.sh
```

## Workspace commands

- `preset save <name>`, `preset load <name>`, `preset del <name>`, `presets` — manage named presets.
- `history`, `history clear` — list recent calculations (newest first) or clear history.
- `pin a`, `pin b`, `compare` — pin calculations to A/B slots and compare them side by side.
- `undo`, `redo` — step backward and forward through committed calculations.
- `export csv`, `export md`, `export json`, `export graph` — export workspace state.

