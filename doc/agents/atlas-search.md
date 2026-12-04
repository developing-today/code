<!-- atlas-search-section r1 -->

## Search Atlas before re-deriving

Atlas is the fleet's corpus of past sessions, notes, designs, reports and
issue comments. Search it when the answer is history; read the live source
when the answer is state.

- **Search first** when you are about to: decide something that may already be
  decided; write a design or a diagnosis; debug a failure that looks familiar;
  or rebuild context on an issue whose comments do not explain how it got
  here.
- **Read live instead** for: open/closed state, labels, claims, CI results, the
  queue, and file contents on `main`. Live reads always win over a search
  hit. A hit is evidence of what was said, not of what is true now.

**How**

- `fleet search 'QUERY' --k 5 --text`, then
  `fleet search get-chunk ID --neighbors 2 --text` for the full chunk and its
  source.
- Narrow with `--since YYYY-MM-DD`, `--project`, `--kind`, `--mode fts` (exact
  words, names, error strings) or `--mode vector` (paraphrase).
- `--max-sensitivity` is a request; the service clamps it to your seat's
  ceiling. Say which ceiling you searched under. A miss is not proof that
  nothing exists.
- `--realtime` when a result older than a few minutes would mislead you (you
  just landed the thing you are searching for). `--no-cache` when you suspect
  the cached answer itself. Neither is the default; most searches need
  neither.

**Disclosure: where the result is going decides what you may search**

- Anything you will paste onto GitHub (issues, PRs, comments, commit
  messages) is public. Search with `--context public-surface`; it returns only
  `shareable` results. Never paste, quote or paraphrase a result from a
  wider search onto a public surface.
- Working notes that stay inside the fleet use the default context
  (`fleet-internal`).

**Provenance**

- Each search is recorded with its parameters, context and tool versions; you
  do nothing for that. When a search result drives a decision, put the
  `query_id` from the output in your issue note next to the decision.

**Atlas or /ask**

- Atlas: "what did we decide / try / find before?"
- `/ask` on the PM aggregator: "what is the state of X right now?" from
  registered operational sources, each answer cited and dated.
- GitHub and the queue directly: anything you are about to act on.

<!-- /atlas-search-section -->
