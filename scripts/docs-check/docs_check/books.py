"""Canonical 7-book registry, book.toml loader, SUMMARY.md parser, and Pages URL index.

Uses only Python 3.12 stdlib (`tomllib`, `pathlib`, `re`, `dataclasses`, `urllib.parse`).
"""

from __future__ import annotations

from dataclasses import dataclass, field
from pathlib import Path
import re
import tomllib
from urllib.parse import unquote


@dataclass(frozen=True)
class BookSpec:
    """Metadata for one of the 7 published mdBook books."""

    slug: str
    root_rel: str
    default_src: str
    site_url: str
    has_twins: bool = False


BOOKS: tuple[BookSpec, ...] = (
    BookSpec("atlas", "pkgs/atlas-search", "book", "/code/atlas/"),
    BookSpec("code-book", "pkgs/code-book", "book", "/code/code/"),
    BookSpec("fleet", "pkgs/fleet", "book", "/code/fleet/"),
    BookSpec("id", "pkgs/id", "book", "/code/id/"),
    BookSpec("lab", "pkgs/lab", "book", "/code/lab/"),
    BookSpec("mcpx", "pkgs/mcpx", "docs", "/code/", has_twins=True),
    BookSpec("pm-stack", "pm-stack", "book", "/code/pm/"),
)

BOOKS_BY_SLUG: dict[str, BookSpec] = {spec.slug: spec for spec in BOOKS}

# Extra standalone Markdown graphs checked alongside books on full repo runs.
EXTRA_REPO_MARKDOWN_FILES: tuple[str, ...] = ("pkgs/bedside-and-away/WORK-GRAPH.md",)

# Fenced code block opener/closer regex (CommonMark up to 3 leading spaces).
_FENCE_RE = re.compile(r"^ {0,3}(`{3,}|~{3,})(.*)$")
_HTML_COMMENT_RE = re.compile(r"<!--.*?-->", re.DOTALL)
_SCHEME_RE = re.compile(r"^[a-zA-Z][a-zA-Z0-9+.-]*:")
_PART_HEADING_RE = re.compile(r"^ {0,3}#{1,6}\s+")
_HR_RE = re.compile(r"^ {0,3}(?:[-*_]\s*){3,}$")


@dataclass(frozen=True)
class SummaryEntry:
    """Single chapter link parsed from a book's SUMMARY.md."""

    line: int
    title: str
    raw_target: str
    is_draft: bool
    rel_path: str | None = None
    resolved_path: Path | None = None


@dataclass
class LoadedBook:
    """Parsed book.toml and SUMMARY.md state for one book."""

    spec: BookSpec
    book_root: Path
    book_toml_path: Path
    src_dir: Path
    summary_path: Path
    create_missing: object
    entries: list[SummaryEntry] = field(default_factory=list)
    errors: list[tuple[str, str, int | None, str]] = field(default_factory=list)


def get_book_specs(selected_slugs: list[str] | None = None) -> list[BookSpec]:
    """Return requested BookSpec entries in canonical order, validating slugs."""
    if not selected_slugs:
        return list(BOOKS)
    unknown = [slug for slug in selected_slugs if slug not in BOOKS_BY_SLUG]
    if unknown:
        valid = ", ".join(BOOKS_BY_SLUG.keys())
        raise ValueError(
            f"Unknown --book slug(s): {', '.join(unknown)}. Valid slugs: {valid}"
        )
    seen: set[str] = set()
    ordered: list[BookSpec] = []
    for slug in selected_slugs:
        if slug not in seen:
            seen.add(slug)
            ordered.append(BOOKS_BY_SLUG[slug])
    return ordered


