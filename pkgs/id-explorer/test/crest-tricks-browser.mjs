import assert from "node:assert/strict";

// Oracle: Roc records and the legal commands in its view survive auto-resume.
export async function checkCrestTricks(page, base) {
  const button = name => page.locator("#keys").getByRole("button", {name, exact:true});
  const records = async () => JSON.parse(await page.textContent("#records"));
  const ready = () => page.waitForSelector("body[data-state=ready]");
  const surface = page.locator("#surface");
  for (const width of [360, 1280]) {
    await page.setViewportSize({width, height:820});
    await page.goto(base + "?app=crest-tricks&seed=" + width);
    await ready();
    assert.ok(await button("Next").isDisabled());
    assert.ok(await page.locator("#keys button").evaluateAll(nodes => nodes.every(n => {
      const r = n.getBoundingClientRect();
      return r.height >= 44 && r.left >= 0 && r.right <= innerWidth && n.scrollWidth <= n.clientWidth;
    })));
    await button("Right").tap();
    await button("Play").tap();
    const played = await records();
    assert.equal(played.turn, 1);
    if (width === 360) await button("Help").tap();
    else await surface.press("?");
    assert.match(await surface.textContent(), /A\/D move, X play/);
    await page.reload();
    await ready();
    assert.deepEqual(await records(), played);
    await surface.press("n");
    assert.deepEqual(await records(), played);
    page.once("dialog", dialog => dialog.dismiss());
    await button("Concede").tap();
    assert.deepEqual(await records(), played);
    page.once("dialog", dialog => dialog.accept());
    if (width === 360) await button("Concede").tap();
    else await surface.press("c");
    assert.equal((await records()).app_result.outcome, "lost");
    await page.reload();
    await ready();
    assert.equal((await records()).debt, 10);
    assert.ok(await button("Concede").isDisabled());
    assert.ok(await button("Play").isDisabled());
    assert.ok(await button("Help").isEnabled());
    await button("Next").tap();
    assert.equal((await records()).app_result.outcome, "in_progress");
    assert.ok(await button("Next").isDisabled());
  }
}
