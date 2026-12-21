"""Repository-wide documentation invariants (Checks 8, 9 and 10).

Check 8: pkgs/mcpx/README.md is either a non-empty regular file (upstream #17441 front door)
         or a valid symlink -> docs/story.md, AND pkgs/mcpx/docs/story.md exists and contains DOC-01.
Check 9: doc/agents/priority-playbook.md exists AND doc/agents/p0-p3-priority-playbook.md is absent.
Check 10: doc/agents/atlas-search.md holds the canonical atlas-search section (#9101 design
         section 2), the fleet-operations skill carries a copy, and every in-repo copy is
         byte-identical to the canonical text at the same revision.
"""

from __future__ import annotations

import os
from pathlib import Path
import re

from docs_check.markdown_checks import ValidationFinding


def check_repo_invariants(repo_root: Path) -> list[ValidationFinding]:
    """Enforce repository-wide mcpx README/DOC-01 and single-playbook invariants."""
    findings: list[ValidationFinding] = []

    # Check 8: pkgs/mcpx/README.md (regular non-empty file per #17441 OR symlink -> docs/story.md)
    # plus DOC-01 operator/contributor contract in pkgs/mcpx/docs/story.md.
    mcpx_readme_rel = "pkgs/mcpx/README.md"
    mcpx_story_rel = "pkgs/mcpx/docs/story.md"
    mcpx_readme = repo_root / mcpx_readme_rel
    mcpx_story = repo_root / mcpx_story_rel

    if os.path.islink(mcpx_readme):
        target = os.readlink(mcpx_readme)
        if target != "docs/story.md":
            findings.append(
                ValidationFinding(
                    check="mcpx-readme-symlink",
                    path=mcpx_readme_rel,
                    line=None,
                    message=(
                        f"{mcpx_readme_rel} symlink target must be 'docs/story.md', "
                        f"got {target!r}"
                    ),
                )
            )
        try:
            resolved = mcpx_readme.resolve()
        except (OSError, RuntimeError) as exc:
            findings.append(
                ValidationFinding(
                    check="mcpx-readme-symlink",
                    path=mcpx_readme_rel,
                    line=None,
                    message=f"{mcpx_readme_rel} symlink could not be resolved: {exc}",
                )
            )
        else:
            if not resolved.is_file():
                findings.append(
                    ValidationFinding(
                        check="mcpx-readme-symlink",
                        path=mcpx_readme_rel,
                        line=None,
                        message=f"{mcpx_readme_rel} symlink target does not exist on disk",
                    )
                )
    elif mcpx_readme.is_file():
        try:
            readme_text = mcpx_readme.read_text(encoding="utf-8")
        except (OSError, UnicodeDecodeError) as exc:
            findings.append(
                ValidationFinding(
                    check="mcpx-readme-symlink",
                    path=mcpx_readme_rel,
                    line=None,
                    message=f"{mcpx_readme_rel} could not be read: {exc}",
                )
            )
        else:
            if not readme_text.strip():
                findings.append(
                    ValidationFinding(
                        check="mcpx-readme-symlink",
                        path=mcpx_readme_rel,
                        line=None,
                        message=f"{mcpx_readme_rel} must not be empty",
                    )
                )
    else:
        findings.append(
            ValidationFinding(
                check="mcpx-readme-symlink",
                path=mcpx_readme_rel,
                line=None,
                message=(
                    f"{mcpx_readme_rel} must be a non-empty regular file or symlink to "
                    f"'docs/story.md' (found {'directory' if mcpx_readme.exists() else 'missing'})"
                ),
            )
        )

    if not mcpx_story.is_file():
        findings.append(
            ValidationFinding(
                check="mcpx-readme-symlink",
                path=mcpx_story_rel,
                line=None,
                message=f"{mcpx_story_rel} is missing (required for DOC-01 contract)",
            )
        )
    else:
        try:
            story_content = mcpx_story.read_text(encoding="utf-8")
        except (OSError, UnicodeDecodeError) as exc:
            findings.append(
                ValidationFinding(
                    check="mcpx-readme-symlink",
                    path=mcpx_story_rel,
                    line=None,
                    message=f"{mcpx_story_rel} could not be read: {exc}",
                )
            )
        else:
            if "DOC-01" not in story_content:
                findings.append(
                    ValidationFinding(
                        check="mcpx-readme-symlink",
                        path=mcpx_story_rel,
                        line=None,
                        message=(
                            f"{mcpx_story_rel} must contain 'DOC-01' "
                            "operator/contributor contract"
                        ),
                    )
                )

    # Check 9: Single canonical doc/agents/priority-playbook.md (no duplicate p0-p3-priority-playbook.md)
    canonical_rel = "doc/agents/priority-playbook.md"
    duplicate_rel = "doc/agents/p0-p3-priority-playbook.md"
    canonical_path = repo_root / canonical_rel
    duplicate_path = repo_root / duplicate_rel

    if not canonical_path.is_file():
        findings.append(
            ValidationFinding(
                check="single-priority-playbook",
                path=canonical_rel,
                line=None,
                message=f"Canonical priority playbook missing: {canonical_rel}",
            )
        )

    if duplicate_path.exists() or os.path.islink(duplicate_path):
        findings.append(
            ValidationFinding(
                check="single-priority-playbook",
                path=duplicate_rel,
                line=None,
                message=(
                    f"Duplicate priority playbook must not exist: {duplicate_rel} "
                    f"(use {canonical_rel} exclusively)"
                ),
            )
        )

    findings.extend(_check_atlas_search_section(repo_root))

    return findings


