# mcpx

Every MCP server on this machine is reachable from the shell through `mcpx`.
None of their tool schemas are in your context. You pull in only what you need.

## The loop

1. `mcpx ls` — which namespaces exist. Cheap; run it whenever.
2. `mcpx search <words>` — find a tool by name or description.
3. `mcpx types <namespace>` — load signatures for that namespace only, or
   `mcpx types <namespace>.<tool>` for a single tool, which is far cheaper.
   `mcpx catalog [--budget N] [--bias words]` fits every namespace into a
   token budget when you are still deciding.
4. `mcpx run <name>` or `mcpx exec '<code>'` — do the work.

Do not run `mcpx types` for every namespace. Loading one costs a few hundred
tokens; loading all of them costs thousands and defeats the point.

## Start here

- [The story](docs/story.md) — a worked walk: an agent that has never heard
  of mcpx works out what it is, writes one script, and hands back two
  screenshots, with the exact bytes it saw. This is the book's opening
  chapter and the canonical long-form introduction.
- [Book table of contents](docs/SUMMARY.md) — every chapter of the mcpx book.
- [Overview](docs/overview.md) · [Quick start](docs/quick-start.md) ·
  [Configuration](docs/configuration.md) — the reference chapters.
- [AGENTS.md](AGENTS.md) — the instruction file injected at session start
  (the loop above, profiles, the script contract, the secrets section).
- [TESTING.md](TESTING.md) — how the test suites are organised and run.
- [ASSESSMENT.md](ASSESSMENT.md) · [TODO.md](TODO.md) ·
  [OPENCODE-V2.md](OPENCODE-V2.md) — status, backlog, and the v2 notes.

## Why this file is not a symlink

This README used to be a symlink to `docs/story.md`. The story's relative
links are authored for its canonical location in `docs/` (where the book
builds it), so all 26 of them broke when the file was viewed through this
README on the package directory page (#17441). The story stays where it
belongs; this file is the package's front door and links from here.
