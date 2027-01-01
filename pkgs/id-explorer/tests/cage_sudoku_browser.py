"""Run with Python Playwright and a staged player URL, e.g. http://localhost:8000/player/."""

import os
import sys
from pathlib import Path

from playwright.sync_api import expect, sync_playwright


def check(page, url):
    page.goto(url + "?app=cage-sudoku", wait_until="domcontentloaded")
    button = lambda name: page.get_by_role("button", name=name, exact=True)
    button("Puzzle 4").click(timeout=60000)
    cells = page.locator('button[aria-label^="Row "]')
    expect(cells).to_have_count(81)
    # Oracle: only the guest's public clues, coordinates and current input.
    record = page.locator("#records").evaluate("e => JSON.parse(e.textContent)")
    ops = {
        "+": "sum",
        "-": "difference",
        "*": "product",
        "/": "quotient",
        "=": "fixed value",
    }
    labels = {}
    for cage in record["cages"]:
        goal = cage["goal"]
        members = ", ".join(
            f"row {i // 9 + 1} column {i % 9 + 1}" for i in cage["cells"]
        )
        for i in cage["cells"]:
            labels[i] = f"Cage {ops[goal[-1]]} {goal[:-1]}: {members}"
    assert labels[1] == labels[2] == "Cage sum 9: row 1 column 2, row 1 column 3"
    assert labels[3] != labels[2]
    for i in range(81):
        value = record["cells"][i]
        status = "empty" if value == "0" else value
        expect(cells.nth(i)).to_have_accessible_name(
            f"Row {i // 9 + 1}, column {i % 9 + 1}: {status}. {labels[i]}"
        )
    expect(cells.nth(1).locator("small")).to_have_text("9+")
    expect(cells.nth(2).locator("small")).to_have_count(0)
    cell = cells.nth(3)
    cell.press("Enter")
    expect(cell).to_have_attribute("aria-pressed", "true")
    button("1").press("Enter")
    filled = f"Row 1, column 4: 1. {labels[3]}"
    expect(cell).to_have_accessible_name(filled)
    page.reload(wait_until="domcontentloaded")
    expect(cell).to_have_accessible_name(filled, timeout=60000)
    button("Undo").click()
    expect(cell).to_have_accessible_name(f"Row 1, column 4: empty. {labels[3]}")
    cell.click()
    button("Notes").click()
    button("2").click()
    expect(cell).to_have_accessible_name(f"Row 1, column 4: notes 2. {labels[3]}")


if __name__ == "__main__":
    with sync_playwright() as p:
        browser = p.chromium.launch(executable_path=os.getenv("CHROMIUM"))
        for width in (360, 390, 1280):
            page = browser.new_page(viewport={"width": width, "height": 844})
            if "--stage-presenter" in sys.argv:
                source = (
                    Path(__file__).resolve().parents[1] / "player/touch/puzzles.mjs"
                )
                page.route(
                    "**/touch/puzzles.mjs*",
                    lambda r: r.fulfill(path=source, content_type="text/javascript"),
                )
            check(page, sys.argv[1])
            print(f"PASS Cage Sudoku {width}px", flush=True)
            page.close()
        browser.close()