def _parse_markdown_link_line(stripped: str) -> tuple[str, str] | None:
    """Parse a single SUMMARY.md chapter line of form `[-*+]? [Title](target)`.

    Handles nested brackets inside `[Title]` (e.g. inline code or `[foo [bar]]`)
    and balanced parentheses or `<...>` angle-bracket targets.
    """
    text = stripped
    # Strip optional list marker (`- `, `* `, `+ `) and any nested list indentation.
    m = re.match(r"^(?:[-*+]\s+)+", text)
    if m:
        text = text[m.end() :]

    if not text.startswith("["):
        return None

    # Walk to matching `]`, tracking inline backticks and nested brackets.
    idx = 1
    depth = 1
    in_ticks = 0
    escaped = False
    while idx < len(text) and depth > 0:
        ch = text[idx]
        if escaped:
            escaped = False
            idx += 1
            continue
        if ch == "\\" and in_ticks == 0:
            escaped = True
            idx += 1
            continue
        if ch == "`":
            tick_start = idx
            while idx < len(text) and text[idx] == "`":
                idx += 1
            tick_len = idx - tick_start
            if in_ticks == 0:
                in_ticks = tick_len
            elif in_ticks == tick_len:
                in_ticks = 0
            continue
        if in_ticks == 0:
            if ch == "[":
                depth += 1
            elif ch == "]":
                depth -= 1
                if depth == 0:
                    break
        idx += 1

    if depth != 0:
        return None

    title = text[1:idx]
    rest = text[idx + 1 :]
    if not rest.startswith("("):
        return None

    # Walk to matching `)` for link destination.
    p_idx = 1
    p_depth = 1
    in_angle = False
    escaped = False
    while p_idx < len(rest) and p_depth > 0:
        ch = rest[p_idx]
        if escaped:
            escaped = False
            p_idx += 1
            continue
        if ch == "\\":
            escaped = True
            p_idx += 1
            continue
        if ch == "<" and p_idx == 1:
            in_angle = True
            p_idx += 1
            continue
        if ch == ">" and in_angle:
            in_angle = False
            p_idx += 1
            continue
        if not in_angle:
            if ch == "(":
                p_depth += 1
            elif ch == ")":
                p_depth -= 1
                if p_depth == 0:
                    break
        p_idx += 1

    if p_depth != 0:
        return None

    raw_dest = rest[1:p_idx].strip()
    return title.strip(), raw_dest


def _strip_optional_link_title(raw_dest: str) -> str:
    """Strip optional quoted title from a Markdown link destination."""
    dest = raw_dest.strip()
    if dest.startswith("<"):
        end_angle = dest.find(">")
        if end_angle != -1:
            return dest[1:end_angle].strip()
    # Split off trailing whitespace + quoted title if present.
    m = re.match(r'^(\S+)(?:\s+(?:"[^"]*"|\'[^\']*\'|\([^)]*\)))?$', dest)
    if m:
        return m.group(1)
    return dest


