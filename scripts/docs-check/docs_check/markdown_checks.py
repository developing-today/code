"""Fence-aware Markdown validators (Checks 3, 4, 5, 6, and 7).

Implements:
- Check 3: H1 == SUMMARY alignment (with exact 2-entry upstream mcpx baseline)
- Check 4: Relative `.md` links and `#fragment` anchor resolution
- Check 5: Cross-book `developing-today.github.io/code/...` URL validation
- Check 6: Fence-aware Markdown pipe-table validation (with exact 1-entry upstream id baseline)
- Check 7: Mermaid fence balance, non-empty body, and valid diagram header validation

Uses only Python 3.12 stdlib.
"""

from __future__ import annotations

from dataclasses import dataclass
from pathlib import Path
import re
from urllib.parse import unquote, urlsplit

from docs_check.books import LoadedBook

# Exact 2-entry pre-existing upstream H1 baseline (keyed by repo-rel path -> (summary, h1)).
# Disabled completely when `--strict-no-baseline` is passed.
UPSTREAM_H1_ALLOWLIST: dict[str, tuple[str, str | None]] = {
    "pkgs/mcpx/docs/index.md": ("mcpx", None),
    "pkgs/mcpx/docs/daemon-auth.md": (
        "Daemon authentication",
        "Daemon authentication: per-user keys and capability ceilings",
    ),
}

# Exact 1-entry pre-existing upstream malformed table row baseline
# (keyed by (repo-rel path, 1-based line) -> (header_cols, row_cols)).
# Disabled completely when `--strict-no-baseline` is passed.
UPSTREAM_TABLE_ALLOWLIST: dict[tuple[str, int], tuple[int, int]] = {
    ("pkgs/id/book/reference/cli-gallery-walk.md", 384): (4, 5),
}

FORBIDDEN_PAGES_PREFIXES: tuple[str, ...] = (
    "/code/mcpx",
    "/code/code-book",
    "/code/pm-stack",
)

MDBOOK_HASHED_TOC_RE = re.compile(r"^/code/toc-[0-9a-f]+\.js$")

VALID_MERMAID_HEADERS: frozenset[str] = frozenset(
    {
        "flowchart",
        "graph",
        "sequenceDiagram",
        "stateDiagram",
        "stateDiagram-v2",
        "erDiagram",
        "gantt",
        "classDiagram",
        "pie",
        "gitGraph",
        "journey",
        "mindmap",
        "timeline",
        "quadrantChart",
        "requirementDiagram",
        "C4Context",
        "C4Container",
        "C4Component",
        "C4Dynamic",
        "C4Deployment",
        "sankey-beta",
        "xychart-beta",
        "block-beta",
        "packet-beta",
        "kanban",
        "architecture-beta",
        "zenuml",
        "radar-beta",
        "treemap-beta",
    }
)

_FENCE_RE = re.compile(r"^ {0,3}(`{3,}|~{3,})(.*)$")
_HEADING_RE = re.compile(r"^ {0,3}(#{1,6})\s+(.+?)\s*$")
_H1_RE = re.compile(r"^ {0,3}#\s+(.+?)\s*$")
_CUSTOM_ID_RE = re.compile(r"\s*\{#([A-Za-z0-9_.:-]+)\}\s*$")
_HTML_ID_RE = re.compile(
    r"""\b(?:id|name)\s*=\s*(?:"([^"]+)"|'([^']+)')""", re.IGNORECASE
)
_HTML_TAG_RE = re.compile(r"<[^>]+>")
_MD_LINK_INLINE_RE = re.compile(r"\[([^\]]+)\]\([^)]*\)")
_REF_DEF_RE = re.compile(r"^ {0,3}\[[^\]]+\]:\s*(\S+)")
_SCHEME_RE = re.compile(r"^[a-zA-Z][a-zA-Z0-9+.-]*:")
_PAGES_URL_RE = re.compile(
    r"https?://developing-today\.github\.io(/code(?:/[^\s)\]>\"'`*]*)?)"
)
_SEP_CELL_RE = re.compile(r"^:?-{1,}:?$")
_SEP_ATTEMPT_CELL_RE = re.compile(r"^[:\-]+$")


@dataclass(frozen=True)
class ValidationFinding:
    """Single validation error or baseline note emitted by docs-check."""

    check: str
    path: str
    line: int | None
    message: str

    def to_dict(self) -> dict[str, object]:
        return {
            "check": self.check,
            "path": self.path,
            "line": self.line,
            "message": self.message,
        }

    def format_line(self) -> str:
        loc = f"{self.path}:{self.line}" if self.line is not None else self.path
        return f"[{self.check}] {loc}: {self.message}"


