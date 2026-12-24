#!/usr/bin/env python3
"""Project Area/Status inheritance planner (code#1262 slice).

Pure core of the orchestrator reconciliation rule: a pool item with a
native parent inherits Area (and is checked for Status) from its
parent epic unless it carries its own explicit Area.  The planner is
idempotent and never overwrites an explicit Area; the hourly
single-writer reconciliation pass itself stays with the umbrella --
this module only decides, from a snapshot of Project items, which
field writes that pass should make.
"""

from __future__ import annotations

from dataclasses import dataclass, replace


@dataclass(frozen=True)
class Item:
    number: int
    parent: int | None = None
    area: str | None = None
    area_explicit: bool = False
    status: str | None = None

    def __post_init__(self) -> None:
        if self.number <= 0:
            raise ValueError("item number must be positive")
        if self.parent == self.number:
            raise ValueError(f"#{self.number}: item cannot parent itself")
        if self.area_explicit and not self.area:
            raise ValueError(f"#{self.number}: explicit Area needs a value")


def _ancestors(item: Item, by_number: dict[int, Item]) -> tuple[list[Item], str | None]:
    chain: list[Item] = []
    seen = {item.number}
    current = item
    while current.parent is not None:
        parent = by_number.get(current.parent)
        if parent is None:
            return chain, f"#{item.number}: parent #{current.parent} not in snapshot"
        if parent.number in seen:
            return chain, f"#{item.number}: parent cycle at #{parent.number}"
        seen.add(parent.number)
        chain.append(parent)
        current = parent
    return chain, None


def plan(items: list[Item]) -> dict:
    """Return the field writes one reconciliation run should make."""
    by_number: dict[int, Item] = {}
    for item in items:
        if item.number in by_number:
            raise ValueError(f"duplicate item #{item.number}")
        by_number[item.number] = item

    changes: list[dict] = []
    warnings: list[str] = []
    for item in sorted(items, key=lambda i: i.number):
        if item.parent is None:
            continue
        chain, problem = _ancestors(item, by_number)
        if problem:
            warnings.append(problem)
            continue
        inherited_area = next((a.area for a in chain if a.area), None)
        if inherited_area and not item.area_explicit and item.area != inherited_area:
            changes.append(
                {
                    "number": item.number,
                    "field": "area",
                    "from": item.area,
                    "to": inherited_area,
                    "source": next(a.number for a in chain if a.area),
                }
            )
        if item.status is None:
            inherited_status = next((a.status for a in chain if a.status), None)
            if inherited_status:
                changes.append(
                    {
                        "number": item.number,
                        "field": "status",
                        "from": None,
                        "to": inherited_status,
                        "source": next(a.number for a in chain if a.status),
                    }
                )
            else:
                warnings.append(f"#{item.number}: Status missing on item and ancestors")
    return {"changes": changes, "warnings": warnings}


def apply_changes(items: list[Item], changes: list[dict]) -> list[Item]:
    """Apply planned writes; a second plan over the result is empty."""
    by_number = {item.number: item for item in items}
    for change in changes:
        item = by_number[change["number"]]
        if change["field"] == "area":
            if item.area_explicit:
                raise ValueError(f"#{item.number}: refusing to clobber explicit Area")
            by_number[item.number] = replace(item, area=change["to"])
        elif change["field"] == "status":
            by_number[item.number] = replace(item, status=change["to"])
        else:
            raise ValueError(f"unknown field {change['field']!r}")
    return [by_number[n] for n in sorted(by_number)]


def _self_check() -> None:
    items = [
        Item(1080, area="lab-cluster", area_explicit=True, status="Todo"),
        Item(1094, parent=1080),
        Item(1095, parent=1080, area="docs", area_explicit=True, status="Done"),
    ]
    result = plan(items)
    assert [c["number"] for c in result["changes"]] == [1094, 1094], result
    assert plan(apply_changes(items, result["changes"]))["changes"] == []
    print("project_area_inherit self-check ok")


if __name__ == "__main__":
    _self_check()