ATLAS_SEARCH_CANONICAL_REL = "doc/agents/atlas-search.md"
ATLAS_SEARCH_SKILL_REL = ".agents/skills/fleet-operations/SKILL.md"
_ATLAS_OPEN_RE = re.compile(r"^<!-- atlas-search-section r(\d+) -->$", re.MULTILINE)
_ATLAS_CLOSE_RE = re.compile(r"^<!-- /atlas-search-section -->$", re.MULTILINE)
_ATLAS_MARKER_PREFIX = "<!-- atlas-search-section r"


def _atlas_sections(text: str) -> list[tuple[int, str]]:
    """Every complete atlas-search section in a file, as
    (revision, verbatim span) pairs. A marker counts only when it
    is a whole line: documents ABOUT the section (the #9101 design
    note) mention both markers in prose — the opening shown in a
    fence in section 2, the closing named in backticks in the
    copy rules — and a mention is not a copy. Each closing marker
    pairs with the NEAREST preceding opening marker, so a fenced
    example opening does not pair with the real section's close
    either."""
    sections: list[tuple[int, str]] = []
    openings = [
        (m.start(), int(m.group(1)), m.end()) for m in _ATLAS_OPEN_RE.finditer(text)
    ]
    pos = 0
    while True:
        close_match = _ATLAS_CLOSE_RE.search(text, pos)
        if close_match is None:
            return sections
        close = close_match.start()
        close_end = close_match.end()
        preceding = [o for o in openings if o[0] < close]
        if preceding:
            start, rev, _ = preceding[-1]
            sections.append((rev, text[start:close_end]))
        pos = close_end


def _atlas_section(text: str) -> tuple[int, str] | None:
    """The (revision, verbatim span) of a file's atlas-search
    section, when it carries exactly the one canonical shape."""
    sections = _atlas_sections(text)
    return sections[0] if sections else None


