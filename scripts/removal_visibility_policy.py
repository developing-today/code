#!/usr/bin/env python3
"""IDEA-0285 (#22342): content on removal stays visible by default.

Content concurrent with a member removal is kept visible; hiding it
requires an explicit flag, separate from membership voidness. A void
membership alone never hides content.
"""

from __future__ import annotations

HIDE_FLAG = "hide_content_on_removal"


def content_visible(*, membership_void: bool, removal: dict | None) -> bool:
    """Decide visibility of content concurrent with a removal.

    removal: the removal record, or None if no removal applies.
    Only an explicit true hide flag on the removal hides content;
    membership voidness by itself does not.
    """
    if removal is None:
        return True
    flag = removal.get(HIDE_FLAG, False)
    if flag is True:
        return False
    # Explicit False, absent, or any non-true value: keep visible.
    # (Fail-open toward visibility is the stated default.)
    return True


def validate_removal(removal: dict) -> list[str]:
    errors = []
    if HIDE_FLAG in removal and not isinstance(removal[HIDE_FLAG], bool):
        errors.append(f"{HIDE_FLAG} must be a bool when present")
    if removal.get("hide_reason") and removal.get(HIDE_FLAG) is not True:
        errors.append(
            "hide_reason recorded but hide flag not set: "
            "hiding requires the explicit flag"
        )
    return errors


def audit(items: list[dict]) -> dict:
    """items: {id, membership_void, removal} -> visibility summary."""
    hidden, visible = [], []
    for item in items:
        target = (
            visible
            if content_visible(
                membership_void=bool(item.get("membership_void")),
                removal=item.get("removal"),
            )
            else hidden
        )
        target.append(item["id"])
    return {"visible": visible, "hidden": hidden}


def _self_check() -> None:
    assert content_visible(membership_void=True, removal=None)
    assert content_visible(membership_void=True, removal={})
    assert content_visible(membership_void=True, removal={HIDE_FLAG: False})
    assert not content_visible(membership_void=False, removal={HIDE_FLAG: True})
    assert validate_removal({HIDE_FLAG: "yes"})
    assert validate_removal({HIDE_FLAG: True, "hide_reason": "spam"}) == []


if __name__ == "__main__":
    _self_check()
    print("removal_visibility_policy: ok")
