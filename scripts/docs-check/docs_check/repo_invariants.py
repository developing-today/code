"""Repository-wide documentation invariants (Checks 8 and 9).

Check 8: pkgs/mcpx/README.md is either a non-empty regular file (upstream #17441 front door)
         or a valid symlink -> docs/story.md, AND pkgs/mcpx/docs/story.md exists and contains DOC-01.
Check 9: doc/agents/priority-playbook.md exists AND doc/agents/p0-p3-priority-playbook.md is absent.
"""

from __future__ import annotations

import os
from pathlib import Path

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

    return findings
