# Lounge

Platform-agnostic presence & capabilities lounge app extracted from `pkgs/id/examples/lounge/`.
Subscribes to `players` and `time.tick:5000`, greets arrivals via `chat.say` (preserving full UTF-8 names via `Line.sanitize`), and polls `time.now` on ticks with identical records and views across `roc-world`, `roc-web-wasm`, and `roc-stdio`.