def _mask_html_comments_preserving_lines(text: str) -> str:
    """Replace HTML comments `<!-- ... -->` outside fences and inline code spans.

    Preserves exact 1-based line numbers by keeping newlines inside stripped comments.
    """
    if "<!--" not in text:
        return text
    out: list[str] = []
    n = len(text)
    idx = 0
    at_line_start = True
    in_fence_char = ""
    in_fence_len = 0

    while idx < n:
        if at_line_start:
            line_end = text.find("\n", idx)
            if line_end == -1:
                line_end = n
            line = text[idx:line_end]
            fence_m = _FENCE_RE.match(line)
            if fence_m:
                marker = fence_m.group(1)
                info = fence_m.group(2)
                if not in_fence_char and not (marker[0] == "`" and "`" in info):
                    in_fence_char = marker[0]
                    in_fence_len = len(marker)
                    out.append(text[idx : min(line_end + 1, n)])
                    idx = min(line_end + 1, n)
                    at_line_start = True
                    continue
                if (
                    in_fence_char
                    and marker[0] == in_fence_char
                    and len(marker) >= in_fence_len
                    and info.strip() == ""
                ):
                    in_fence_char = ""
                    in_fence_len = 0
                    out.append(text[idx : min(line_end + 1, n)])
                    idx = min(line_end + 1, n)
                    at_line_start = True
                    continue
            if in_fence_char:
                out.append(text[idx : min(line_end + 1, n)])
                idx = min(line_end + 1, n)
                at_line_start = True
                continue
            at_line_start = False

        ch = text[idx]
        if ch == "\n":
            out.append("\n")
            idx += 1
            at_line_start = True
            continue

        # Preserve inline code spans untouched so `<!-- ... -->` inside backticks stays intact.
        if ch == "`":
            tick_start = idx
            while idx < n and text[idx] == "`":
                idx += 1
            tick_len = idx - tick_start
            line_end = text.find("\n", idx)
            if line_end == -1:
                line_end = n
            search = idx
            found = -1
            while search < line_end:
                if text[search] == "`":
                    run_start = search
                    while search < line_end and text[search] == "`":
                        search += 1
                    if search - run_start == tick_len:
                        found = search
                        break
                else:
                    search += 1
            if found != -1:
                out.append(text[tick_start:found])
                idx = found
            else:
                out.append(text[tick_start:idx])
            continue

        # Strip HTML comment outside fences and inline code spans.
        if text.startswith("<!--", idx):
            end_comment = text.find("-->", idx + 4)
            if end_comment != -1:
                comment_slice = text[idx : end_comment + 3]
                out.append("\n" * comment_slice.count("\n"))
                idx = end_comment + 3
                continue

        out.append(ch)
        idx += 1

    return "".join(out)


def _strip_inline_code(line: str) -> str:
    """Replace backtick-delimited inline code spans with spaces of equal length."""
    out: list[str] = []
    idx = 0
    n = len(line)
    while idx < n:
        if line[idx] == "`":
            tick_start = idx
            while idx < n and line[idx] == "`":
                idx += 1
            tick_len = idx - tick_start
            # Find matching closing run of exact length `tick_len`.
            search = idx
            found = -1
            while search < n:
                if line[search] == "`":
                    run_start = search
                    while search < n and line[search] == "`":
                        search += 1
                    if search - run_start == tick_len:
                        found = search
                        break
                else:
                    search += 1
            if found != -1:
                out.append(" " * (found - tick_start))
                idx = found
            else:
                out.append(line[tick_start:idx])
        else:
            out.append(line[idx])
            idx += 1
    return "".join(out)


def _iter_non_fence_lines(text: str) -> list[tuple[int, str]]:
    """Return `(1-based lineno, line)` for all lines outside fenced code blocks."""
    cleaned = _mask_html_comments_preserving_lines(text)
    result: list[tuple[int, str]] = []
    in_fence_char = ""
    in_fence_len = 0

    for lineno, line in enumerate(cleaned.splitlines(), start=1):
        fence_m = _FENCE_RE.match(line)
        if fence_m:
            marker = fence_m.group(1)
            info = fence_m.group(2)
            if not in_fence_char:
                # Per CommonMark, backtick info strings cannot contain backticks.
                if marker[0] == "`" and "`" in info:
                    result.append((lineno, line))
                    continue
                in_fence_char = marker[0]
                in_fence_len = len(marker)
                continue
            if (
                marker[0] == in_fence_char
                and len(marker) >= in_fence_len
                and info.strip() == ""
            ):
                in_fence_char = ""
                in_fence_len = 0
                continue
            continue
        if not in_fence_char:
            result.append((lineno, line))
    return result


