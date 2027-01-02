"""Directory search + embed, with a command helper.

``search_directory`` / ``embed_directory`` work in-process; the ``*_command``
helpers build the equivalent CLI argv (``python -m id_search.dirsearch ...``)
for shelling out, and ``main`` is that CLI. Embeddings are the deterministic
hashing-trick vectors from :mod:`id_search.trace`.
"""

from __future__ import annotations

import argparse
import json
import sys
from pathlib import Path
from typing import Any, Iterable

from .aggregate import tokens
from .trace import embed_text

DEFAULT_SUFFIXES = (".txt", ".md", ".py", ".json", ".rst", ".toml", ".yaml", ".yml")


def _files(root: str | Path, suffixes: Iterable[str]) -> list[Path]:
    root = Path(root)
    allowed = {s.lower() for s in suffixes}
    return sorted(
        p for p in root.rglob("*") if p.is_file() and p.suffix.lower() in allowed
    )


def search_directory(
    root: str | Path, query: str, *, suffixes=DEFAULT_SUFFIXES, limit: int = 50
) -> list[dict[str, Any]]:
    """Token search over a directory; hits carry path, line, snippet, score."""
    terms = set(tokens(query))
    if not terms:
        return []
    hits: list[dict[str, Any]] = []
    for path in _files(root, suffixes):
        try:
            lines = path.read_text(errors="ignore").splitlines()
        except OSError:
            continue
        for lineno, line in enumerate(lines, start=1):
            matched = terms & set(tokens(line))
            if matched:
                hits.append(
                    {
                        "id": f"{path}:{lineno}",
                        "path": str(path),
                        "line": lineno,
                        "snippet": line.strip()[:200],
                        "score": len(matched) / len(terms),
                        "matched_terms": sorted(matched),
                    }
                )
    hits.sort(key=lambda h: (-h["score"], h["path"], h["line"]))
    return hits[:limit]


def embed_directory(
    root: str | Path, *, suffixes=DEFAULT_SUFFIXES, dim: int = 64
) -> list[dict[str, Any]]:
    """One embedding record per file (content-addressed id included)."""
    from .artifacts import content_id

    records = []
    for path in _files(root, suffixes):
        try:
            text = path.read_text(errors="ignore")
        except OSError:
            continue
        records.append(
            {
                "id": content_id(text),
                "path": str(path),
                "embedding": embed_text(text, dim),
                "dim": dim,
            }
        )
    return records


def build_search_command(
    root: str | Path, query: str, *, limit: int = 50, python: str = sys.executable
) -> list[str]:
    return [
        python,
        "-m",
        "id_search.dirsearch",
        "search",
        str(root),
        query,
        "--limit",
        str(limit),
    ]


def build_embed_command(
    root: str | Path, *, dim: int = 64, python: str = sys.executable
) -> list[str]:
    return [python, "-m", "id_search.dirsearch", "embed", str(root), "--dim", str(dim)]


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(prog="id-search-dir")
    sub = parser.add_subparsers(dest="command", required=True)
    p_search = sub.add_parser("search")
    p_search.add_argument("root")
    p_search.add_argument("query")
    p_search.add_argument("--limit", type=int, default=50)
    p_embed = sub.add_parser("embed")
    p_embed.add_argument("root")
    p_embed.add_argument("--dim", type=int, default=64)
    args = parser.parse_args(argv)
    records = (
        search_directory(args.root, args.query, limit=args.limit)
        if args.command == "search"
        else embed_directory(args.root, dim=args.dim)
    )
    for record in records:
        print(json.dumps(record, sort_keys=True))
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
