#!/usr/bin/env python3
"""Check ID research chapter navigation and linked files, optionally in a built book."""

import argparse
import os
from pathlib import Path
import re
from urllib.parse import unquote, urlsplit


BOOK = Path(__file__).resolve().parents[1] / "book"
# A link destination is an angle-bracket form (which may contain spaces)
# or a bare form (balanced parentheses, backslash escapes), optionally
# followed by a title. Matching only the bare untitled form would let
# titled/angle/spaced destinations skip verification entirely (#23660).
_TITLE = r"""(?:\s+(?:"[^"\n]*"|'[^'\n]*'|\([^()\n]*\)))?"""
_DESTINATION = (
    r"(?:<([^<>\n]*)>|((?:\\.|[^()\s\\]|\([^()\s]*\))+))"
)
SUMMARY_ENTRY = re.compile(
    r"^\s*-\s+\[([^\]]+)\]\(\s*" + _DESTINATION + _TITLE + r"\s*\)\s*$"
)
LINK = re.compile(
    r"!?\[(?:\\.|[^\[\]\\]|\[[^\[\]\n]*\])*\]\(\s*"
    + _DESTINATION + _TITLE + r"\s*\)"
)
DEFINITION = re.compile(
    r"^ {0,3}\[[^\]]+\]:[ \t]*(?:<([^<>\n]*)>|(\S+))"
)
FENCE = re.compile(r"^\s*(`{3,}|~{3,})")
_ESCAPE = re.compile(r"\\([!\"#$%&'()*+,\-./:;<=>?@\[\\\]^_`{|}~])")


def _destination(match, angle_group):
    """The destination a SUMMARY_ENTRY/LINK/DEFINITION match captured."""
    raw = match[angle_group]
    if raw is None:
        raw = match[angle_group + 1]
    return _ESCAPE.sub(r"\1", raw)


def prose_lines(text):
    """Skip fenced code examples when checking headings, navigation and links."""
    if not isinstance(text, str):
        raise ValueError("prose text must be a string")
    fence = ""
    for number, line in enumerate(text.splitlines(), 1):
        marker = FENCE.match(line)
        if marker:
            if not fence:
                fence = marker[1]
            elif marker[1].startswith(fence):
                fence = ""
            continue
        if not fence:
            yield number, line


def check(rendered):
    if rendered is not None:
        if not isinstance(rendered, (str, os.PathLike)):
            raise ValueError("rendered book path must be a filesystem path")
        text = os.fspath(rendered)
        if not isinstance(text, str) or not text or "\x00" in text:
            raise ValueError("rendered book path must be a non-empty filesystem path")
        rendered = Path(text)
        if not rendered.is_dir():
            raise ValueError(f"rendered book directory does not exist: {rendered}")
    errors = []
    titles = {}
    for line in (BOOK / "SUMMARY.md").read_text().splitlines():
        entry = SUMMARY_ENTRY.match(line)
        if not entry:
            continue
        title = entry[1]
        name = _destination(entry, 2)
        chapter = (BOOK / name).resolve()
        if not chapter.is_relative_to(BOOK) or not chapter.is_file():
            errors.append(f"SUMMARY.md: missing or out-of-tree chapter {name}")
            continue
        if chapter in titles:
            errors.append(f"SUMMARY.md: duplicate chapter {name}")
        titles[chapter] = title

    research = BOOK / "research"
    sources = sorted(research.glob("*.md"))
    if not sources:
        errors.append("Missing research chapters")
    for path in sources:
        if path not in titles:
            errors.append(f"Chapter missing from SUMMARY.md: {path.name}")

    linked = set()
    for path, title in titles.items():
        lines = list(prose_lines(path.read_text()))
        heads = [line for _, line in lines if line.startswith("# ")]
        if heads != ["# " + title] or not lines or lines[0][1] != "# " + title:
            errors.append(f"Chapter title disagrees with SUMMARY.md: {path.relative_to(BOOK)}")
        if not path.is_relative_to(research):
            continue
        for number, line in lines:
            # Prose can link to a chapter by a descriptive phrase or to
            # a particular subsection. Only the sidebar owns chapter titles.
            matches = [_destination(m, 1) for m in LINK.finditer(line)]
            definition = DEFINITION.match(line)
            if definition:
                matches.append(_destination(definition, 1))
            for raw_url in matches:
                url = urlsplit(raw_url)
                if url.scheme or url.netloc or not url.path:
                    continue
                dest = (path.parent / unquote(url.path)).resolve()
                if not dest.is_relative_to(BOOK) or not dest.is_file():
                    errors.append(f"{path.name}:{number}: missing or out-of-tree {raw_url}")
                    continue
                linked.add(dest)
                if dest.suffix == ".md" and dest not in titles:
                    errors.append(f"{path.name}:{number}: unlisted Markdown target {raw_url}")

    if rendered:
        for target in sorted(set(titles) | linked):
            rel = target.relative_to(BOOK)
            expected = rel.with_suffix(".html") if rel.suffix == ".md" else rel
            if not (rendered / expected).is_file():
                errors.append(f"Rendered book is missing {expected}")

    if errors:
        raise SystemExit("\n".join(errors))
    print(f"{len(titles)} listed chapters, {len(sources)} research chapters, "
          f"{len(linked)} distinct research link targets verified")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    parser.add_argument("--rendered", type=Path, metavar="DIR",
                        help="also check the static files installed by the ID docs build")
    try:
        check(parser.parse_args().rendered)
    except ValueError as error:
        parser.exit(1, f"{parser.prog}: {error}\n")