def extract_first_h1(text: str) -> str | None:
    """Extract the first Markdown `# H1` outside fenced code blocks and YAML frontmatter."""
    lines = _mask_html_comments_preserving_lines(text).splitlines()
    start_idx = 0
    if lines and lines[0].strip() == "---":
        for i in range(1, len(lines)):
            if lines[i].strip() in ("---", "..."):
                start_idx = i + 1
                break

    in_fence_char = ""
    in_fence_len = 0
    for line in lines[start_idx:]:
        fence_m = _FENCE_RE.match(line)
        if fence_m:
            marker = fence_m.group(1)
            info = fence_m.group(2)
            if not in_fence_char:
                if marker[0] == "`" and "`" in info:
                    pass
                else:
                    in_fence_char = marker[0]
                    in_fence_len = len(marker)
                    continue
            elif (
                marker[0] == in_fence_char
                and len(marker) >= in_fence_len
                and info.strip() == ""
            ):
                in_fence_char = ""
                in_fence_len = 0
                continue
            else:
                continue
        if in_fence_char:
            continue

        m = _H1_RE.match(line)
        if m:
            heading = m.group(1).strip()
            # Strip optional closing ATX hashes (`# Title #`).
            heading = re.sub(r"\s+#+\s*$", "", heading).strip()
            return heading
    return None


def _clean_heading_for_slug(heading: str) -> str:
    """Strip Markdown inline syntax from heading text before slugification."""
    # Remove optional closing ATX hashes.
    s = re.sub(r"\s+#+\s*$", "", heading.strip())
    # Replace Markdown links `[text](url)` with `text`.
    s = _MD_LINK_INLINE_RE.sub(r"\1", s)
    # Remove inline backticks (keeping content).
    s = s.replace("`", "")
    # Remove HTML tags.
    s = _HTML_TAG_RE.sub("", s)
    # Remove common emphasis/strikethrough markers while keeping word underscores.
    s = re.sub(r"(\*\*|__|\*|~~)", "", s)
    return s.strip()


def _github_slug(text: str) -> str:
    """Compute GitHub / mdBook-compatible lowercase anchor slug."""
    cleaned = _clean_heading_for_slug(text).lower()
    # Keep unicode alphanumerics, spaces, hyphens, underscores.
    chars: list[str] = []
    for ch in cleaned:
        if ch.isalnum() or ch in (" ", "-", "_"):
            chars.append(ch)
    return "".join(chars).strip().replace(" ", "-")


def _mdbook_slug(text: str) -> str:
    """Compute mdBook's `id_from_content` slug variant (drops non-alnum except `-`, `_`, space)."""
    cleaned = _clean_heading_for_slug(text).lower()
    chars: list[str] = []
    for ch in cleaned:
        if ch.isalnum() or ch in ("-", "_"):
            chars.append(ch)
        elif ch.isspace():
            chars.append("-")
    return "".join(chars)


def extract_heading_anchors(text: str) -> set[str]:
    """Extract all valid `#fragment` anchors (headings + HTML ids + `{#id}`) from Markdown."""
    anchors: set[str] = set()
    gh_counts: dict[str, int] = {}
    mb_counts: dict[str, int] = {}

    for _lineno, line in _iter_non_fence_lines(text):
        # Collect explicit HTML id="..." / name="..." anchors.
        for html_m in _HTML_ID_RE.finditer(line):
            anchor = html_m.group(1) or html_m.group(2)
            if anchor:
                anchors.add(anchor)
                anchors.add(anchor.lower())

        m = _HEADING_RE.match(line)
        if not m:
            continue
        raw_heading = m.group(2).strip()
        custom_m = _CUSTOM_ID_RE.search(raw_heading)
        if custom_m:
            custom_id = custom_m.group(1)
            anchors.add(custom_id)
            anchors.add(custom_id.lower())
            raw_heading = raw_heading[: custom_m.start()].strip()

        for slug_fn, counts in ((_github_slug, gh_counts), (_mdbook_slug, mb_counts)):
            base = slug_fn(raw_heading)
            if not base:
                continue
            seen = counts.get(base, 0)
            if seen == 0:
                anchors.add(base)
            else:
                anchors.add(f"{base}-{seen}")
            counts[base] = seen + 1

    return anchors


def _extract_inline_links(line: str) -> list[str]:
    """Extract raw link destinations from `[text](dest)` outside inline code spans."""
    masked = _strip_inline_code(line)
    dests: list[str] = []
    n = len(masked)
    idx = 0
    while idx < n:
        if masked[idx] == "[":
            # Find matching `]` on the same line.
            j = idx + 1
            depth = 1
            escaped = False
            while j < n and depth > 0:
                ch = masked[j]
                if escaped:
                    escaped = False
                    j += 1
                    continue
                if ch == "\\":
                    escaped = True
                    j += 1
                    continue
                if ch == "[":
                    depth += 1
                elif ch == "]":
                    depth -= 1
                    if depth == 0:
                        break
                j += 1
            if depth == 0 and j + 1 < n and masked[j + 1] == "(":
                # Walk balanced `(...)` using original `line` so URLs aren't altered.
                k = j + 2
                p_depth = 1
                in_angle = False
                escaped = False
                while k < n and p_depth > 0:
                    ch = line[k]
                    if escaped:
                        escaped = False
                        k += 1
                        continue
                    if ch == "\\":
                        escaped = True
                        k += 1
                        continue
                    if ch == "<" and k == j + 2:
                        in_angle = True
                        k += 1
                        continue
                    if ch == ">" and in_angle:
                        in_angle = False
                        k += 1
                        continue
                    if not in_angle:
                        if ch == "(":
                            p_depth += 1
                        elif ch == ")":
                            p_depth -= 1
                            if p_depth == 0:
                                break
                    k += 1
                if p_depth == 0:
                    dests.append(line[j + 2 : k].strip())
                    idx = k + 1
                    continue
        idx += 1
    return dests


