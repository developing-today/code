"""Repository-wide documentation invariants (Checks 8 and 9).

Check 8: pkgs/mcpx/README.md is a symlink -> docs/story.md whose target exists and contains DOC-01.
Check 9: doc/agents/priority-playbook.md exists AND doc/agents/p0-p3-priority-playbook.md is absent.
"""

from __future__ import annotations

import os
from pathlib import Path

from docs_check.markdown_checks import ValidationFinding


def check_repo_invariants(repo_root: Path) -> list[ValidationFinding]:
    """Enforce repository-wide symlink and single-playbook invariants."""
    findings: list[ValidationFinding] = []

    # Check 8: pkgs/mcpx/README.md symlink -> docs/story.md + DOC-01
    mcpx_readme_rel = "pkgs/mcpx/README.md"
    mcpx_readme = repo_root / mcpx_readme_rel
    if not os.path.islink(mcpx_readme):
        findings.append(
            ValidationFinding(
                check="mcpx-readme-symlink",
                path=mcpx_readme_rel,
                line=None,
                message=(
                    f"{mcpx_readme_rel} must be a symlink to 'docs/story.md' "
                    f"(found {'regular file/dir' if mcpx_readme.exists() else 'missing'})"
                ),
            )
        )
    else:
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
        resolved = mcpx_readme.resolve()
        if not resolved.is_file():
            findings.append(
                ValidationFinding(
                    check="mcpx-readme-symlink",
                    path=mcpx_readme_rel,
                    line=None,
                    message=f"{mcpx_readme_rel} symlink target does not exist on disk",
                )
            )
        else:
            content = resolved.read_text(encoding="utf-8")
            if "DOC-01" not in content:
                findings.append(
                    ValidationFinding(
                        check="mcpx-readme-symlink",
                        path=mcpx_readme_rel,
                        line=None,
                        message=(
                            f"{mcpx_readme_rel} target ({target}) must contain 'DOC-01' "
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