def parse_summary(
    summary_path: Path, src_dir: Path
) -> tuple[list[SummaryEntry], list[tuple[int, str]]]:
    """Parse an mdBook SUMMARY.md file into structured entries and syntax/target errors."""
    try:
        text = summary_path.read_text(encoding="utf-8")
    except (OSError, UnicodeDecodeError) as exc:
        return [], [(1, f"Unable to read SUMMARY.md: {exc}")]
    # Preserve line numbers when removing multiline HTML comments.
    cleaned = _HTML_COMMENT_RE.sub(
        lambda match: "\n" * match.group(0).count("\n"), text
    )

    entries: list[SummaryEntry] = []
    errors: list[tuple[int, str]] = []
    try:
        src_resolved = src_dir.resolve()
    except (OSError, RuntimeError) as exc:
        return [], [(1, f"Unable to resolve book src directory: {exc}")]

    in_fence_char = ""
    in_fence_len = 0

    for lineno, raw_line in enumerate(cleaned.splitlines(), start=1):
        fence_m = _FENCE_RE.match(raw_line)
        if fence_m:
            marker = fence_m.group(1)
            if not in_fence_char:
                in_fence_char = marker[0]
                in_fence_len = len(marker)
            elif (
                marker[0] == in_fence_char
                and len(marker) >= in_fence_len
                and fence_m.group(2).strip() == ""
            ):
                in_fence_char = ""
                in_fence_len = 0
            continue
        if in_fence_char:
            continue

        stripped = raw_line.strip()
        if not stripped or _PART_HEADING_RE.match(raw_line) or _HR_RE.match(raw_line):
            continue

        parsed = _parse_markdown_link_line(stripped)
        if parsed is None:
            continue

        title, raw_dest = parsed
        # mdBook draft chapters use `()` or `(<>)`.
        if raw_dest in ("", "<>"):
            entries.append(
                SummaryEntry(
                    line=lineno,
                    title=title,
                    raw_target=raw_dest,
                    is_draft=True,
                )
            )
            continue

        dest = _strip_optional_link_title(raw_dest)
        if not dest:
            entries.append(
                SummaryEntry(
                    line=lineno,
                    title=title,
                    raw_target=raw_dest,
                    is_draft=True,
                )
            )
            continue

        if _SCHEME_RE.match(dest) or dest.startswith("/"):
            errors.append(
                (
                    lineno,
                    f"SUMMARY.md chapter target must be a book-relative path, got {dest!r}",
                )
            )
            continue

        target_part = unquote(dest.split("#", 1)[0])
        if "\x00" in target_part:
            errors.append(
                (
                    lineno,
                    f"SUMMARY.md chapter target contains null byte: {dest!r}",
                )
            )
            continue
        if target_part.startswith("./"):
            target_part = target_part[2:]

        try:
            candidate = (src_dir / target_part).resolve()
        except (OSError, RuntimeError) as exc:
            errors.append(
                (
                    lineno,
                    f"SUMMARY.md chapter target {dest!r} could not be resolved: {exc}",
                )
            )
            continue
        try:
            rel_posix = candidate.relative_to(src_resolved).as_posix()
        except ValueError:
            errors.append(
                (
                    lineno,
                    f"SUMMARY.md chapter target {dest!r} escapes book src directory",
                )
            )
            continue

        if not candidate.is_file():
            errors.append(
                (
                    lineno,
                    f"SUMMARY.md chapter target {dest!r} does not exist on disk",
                )
            )
            continue

        entries.append(
            SummaryEntry(
                line=lineno,
                title=title,
                raw_target=raw_dest,
                is_draft=False,
                rel_path=rel_posix,
                resolved_path=candidate,
            )
        )

    return entries, errors


def load_book(repo_root: Path, spec: BookSpec) -> LoadedBook:
    """Load book.toml and SUMMARY.md for a BookSpec, collecting Check 1 & 2 findings."""
    book_root = repo_root / spec.root_rel
    book_toml_path = book_root / "book.toml"
    default_src_dir = book_root / spec.default_src
    summary_path = default_src_dir / "SUMMARY.md"

    loaded = LoadedBook(
        spec=spec,
        book_root=book_root,
        book_toml_path=book_toml_path,
        src_dir=default_src_dir,
        summary_path=summary_path,
        create_missing=None,
    )

    toml_rel = f"{spec.root_rel}/book.toml"
    if not book_toml_path.is_file():
        loaded.errors.append(
            ("book-toml", toml_rel, None, f"Missing book.toml at {toml_rel}")
        )
        return loaded

    try:
        parsed_toml = tomllib.loads(book_toml_path.read_text(encoding="utf-8"))
    except (OSError, UnicodeDecodeError, tomllib.TOMLDecodeError) as exc:
        loaded.errors.append(
<<<<<<< HEAD
            ("book-toml", toml_rel, None, f"Invalid or unreadable TOML in {toml_rel}: {exc}")
=======
            (
                "book-toml",
                toml_rel,
                None,
                f"Invalid or unreadable TOML in {toml_rel}: {exc}",
            )
>>>>>>> origin/main
        )
        return loaded

    book_cfg = parsed_toml.get("book", {})
    src_val = (
        book_cfg.get("src", spec.default_src)
        if isinstance(book_cfg, dict)
        else spec.default_src
    )
    if not isinstance(src_val, str) or not src_val.strip():
        loaded.errors.append(
            (
                "book-toml",
                toml_rel,
                None,
                f"Invalid [book].src in {toml_rel}: {src_val!r}",
            )
        )
        src_val = spec.default_src

    loaded.src_dir = book_root / src_val
    loaded.summary_path = loaded.src_dir / "SUMMARY.md"

    build_cfg = parsed_toml.get("build", {})
    create_missing = (
        build_cfg.get("create-missing") if isinstance(build_cfg, dict) else None
    )
    loaded.create_missing = create_missing
    if create_missing is not False:
        loaded.errors.append(
            (
                "create-missing",
                toml_rel,
                None,
                f"[build].create-missing must be false in {toml_rel} (found {create_missing!r})",
            )
        )

    summary_rel = f"{spec.root_rel}/{src_val}/SUMMARY.md"
    if not loaded.summary_path.is_file():
        loaded.errors.append(
            ("summary-links", summary_rel, None, f"Missing SUMMARY.md at {summary_rel}")
        )
        return loaded

    entries, summary_errors = parse_summary(loaded.summary_path, loaded.src_dir)
    loaded.entries = entries
    for lineno, message in summary_errors:
        loaded.errors.append(("summary-links", summary_rel, lineno, message))

    return loaded