def _clean_link_dest(raw_dest: str) -> str:
    """Strip angle brackets and optional link title from a Markdown link destination."""
    dest = raw_dest.strip()
    if not dest:
        return ""
    if dest.startswith("<"):
        end = dest.find(">")
        if end != -1:
            return dest[1:end].strip()
    m = re.match(r'^(\S+)(?:\s+(?:"[^"]*"|\'[^\']*\'|\([^)]*\)))?$', dest)
    if m:
        return m.group(1)
    return dest


def _check_pages_url_path(
    *,
    rel_path: str,
    lineno: int,
    raw_url: str,
    url_path: str,
    valid_pages_paths: set[str],
) -> ValidationFinding | None:
    """Validate a single `/code...` Pages URL path against the 7-book deployed index."""
    # Trim accidental trailing punctuation or Markdown emphasis from bare URLs.
    clean_path = url_path.rstrip(".,;:!?*_~")
    if "?" in clean_path:
        clean_path = clean_path.split("?", 1)[0]
    if "#" in clean_path:
        clean_path = clean_path.split("#", 1)[0]

    for bad_prefix in FORBIDDEN_PAGES_PREFIXES:
        if clean_path == bad_prefix or clean_path.startswith(bad_prefix + "/"):
            return ValidationFinding(
                check="cross-book-urls",
                path=rel_path,
                line=lineno,
                message=(
                    f"Forbidden stale Pages prefix {bad_prefix!r} in URL {raw_url!r} "
                    "(mcpx mounts at /code/, code-book at /code/code/, pm-stack at /code/pm/)"
                ),
            )

    if MDBOOK_HASHED_TOC_RE.match(clean_path):
        return None

    if clean_path not in valid_pages_paths:
        return ValidationFinding(
            check="cross-book-urls",
            path=rel_path,
            line=lineno,
            message=f"Unmapped GitHub Pages URL {raw_url!r} (path {clean_path!r} would 404)",
        )

    return None


def _split_table_cells(line: str) -> list[str]:
    """Split a Markdown pipe-table row into cells, ignoring pipes in backticks or `\\|`."""
    stripped = line.strip()
    # Track raw unescaped, non-code pipe positions.
    pipes: list[int] = []
    idx = 0
    n = len(stripped)
    in_ticks = 0
    escaped = False
    while idx < n:
        ch = stripped[idx]
        if escaped:
            escaped = False
            idx += 1
            continue
        if ch == "\\" and in_ticks == 0:
            escaped = True
            idx += 1
            continue
        if ch == "`":
            run_start = idx
            while idx < n and stripped[idx] == "`":
                idx += 1
            run_len = idx - run_start
            if in_ticks == 0:
                # CommonMark: a backtick run opens an inline code span only if a
                # matching closing run of exact length `run_len` exists on this line.
                search = idx
                has_closing = False
                while search < n:
                    if stripped[search] == "`":
                        close_start = search
                        while search < n and stripped[search] == "`":
                            search += 1
                        if search - close_start == run_len:
                            has_closing = True
                            break
                    else:
                        search += 1
                if has_closing:
                    in_ticks = run_len
            elif in_ticks == run_len:
                in_ticks = 0
            continue
        if ch == "|" and in_ticks == 0:
            pipes.append(idx)
        idx += 1

    if not pipes:
        return []

    # Remove optional leading pipe at index 0 and trailing pipe at n-1.
    start = 0
    end = n
    inner_pipes = list(pipes)
    if inner_pipes and inner_pipes[0] == 0:
        start = 1
        inner_pipes = inner_pipes[1:]
    if inner_pipes and inner_pipes[-1] == n - 1:
        end = n - 1
        inner_pipes = inner_pipes[:-1]

    cells: list[str] = []
    prev = start
    for pos in inner_pipes:
        cells.append(stripped[prev:pos].strip())
        prev = pos + 1
    cells.append(stripped[prev:end].strip())
    return cells


def _has_unescaped_pipe(line: str) -> bool:
    """Return True if line contains at least one pipe outside inline code and `\\|`."""
    return len(_split_table_cells(line)) > 0


