import assert from "node:assert/strict";

export async function checkOrchard(page, base) {
  const button = key => page.locator(`#keys [data-key="${key}"]`);
  const tap = key => button(key).tap();
  const check = async (keys, pattern) => {
    await page.waitForSelector("body[data-state=ready]");
    const view = await page.textContent("#surface");
    assert.match(view, pattern);
    assert.doesNotMatch(view, /ERROR: no player id/);
    const visible = page.locator("#keys button:visible");
    assert.deepEqual(await visible.evaluateAll(nodes => nodes.map(n => n.dataset.key)), keys.split(" "));
    assert.ok(await visible.evaluateAll(nodes => nodes.every(n => {
      const r = n.getBoundingClientRect();
      return r.height >= 44 && r.left >= 0 && r.right <= innerWidth && n.scrollWidth <= n.clientWidth;
    })));
    if (keys.includes("x")) {
      assert.equal(await button("x").textContent(), view.includes("x down-right") ? "Place ↘" : "Place →");
      assert.equal(await button("z").textContent(), view.includes("z down-left") ? "Place ↙" : "Place ↓");
    }
  };
  const moves = "a w s d x z";
  const active = moves + " h concede reset";
  for (const width of [360, 390, 1280]) {
    await page.setViewportSize({width, height:820});
    await page.goto(base + "?app=glass-orchard");
    await check(moves + " p cpu h", /Hotseat/);
    await page.keyboard.press("ArrowRight");
    await check(moves + " p cpu h", /cell 1 /);
    await page.keyboard.press("x");
    await check(active, /B turn 2/);
    await tap("h");
    await check(active, /grade bar \+2[\s\S]*hints 1/);
    await page.reload();
    await check(active, /B turn 2\/12  grade bar \+2[\s\S]*hints 1/);
    await tap("concede");
    await check("next reset", /wins by concede/);
    await tap("reset");
    await tap("p");
    await check("a w s d p cpu h reset", /Waiting/i);
    await tap("cpu");
    await check(moves + " h reset", /vs CPU B/);
    await tap("x");
    await check(active, /A turn 3/);
    await tap("concede");
    await tap("next");
    await check(moves + " h reset", /Rematch/);
    await tap("reset");
  }
}
