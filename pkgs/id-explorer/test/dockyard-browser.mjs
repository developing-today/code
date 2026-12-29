// Oracle: the real guest advertises distinct moored, solo and two-tug actions.
// Pass a fresh touch-enabled page with the staged player routed at base.
import assert from "node:assert/strict";

export async function checkDockyard(page, base) {
  const button = key => page.locator(`#keys [data-key="${key}"]`);
  const check = async (row, keys) => {
    await page.waitForSelector("body[data-state=ready]");
    assert.ok((await page.textContent("#surface")).includes("Buttons: " + row));
    const visible = page.locator("#keys button:visible");
    assert.deepEqual(await visible.evaluateAll(nodes => nodes.map(n => n.dataset.key)), [...keys, "reset"]);
    assert.ok(await visible.evaluateAll(nodes => nodes.every(n => {
      const r = n.getBoundingClientRect();
      return r.height >= 44 && r.left >= 0 && r.right <= innerWidth;
    })));
  };
  const moored = () => check("[solo] [launch]", ["solo", "launch"]);
  for (const width of [360, 390, 1280]) {
    await page.setViewportSize({width, height:820});
    await page.goto(base + "?app=dockyard-dash");
    await moored();
    await button("solo").tap();
    await check("[left]", "awsdx");
    await page.reload();
    await check("[left]", "awsdx");
    await button("reset").tap();
    await moored();
    await button("launch").press("Enter");
    await check("[a-left]", "awsdxjiklm");
    await button("reset").tap();
    await page.fill("#command", "solo");
    await page.press("#command", "Enter");
    await check("[left]", "awsdx");
    await button("reset").tap();
    await moored();
  }
}