def _is_valid_separator_row(cells: list[str]) -> bool:
    """Return True if every cell is a valid GFM table separator cell (`^:?-{1,}:?$`)."""
    return bool(cells) and all(bool(_SEP_CELL_RE.match(cell)) for cell in cells)


def _looks_like_malformed_separator_row(line: str, cells: list[str]) -> bool:
    """Detect a broken separator row on a pipe-framed table (e.g. `| --- | === |`)."""
    stripped = line.strip()
    if not (stripped.startswith("|") and stripped.endswith("|")):
        return False
    if not cells or _is_valid_separator_row(cells):
        return False
    # At least one valid separator cell AND all cells consist solely of separator-like punctuation
    # or empty cells (e.g. `| --- | |` or `| --- | === |` or `| --- | ::-:: |`).
    has_valid_sep = any(_SEP_CELL_RE.match(c) for c in cells)
    if not has_valid_sep:
        return False
    return all(
        c == ""
        or _SEP_CELL_RE.match(c)
        or _SEP_ATTEMPT_CELL_RE.match(c)
        or set(c) <= set("-:= ")
        for c in cells
    )


def check_tables(
    text: str,
    rel_path: str,
    *,
    strict_no_baseline: bool = False,
    baseline_notes: list[ValidationFinding] | None = None,
) -> list[ValidationFinding]:
    """Check 6: Fence-aware Markdown pipe-table validator."""
    findings: list[ValidationFinding] = []
    non_fence = _iter_non_fence_lines(text)
    count = len(non_fence)
    i = 0

    while i < count - 1:
        lineno_h, line_h = non_fence[i]
        lineno_s, line_s = non_fence[i + 1]

        # Header and separator must be contiguous source lines.
        if lineno_s != lineno_h + 1:
            i += 1
            continue

        if not _has_unescaped_pipe(line_h) or not _has_unescaped_pipe(line_s):
            i += 1
            continue

        # Blockquote prefixes (`> | ...`) are stripped consistently if both start with `>`.
        h_clean = line_h.lstrip()
        s_clean = line_s.lstrip()
        if h_clean.startswith(">") and s_clean.startswith(">"):
            h_clean = h_clean.lstrip("> ").rstrip()
            s_clean = s_clean.lstrip("> ").rstrip()

        header_cells = _split_table_cells(h_clean)
        sep_cells = _split_table_cells(s_clean)

        if _looks_like_malformed_separator_row(s_clean, sep_cells):
            findings.append(
                ValidationFinding(
                    check="tables",
                    path=rel_path,
                    line=lineno_s,
                    message=f"Malformed Markdown table separator row: {line_s.strip()!r}",
                )
            )
            i += 2
            continue

        if not _is_valid_separator_row(sep_cells):
            i += 1
            continue

        expected_cols = len(header_cells)
        if len(sep_cells) != expected_cols:
            findings.append(
                ValidationFinding(
                    check="tables",
                    path=rel_path,
                    line=lineno_s,
                    message=(
                        f"Table separator has {len(sep_cells)} column(s), "
                        f"expected {expected_cols} to match header at line {lineno_h}"
                    ),
                )
            )

        # Validate contiguous body rows.
        j = i + 2
        prev_lineno = lineno_s
        while j < count:
            lineno_r, line_r = non_fence[j]
            if lineno_r != prev_lineno + 1:
                break
            stripped_r = line_r.strip()
            if not stripped_r:
                break
            r_clean = line_r.lstrip()
            if line_h.lstrip().startswith(">") and r_clean.startswith(">"):
                r_clean = r_clean.lstrip("> ").rstrip()
            if _HEADING_RE.match(r_clean) or not _has_unescaped_pipe(r_clean):
                break

            row_cells = _split_table_cells(r_clean)
            if len(row_cells) != expected_cols:
                key = (rel_path, lineno_r)
                allowed_pair = UPSTREAM_TABLE_ALLOWLIST.get(key)
                if not strict_no_baseline and allowed_pair == (
                    expected_cols,
                    len(row_cells),
                ):
                    if baseline_notes is not None:
                        baseline_notes.append(
                            ValidationFinding(
                                check="tables-baseline",
                                path=rel_path,
                                line=lineno_r,
                                message=(
                                    f"Pre-existing upstream table mismatch allowed by baseline "
                                    f"({len(row_cells)} vs {expected_cols} columns)"
                                ),
                            )
                        )
                else:
                    findings.append(
                        ValidationFinding(
                            check="tables",
                            path=rel_path,
                            line=lineno_r,
                            message=(
                                f"Table row has {len(row_cells)} column(s), "
                                f"expected {expected_cols} to match header at line {lineno_h}"
                            ),
                        )
                    )
            prev_lineno = lineno_r
            j += 1

        i = j

    return findings