def build_pages_url_index(
    loaded_books: list[LoadedBook],
) -> tuple[set[str], dict[str, Path]]:
    """Build canonical GitHub Pages URL path set and HTML->source Markdown map.

    Paths are normalized POSIX URL paths starting with `/code`.
    """
    valid_paths: set[str] = set()
    path_to_md: dict[str, Path] = {}

    for loaded in loaded_books:
        base = loaded.spec.site_url
        if not base.endswith("/"):
            base = base + "/"
        valid_paths.add(base)
        valid_paths.add(base.rstrip("/"))
        valid_paths.add(base + "index.html")
        valid_paths.add(base + "print.html")
        valid_paths.add(base + "404.html")

        first_entry_md: Path | None = None
        for entry in loaded.entries:
            if entry.is_draft or not entry.rel_path or entry.resolved_path is None:
                continue
            if first_entry_md is None:
                first_entry_md = entry.resolved_path

            rel = entry.rel_path
            if rel.lower().endswith(".md"):
                html_rel = rel[:-3] + ".html"
            else:
                html_rel = rel

            html_url = base + html_rel
            valid_paths.add(html_url)
            path_to_md[html_url] = entry.resolved_path

            # mdBook maps README.md / index.md to both `<dir>/index.html` and `<dir>/`.
            p_rel = Path(rel)
            if p_rel.name.lower() in ("readme.md", "index.md"):
                parent_str = (
                    "" if str(p_rel.parent) == "." else f"{p_rel.parent.as_posix()}/"
                )
                dir_index = base + parent_str + "index.html"
                dir_slash = base + parent_str
                dir_noslash = dir_slash.rstrip("/")
                for alias in (dir_index, dir_slash, dir_noslash):
                    valid_paths.add(alias)
                    path_to_md.setdefault(alias, entry.resolved_path)

            if loaded.spec.has_twins:
                # mcpx docs-twins emits `<page>.html.md` for every HTML chapter.
                valid_paths.add(html_url + ".md")
                if p_rel.name.lower() in ("readme.md", "index.md"):
                    parent_str = (
                        ""
                        if str(p_rel.parent) == "."
                        else f"{p_rel.parent.as_posix()}/"
                    )
                    valid_paths.add(base + parent_str + "index.html.md")

        if first_entry_md is not None:
            path_to_md.setdefault(base, first_entry_md)
            path_to_md.setdefault(base.rstrip("/"), first_entry_md)
            path_to_md.setdefault(base + "index.html", first_entry_md)

        if loaded.spec.has_twins:
            valid_paths.add(base + "llms.txt")
            valid_paths.add(base + "llms-full.txt")
            valid_paths.add(base + "index.html.md")

    return valid_paths, path_to_md
