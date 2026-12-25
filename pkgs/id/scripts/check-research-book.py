#!/usr/bin/env python3
"""Check ID research chapter navigation and linked files, optionally in a built book."""

import argparse
from html import unescape
import os
from pathlib import Path
import re
from urllib.parse import unquote, urlsplit


BOOK = Path(__file__).resolve().parents[1] / "book"
# A link destination is an angle-bracket form (which may contain spaces)
# or a bare form (balanced parentheses, backslash escapes), optionally
# followed by a title. Matching only the bare untitled form would let
# titled/angle/spaced destinations skip verification entirely (#23660).
# CommonMark allows line endings (never a blank line) between the
# parentheses, destination and title of an inline link, inside a title,
# and before a reference definition's destination; mdBook also passes
# raw HTML through. Scanning line-by-line with single-line forms let
# those destinations skip verification entirely (#23688), so links are
# matched over the joined prose text below.
_WS = r"[ \t]*(?:\r?\n[ \t]*)?"
_TITLE = (
    r'(?:[ \t]+(?:\r?\n[ \t]*)?|\r?\n[ \t]*)(?:"(?:[^"\n]|\n(?=[ \t]*\S))*"'
    r"""|'(?:[^'\n]|\n(?=[ \t]*\S))*'|\((?:[^()\n]|\n(?=[ \t]*\S))*\))"""
)
_DESTINATION = (
    r"(?:<([^<>\n]*)>|((?:\\.|[^()\s\\]|\([^()\s]*\))+))"
)
SUMMARY_ENTRY = re.compile(
    r"^\s*-\s+\[([^\]]+)\]\(\s*" + _DESTINATION
    + r"(?:" + _TITLE + r")?\s*\)\s*$"
)
LINK = re.compile(
    r"!?\[(?:\\.|[^\[\]\\\n]|\n(?=[ \t]*\S)|\[[^\[\]\n]*\])*\]\(" + _WS
    + _DESTINATION + r"(?:" + _TITLE + r")?" + _WS + r"\)"
)
DEFINITION = re.compile(
    r"^ {0,3}\[(?:[^\]\n]|\n(?=[ \t]*\S))+\]:[ \t]*(?:\r?\n[ \t]*)?"
    r"(?:<([^<>\n]*)>|(\S+))",
    re.MULTILINE,
)
HTML_LINK = re.compile(
    r"<(?:a|img|link)\b[^>]*?(?<![-\w])(?:href|src)[ \t]*=[ \t]*"
    r"""(?:"([^"]*)"|'([^']*)'|([^\s>]+))""",
    re.IGNORECASE,
)
FENCE = re.compile(r"^\s*(`{3,}|~{3,})")
_ESCAPE = re.compile(r"\\([!\"#$%&'()*+,\-./:;<=>?@\[\\\]^_`{|}~])")


def _destination(match, angle_group):
    """The destination a SUMMARY_ENTRY/LINK/DEFINITION match captured."""
    raw = match[angle_group]
    if raw is None:
        raw = match[angle_group + 1]
    return _ESCAPE.sub(r"\1", raw)


def _html_destination(match):
    """The href/src value an HTML_LINK match captured, entities decoded."""
    raw = next(group for group in match.groups() if group is not None)
    return unescape(raw)


def _display(value):
    """Render an untrusted value on one diagnostic line (#23992).

    Raw interpolation lets a newline forge extra diagnostic lines and a
    lone surrogate make the message unencodable; repr() escapes both.
    Printable values keep their existing plain form.
    """
    text = str(value)
    try:
        text.encode("utf-8")
    except UnicodeEncodeError:
        return repr(text)
    if any(ord(char) < 0x20 or ord(char) == 0x7F for char in text):
        return repr(text)
    return text


def _read_text(path, label):
    """Read a book file, failing closed with a clean diagnostic (#23992)."""
    try:
        return path.read_text(encoding="utf-8")
    except UnicodeDecodeError:
        raise ValueError(f"{label} must be UTF-8 encoded") from None
    except OSError:
        raise ValueError(f"{label} must be a readable file") from None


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
        try:
            text.encode("utf-8")
        except UnicodeEncodeError:
            raise ValueError(
                "rendered book path must be a non-empty filesystem path"
            ) from None
        rendered = Path(text)
        if not rendered.is_dir():
            raise ValueError(
                f"rendered book directory does not exist: {_display(rendered)}"
            )
    errors = []
    titles = {}
    for line in _read_text(BOOK / "SUMMARY.md", "SUMMARY.md").splitlines():
        entry = SUMMARY_ENTRY.match(line)
        if not entry:
            continue
        title = entry[1]
        name = _destination(entry, 2)
        chapter = (BOOK / name).resolve()
        if not chapter.is_relative_to(BOOK) or not chapter.is_file():
            errors.append(f"SUMMARY.md: missing or out-of-tree chapter {_display(name)}")
            continue
        if chapter in titles:
            errors.append(f"SUMMARY.md: duplicate chapter {_display(name)}")
        titles[chapter] = title

    research = BOOK / "research"
    sources = sorted(research.glob("*.md"))
    if not sources:
        errors.append("Missing research chapters")
    for path in sources:
        if path not in titles:
            errors.append(f"Chapter missing from SUMMARY.md: {_display(path.name)}")

    linked = set()
    for path, title in titles.items():
        text = _read_text(path, f"chapter {_display(path.relative_to(BOOK))}")
        lines = list(prose_lines(text))
        heads = [line for _, line in lines if line.startswith("# ")]
        if heads != ["# " + title] or not lines or lines[0][1] != "# " + title:
            errors.append(f"Chapter title disagrees with SUMMARY.md: {_display(path.relative_to(BOOK))}")
        if not path.is_relative_to(research):
            continue
        # Join the prose back into one text (fenced lines blanked, line
        # numbers preserved) so destinations spanning line endings and
        # raw HTML links are matched, not just single-line forms.
        prose = {number for number, _ in lines}
        joined = "\n".join(
            line if number in prose else ""
            for number, line in enumerate(text.splitlines(), 1)
        )
        # Prose can link to a chapter by a descriptive phrase or to
        # a particular subsection. Only the sidebar owns chapter titles.
        found = (
            [(m.start(), _destination(m, 1)) for m in LINK.finditer(joined)]
            + [(m.start(), _destination(m, 1))
               for m in DEFINITION.finditer(joined)]
            + [(m.start(), _html_destination(m))
               for m in HTML_LINK.finditer(joined)]
        )
        for offset, raw_url in sorted(found):
            number = joined.count("\n", 0, offset) + 1
            url = urlsplit(raw_url)
            if url.scheme or url.netloc or not url.path:
                continue
            dest = (path.parent / unquote(url.path)).resolve()
            if not dest.is_relative_to(BOOK) or not dest.is_file():
                errors.append(f"{_display(path.name)}:{number}: missing or out-of-tree {_display(raw_url)}")
                continue
            linked.add(dest)
            if dest.suffix == ".md" and dest not in titles:
                errors.append(f"{_display(path.name)}:{number}: unlisted Markdown target {_display(raw_url)}")

    if rendered:
        for target in sorted(set(titles) | linked):
            rel = target.relative_to(BOOK)
            expected = rel.with_suffix(".html") if rel.suffix == ".md" else rel
            if not (rendered / expected).is_file():
                errors.append(f"Rendered book is missing {_display(expected)}")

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