def check_mermaid_fences(text: str, rel_path: str) -> list[ValidationFinding]:
    """Check 7: Validate Mermaid fenced code blocks (balance, non-empty, diagram header)."""
    findings: list[ValidationFinding] = []
    lines = text.splitlines()
    in_fence_char = ""
    in_fence_len = 0
    is_mermaid = False
    mermaid_start_line = 0
    mermaid_body: list[str] = []

    for lineno, line in enumerate(lines, start=1):
        fence_m = _FENCE_RE.match(line)
        if not in_fence_char:
            if fence_m:
                marker = fence_m.group(1)
                info = fence_m.group(2)
                if marker[0] == "`" and "`" in info:
                    continue
                in_fence_char = marker[0]
                in_fence_len = len(marker)
                first_token = info.strip().split()[0].lower() if info.strip() else ""
                if first_token == "mermaid":
                    is_mermaid = True
                    mermaid_start_line = lineno
                    mermaid_body = []
                else:
                    is_mermaid = False
        else:
            if (
                fence_m
                and fence_m.group(1)[0] == in_fence_char
                and len(fence_m.group(1)) >= in_fence_len
                and fence_m.group(2).strip() == ""
            ):
                if is_mermaid:
                    _validate_mermaid_body(
                        mermaid_body, rel_path, mermaid_start_line, findings
                    )
                in_fence_char = ""
                in_fence_len = 0
                is_mermaid = False
                mermaid_body = []
            elif is_mermaid:
                mermaid_body.append(line)

    if in_fence_char and is_mermaid:
        findings.append(
            ValidationFinding(
                check="mermaid",
                path=rel_path,
                line=mermaid_start_line,
                message="Unclosed Mermaid fenced code block (missing closing fence before EOF)",
            )
        )

    return findings


def _validate_mermaid_body(
    body_lines: list[str],
    rel_path: str,
    start_line: int,
    findings: list[ValidationFinding],
) -> None:
    """Validate non-empty body and first Mermaid diagram header after comments/frontmatter."""
    idx = 0
    n = len(body_lines)

    # Skip leading blank lines and `%%` comments before optional YAML frontmatter.
    while idx < n:
        s = body_lines[idx].strip()
        if not s or s.startswith("%%"):
            idx += 1
            continue
        break

    # Skip optional Mermaid YAML frontmatter (`--- ... ---`).
    if idx < n and body_lines[idx].strip() == "---":
        end_fm = -1
        for k in range(idx + 1, n):
            if body_lines[k].strip() == "---":
                end_fm = k
                break
        if end_fm == -1:
            findings.append(
                ValidationFinding(
                    check="mermaid",
                    path=rel_path,
                    line=start_line,
                    message="Unclosed YAML frontmatter (`---`) inside Mermaid block",
                )
            )
            return
        idx = end_fm + 1

    # Skip remaining blank lines and `%%` comments / directives.
    first_directive: str | None = None
    while idx < n:
        s = body_lines[idx].strip()
        if not s or s.startswith("%%"):
            idx += 1
            continue
        first_directive = s
        break

    if first_directive is None:
        findings.append(
            ValidationFinding(
                check="mermaid",
                path=rel_path,
                line=start_line,
                message="Empty Mermaid fenced code block (no diagram header or body)",
            )
        )
        return

    header_token = first_directive.split()[0]
    if header_token not in VALID_MERMAID_HEADERS:
        findings.append(
            ValidationFinding(
                check="mermaid",
                path=rel_path,
                line=start_line,
                message=(
                    f"Invalid Mermaid diagram header {header_token!r} "
                    f"(line: {first_directive!r})"
                ),
            )
        )


def safe_same_path(a: Path, b: Path) -> bool:
    """Return True iff a and b resolve to the same path, returning False on ELOOP/OSError."""
    try:
        return a.resolve() == b.resolve()
    except (OSError, RuntimeError):
        return False