def _check_atlas_search_section(repo_root: Path) -> list[ValidationFinding]:
    """Check 10: one canonical atlas-search section, verbatim copies only.

    The canonical text lives in doc/agents/atlas-search.md (#9101 design
    section 2, slice I2 #18938). Every in-repo copy between the
    `atlas-search-section rN` markers must be byte-identical to the
    canonical span at the same revision; an older revision is stale and
    a differing span is drift. The fleet-operations skill is a named
    in-repo surface (design section 4) and must carry a copy.
    """
    findings: list[ValidationFinding] = []
    canonical_path = repo_root / ATLAS_SEARCH_CANONICAL_REL
    canonical: tuple[int, str] | None = None
    if not canonical_path.is_file():
        findings.append(
            ValidationFinding(
                check="atlas-search-section",
                path=ATLAS_SEARCH_CANONICAL_REL,
                line=None,
                message=(
                    f"Canonical atlas-search section missing: {ATLAS_SEARCH_CANONICAL_REL}"
                ),
            )
        )
    else:
        try:
            canonical_text = canonical_path.read_text(encoding="utf-8")
        except (OSError, UnicodeDecodeError) as exc:
            findings.append(
                ValidationFinding(
                    check="atlas-search-section",
                    path=ATLAS_SEARCH_CANONICAL_REL,
                    line=None,
                    message=f"{ATLAS_SEARCH_CANONICAL_REL} could not be read: {exc}",
                )
            )
        else:
            canonical = _atlas_section(canonical_text)
            if canonical is None:
                findings.append(
                    ValidationFinding(
                        check="atlas-search-section",
                        path=ATLAS_SEARCH_CANONICAL_REL,
                        line=None,
                        message=(
                            f"{ATLAS_SEARCH_CANONICAL_REL} carries no complete "
                            "atlas-search-section between its markers"
                        ),
                    )
                )
    if canonical is None:
        return findings
    canonical_rev, canonical_span = canonical

    skill_seen = False
    for dirpath, dirnames, filenames in os.walk(repo_root):
        dirnames[:] = [d for d in dirnames if d != ".git"]
        for filename in filenames:
            if not filename.endswith(".md"):
                continue
            path = Path(dirpath) / filename
            rel = path.relative_to(repo_root).as_posix()
            if rel == ATLAS_SEARCH_CANONICAL_REL:
                continue
            try:
                text = path.read_text(encoding="utf-8")
            except (OSError, UnicodeDecodeError):
                continue
            if _ATLAS_MARKER_PREFIX not in text:
                continue
            if rel == ATLAS_SEARCH_SKILL_REL:
                skill_seen = True
            found = _atlas_sections(text)
            if not found:
                findings.append(
                    ValidationFinding(
                        check="atlas-search-section",
                        path=rel,
                        line=None,
                        message=(
                            f"{rel} opens an atlas-search-section marker but never "
                            "closes it with <!-- /atlas-search-section -->"
                        ),
                    )
                )
                continue
            for rev, span in found:
                if rev != canonical_rev:
                    findings.append(
                        ValidationFinding(
                            check="atlas-search-section",
                            path=rel,
                            line=None,
                            message=(
                                f"{rel} carries atlas-search-section r{rev}, older or newer "
                                f"than the canonical r{canonical_rev} in "
                                f"{ATLAS_SEARCH_CANONICAL_REL}: re-copy the canonical text"
                            ),
                        )
                    )
                elif span != canonical_span:
                    findings.append(
                        ValidationFinding(
                            check="atlas-search-section",
                            path=rel,
                            line=None,
                            message=(
                                f"{rel} atlas-search-section differs from the canonical "
                                f"text in {ATLAS_SEARCH_CANONICAL_REL}: copies are verbatim"
                            ),
                        )
                    )

    if not skill_seen:
        findings.append(
            ValidationFinding(
                check="atlas-search-section",
                path=ATLAS_SEARCH_SKILL_REL,
                line=None,
                message=(
                    f"{ATLAS_SEARCH_SKILL_REL} carries no atlas-search-section copy "
                    f"(canonical: {ATLAS_SEARCH_CANONICAL_REL})"
                ),
            )
        )

    return findings
