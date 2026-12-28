# `scripts/docs-check` — Documentation Book Validation & GraphQL DAG Automation

Pure Python 3.12 stdlib tooling (`tomllib`, `argparse`, `unittest` — zero third-party dependencies) that validates all 7 published `mdBook` books in `developing-today/code`, enforces repository-wide documentation invariants, and generates deterministic Markdown issue-map tables + Mermaid dependency DAGs.

## Quick Start

```bash
# Run the full offline unit test suite
PYTHONDONTWRITEBYTECODE=1 python3 -B -m unittest discover -s scripts/docs-check -p "test_*.py" -v

# Validate all 7 books, cross-book Pages URLs, Mermaid fences, tables, and repo invariants
PYTHONDONTWRITEBYTECODE=1 python3 -B scripts/docs-check/check_books.py

# Validate a single book (still loads all 7 books' deployed Pages index for cross-book URL checks)
PYTHONDONTWRITEBYTECODE=1 python3 -B scripts/docs-check/check_books.py --book mcpx --json

# Audit strictly with all pre-existing upstream baseline allowlists disabled
PYTHONDONTWRITEBYTECODE=1 python3 -B scripts/docs-check/check_books.py --strict-no-baseline

# Generate an issue-map table + Mermaid DAG from an offline fixture
PYTHONDONTWRITEBYTECODE=1 python3 -B scripts/docs-check/issue_map_gen.py \
  --fixture scripts/docs-check/tests/fixtures/sample_issues.json --dry-run

# Generate live from GitHub GraphQL (read-only)
PYTHONDONTWRITEBYTECODE=1 python3 -B scripts/docs-check/issue_map_gen.py \
  --repo developing-today/code --label app/fleet --title "Fleet Open Issues" --dry-run
```

## Checks Matrix (`check_books.py`)

| #   | Check ID                   | What It Enforces                                                                                                                                                                                                                                                                                                                                                                           |
| --- | -------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| 1   | `create-missing`           | Every `book.toml` parses cleanly via `tomllib` and sets `[build].create-missing = false`.                                                                                                                                                                                                                                                                                                  |
| 2   | `summary-links`            | Every chapter in `SUMMARY.md` exists on disk and stays within book `src` (`()` and `<>` mdBook draft chapters are accepted).                                                                                                                                                                                                                                                               |
| 3   | `h1-summary`               | First Markdown `# H1` outside fenced code blocks matches the `SUMMARY.md` entry title (with a narrow 2-entry upstream `pkgs/mcpx/docs/` baseline disabled by `--strict-no-baseline`).                                                                                                                                                                                                      |
| 4   | `relative-links`           | All relative `.md` links and `#fragment` anchors across all `.md` files resolve on disk within the repo root and match heading/HTML/`{#id}` anchors.                                                                                                                                                                                                                                       |
| 5   | `cross-book-urls`          | All `developing-today.github.io/code/...` URLs map to a real deployed chapter across all 7 GitHub Pages mounts (`/code/`, `/code/atlas/`, `/code/code/`, `/code/fleet/`, `/code/id/`, `/code/lab/`, `/code/pm/`), `mcpx` twins (`llms.txt`, `llms-full.txt`, `*.html.md`), or hashed `toc-<hex>.js`. Rejects stale `/code/mcpx/`, `/code/code-book/`, `/code/pm-stack/`, and any 404 path. |
| 6   | `tables`                   | Fence-aware Markdown pipe-table validator enforcing separator syntax and column-count parity (respecting inline backticks and `\|`; 1-entry upstream baseline for `pkgs/id/book/reference/cli-gallery-walk.md:384` disabled by `--strict-no-baseline`).                                                                                                                                    |
| 7   | `mermaid`                  | Balanced closing fences, non-empty body, and valid Mermaid diagram header across all 7 books and `pkgs/bedside-and-away/WORK-GRAPH.md`.                                                                                                                                                                                                                                                    |
| 8   | `mcpx-readme-symlink`      | `pkgs/mcpx/README.md` is a symlink targeting `docs/story.md` and containing `DOC-01`.                                                                                                                                                                                                                                                                                                      |
| 9   | `single-priority-playbook` | `doc/agents/priority-playbook.md` exists and duplicate `doc/agents/p0-p3-priority-playbook.md` is absent.                                                                                                                                                                                                                                                                                  |
| 10  | `atlas-search-section`     | `doc/agents/atlas-search.md` holds the canonical atlas-search section (#9101 §2); the fleet-operations skill carries a copy, and every in-repo copy between the `atlas-search-section rN` markers is byte-identical to the canonical text at the same revision (an older revision is stale, a differing span is drift).                                                                    |

## Strict `#3352` CLI Argument Contract

Both `check_books.py` and `issue_map_gen.py` parse all arguments strictly via `argparse` before performing any filesystem or `gh` I/O. Unknown flags, invalid `--book` slugs, or stray positional arguments exit with status `2`.

## CI Workflow Wiring

All 7 documentation workflows in `.github/workflows/{atlas,code-book,fleet,id,lab,mcpx,pm}-docs.yml` run the `docs-check` unit tests and `check_books.py` immediately after the SHA-pinned `actions/checkout` (#20540) on `push` (`branches: [main]`), nightly `schedule` (`17 7 * * *`), and `workflow_dispatch` (six omit `pull_request` per [`.github/ci-policy.md`](../../.github/ci-policy.md), while `id-docs.yml` retains a narrow path-filtered `pull_request` trigger for `app.toml` / `app-roster.md` / `id-explorer` changes), while keeping `mcpx-docs.yml`'s Pages `deploy` and `publish` jobs strictly restricted to `refs/heads/main` pushes and manual dispatches.
All 7 scheduled `*-docs.yml` workflows (`17 7 * * *` daily 07:17 UTC +
`workflow_dispatch`) are catalogued in [`doc/fleet-schedule-registry.md`](../../doc/fleet-schedule-registry.md)
(Surface 4); any cadence or trigger change should update that registry in the
same pass.