def check_markdown_file(
    md_path: Path,
    repo_root: Path,
    valid_pages_paths: set[str],
    *,
    anchor_cache: dict[Path, set[str]],
    strict_no_baseline: bool = False,
    baseline_notes: list[ValidationFinding] | None = None,
) -> list[ValidationFinding]:
    """Run Checks 4, 5, 6, and 7 on a single Markdown file."""
    findings: list[ValidationFinding] = []
    repo_resolved = repo_root.resolve()
    try:
        raw_rel_path = md_path.relative_to(repo_root).as_posix()
    except ValueError:
        try:
            raw_rel_path = md_path.relative_to(repo_resolved).as_posix()
        except ValueError:
            raw_rel_path = md_path.as_posix()

    try:
        md_resolved = md_path.resolve()
    except (OSError, RuntimeError) as exc:
        findings.append(
            ValidationFinding(
                check="broken-symlink",
                path=raw_rel_path,
                line=None,
                message=f"Failed to resolve Markdown path: {exc}",
            )
        )
        return findings

    try:
        rel_path = md_resolved.relative_to(repo_resolved).as_posix()
    except ValueError:
        findings.append(
            ValidationFinding(
                check="broken-symlink",
                path=raw_rel_path,
                line=None,
                message=(
                    f"Markdown symlink escapes repository root "
                    f"(resolved to '{md_resolved}')"
                ),
            )
        )
        return findings

    if not md_resolved.is_file():
        findings.append(
            ValidationFinding(
                check="broken-symlink",
                path=raw_rel_path,
                line=None,
                message=(
                    f"Broken Markdown symlink or unreadable target: '{raw_rel_path}' "
                    f"(target '{md_resolved}' does not exist as a file)"
                ),
            )
        )
        return findings

    try:
        text = md_resolved.read_text(encoding="utf-8")
    except (OSError, UnicodeDecodeError) as exc:
        findings.append(
            ValidationFinding(
                check="broken-symlink",
                path=rel_path,
                line=None,
                message=f"Unable to read Markdown file '{rel_path}': {exc}",
            )
        )
        return findings

    def get_anchors(target: Path) -> set[str]:
        cached = anchor_cache.get(target)
        if cached is None:
            try:
                cached = extract_heading_anchors(target.read_text(encoding="utf-8"))
            except (OSError, UnicodeDecodeError):
                cached = set()
            anchor_cache[target] = cached
        return cached

    # Checks 4 & 5: Relative `.md` links, `#fragment` anchors, and cross-book Pages URLs.
    for lineno, line in _iter_non_fence_lines(text):
        masked = _strip_inline_code(line)

        # Scan bare or Markdown-embedded `developing-today.github.io/code...` URLs.
        for url_m in _PAGES_URL_RE.finditer(masked):
            raw_url = line[url_m.start() : url_m.end()].rstrip(".,;:!?)*_~")
            url_path = urlsplit(raw_url).path
            finding = _check_pages_url_path(
                rel_path=rel_path,
                lineno=lineno,
                raw_url=raw_url,
                url_path=url_path,
                valid_pages_paths=valid_pages_paths,
            )
            if finding is not None:
                findings.append(finding)

        # Gather inline `[text](dest)` and reference `[ref]: dest` destinations.
        raw_dests = _extract_inline_links(line)
        ref_m = _REF_DEF_RE.match(masked)
        if ref_m:
            raw_dests.append(line[ref_m.start(1) : ref_m.end(1)])

        for raw_dest in raw_dests:
            dest = _clean_link_dest(raw_dest)
            if not dest:
                continue

            # Root-relative `/code/...` Pages link?
            if dest == "/code" or dest.startswith("/code/"):
                finding = _check_pages_url_path(
                    rel_path=rel_path,
                    lineno=lineno,
                    raw_url=dest,
                    url_path=dest,
                    valid_pages_paths=valid_pages_paths,
                )
                if finding is not None:
                    findings.append(finding)
                continue

            # External scheme (`https:`, `mailto:`, etc.) — Pages URLs already checked above.
            if _SCHEME_RE.match(dest) or dest.startswith("//"):
                continue

            # Split path vs fragment (and strip any query string).
            path_part, has_hash, frag_part = dest.partition("#")
            path_part = path_part.split("?", 1)[0]
            frag = unquote(frag_part).strip() if has_hash else ""

            # Same-file `#fragment` link.
            if not path_part:
                if frag:
                    anchors = get_anchors(md_resolved)
                    if frag not in anchors and frag.lower() not in anchors:
                        findings.append(
                            ValidationFinding(
                                check="relative-links",
                                path=rel_path,
                                line=lineno,
                                message=f"Unresolved same-file anchor '#{frag}'",
                            )
                        )
                continue

            # Reject absolute filesystem links and repo-root escapes for ALL relative
            # targets (including non-.md paths like `../../../../../../etc/passwd`).
            decoded_path = unquote(path_part)
            if "\x00" in decoded_path:
                findings.append(
                    ValidationFinding(
                        check="relative-links",
                        path=rel_path,
                        line=lineno,
                        message=f"Invalid relative link target containing null byte: {dest!r}",
                    )
                )
                continue
            if decoded_path.startswith("/"):
                findings.append(
                    ValidationFinding(
                        check="relative-links",
                        path=rel_path,
                        line=lineno,
                        message=f"Absolute filesystem link not allowed: {dest!r}",
                    )
                )
                continue

            try:
                target_path = (md_resolved.parent / decoded_path).resolve()
            except (OSError, RuntimeError) as exc:
                findings.append(
                    ValidationFinding(
                        check="relative-links",
                        path=rel_path,
                        line=lineno,
                        message=f"Failed to resolve relative link {dest!r}: {exc}",
                    )
                )
                continue
            try:
                target_path.relative_to(repo_resolved)
            except ValueError:
                findings.append(
                    ValidationFinding(
                        check="relative-links",
                        path=rel_path,
                        line=lineno,
                        message=f"Relative link {dest!r} escapes repository root",
                    )
                )
                continue

            # Check existence and fragments for relative `.md` targets
            # (including `../` repo-internal links rewritten by docs.nix).
            if not decoded_path.lower().endswith(".md"):
                continue

            if not target_path.is_file():
                findings.append(
                    ValidationFinding(
                        check="relative-links",
                        path=rel_path,
                        line=lineno,
                        message=f"Broken relative Markdown link {dest!r} (target does not exist)",
                    )
                )
                continue

            if frag:
                target_anchors = get_anchors(target_path)
                if frag not in target_anchors and frag.lower() not in target_anchors:
                    target_rel = target_path.relative_to(repo_resolved).as_posix()
                    findings.append(
                        ValidationFinding(
                            check="relative-links",
                            path=rel_path,
                            line=lineno,
                            message=(
                                f"Broken fragment '#{frag}' in link {dest!r} "
                                f"(not found in {target_rel})"
                            ),
                        )
                    )

    # Check 6: Tables
    findings.extend(
        check_tables(
            text,
            rel_path,
            strict_no_baseline=strict_no_baseline,
            baseline_notes=baseline_notes,
        )
    )

    # Check 7: Mermaid fences
    findings.extend(check_mermaid_fences(text, rel_path))

    return findings


def check_book_markdown(
    loaded: LoadedBook,
    repo_root: Path,
    valid_pages_paths: set[str],
    *,
    anchor_cache: dict[Path, set[str]],
    strict_no_baseline: bool = False,
    baseline_notes: list[ValidationFinding] | None = None,
) -> list[ValidationFinding]:
    """Run Checks 3..7 across a LoadedBook."""
    findings: list[ValidationFinding] = []
    repo_resolved = repo_root.resolve()

    # Check 3: H1 == SUMMARY alignment for every non-draft SUMMARY chapter.
    for entry in loaded.entries:
        if entry.is_draft or entry.resolved_path is None:
            continue
        try:
            chap_resolved = entry.resolved_path.resolve()
        except (OSError, RuntimeError) as exc:
            findings.append(
                ValidationFinding(
                    check="broken-symlink",
                    path=entry.rel_path or entry.resolved_path.as_posix(),
                    line=None,
                    message=f"Failed to resolve SUMMARY chapter path: {exc}",
                )
            )
            continue
        try:
            chap_rel = chap_resolved.relative_to(repo_resolved).as_posix()
        except ValueError:
            findings.append(
                ValidationFinding(
                    check="broken-symlink",
                    path=entry.rel_path or chap_resolved.as_posix(),
                    line=None,
                    message=(
                        f"SUMMARY chapter path escapes repository root "
                        f"(resolved to '{chap_resolved}')"
                    ),
                )
            )
            continue
        try:
            chap_text = chap_resolved.read_text(encoding="utf-8")
        except (OSError, UnicodeDecodeError) as exc:
            findings.append(
                ValidationFinding(
                    check="broken-symlink",
                    path=chap_rel,
                    line=None,
                    message=f"Unable to read SUMMARY chapter '{chap_rel}': {exc}",
                )
            )
            continue
        h1 = extract_first_h1(chap_text)
        if h1 != entry.title:
            allowed = UPSTREAM_H1_ALLOWLIST.get(chap_rel)
            if not strict_no_baseline and allowed == (entry.title, h1):
                if baseline_notes is not None:
                    baseline_notes.append(
                        ValidationFinding(
                            check="h1-summary-baseline",
                            path=chap_rel,
                            line=1,
                            message=(
                                f"Pre-existing upstream H1 mismatch allowed by baseline "
                                f"(SUMMARY={entry.title!r}, H1={h1!r})"
                            ),
                        )
                    )
            else:
                findings.append(
                    ValidationFinding(
                        check="h1-summary",
                        path=chap_rel,
                        line=1,
                        message=(
                            f"H1 heading does not match SUMMARY.md title "
                            f"(SUMMARY={entry.title!r} at SUMMARY.md:{entry.line}, H1={h1!r})"
                        ),
                    )
                )

    # Checks 4..7 across ALL `.md` files in the book's src directory (excluding SUMMARY.md itself
    # from H1 checks, while still checking links/tables/mermaid in every chapter & non-SUMMARY .md).
    if loaded.src_dir.is_dir():
        for md_path in sorted(loaded.src_dir.rglob("*.md")):
            if safe_same_path(md_path, loaded.summary_path):
                continue
            findings.extend(
                check_markdown_file(
                    md_path,
                    repo_root,
                    valid_pages_paths,
                    anchor_cache=anchor_cache,
                    strict_no_baseline=strict_no_baseline,
                    baseline_notes=baseline_notes,
                )
            )

    return findings
