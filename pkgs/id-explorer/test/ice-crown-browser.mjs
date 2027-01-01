import assert from "node:assert/strict";

export async function checkIceCrown(page, base) {
  const records = async () => JSON.parse(await page.textContent("#records"));
  const ready = () => page.waitForSelector("body[data-state=ready]");
  const keys = page.locator("#keys button:visible");
  for (const width of [360, 1280]) {
    await page.setViewportSize({width, height:820});
    await page.goto(base+"?app=ice-crown&seed="+width);
    await ready();
    const press = name => page.locator("#keys").getByRole("button", {name, exact:true})[width === 360 ? "tap" : "click"]();
    assert.deepEqual(await keys.allTextContents(), ["Previous","Next","Play","Players","Level","Hint −8","Auto −8","Reset"]);
    assert.ok(await keys.evaluateAll(nodes => nodes.every(n => n.offsetHeight >= 44 && n.scrollWidth <= n.clientWidth)));
    await press("Next");
    // Capture the transient CPU pad before the automatic timer can fire on slow runners.
    const cpu = await page.evaluate(manual => {
      document.querySelector('#keys [data-key="x"]').click();
      const labels = Array.from(document.querySelectorAll("#keys button:not([hidden])"), b => b.textContent);
      if (manual) document.querySelector('#keys [data-key="c"]').click();
      return labels;
    }, width === 360);
    assert.deepEqual(cpu, ["CPU","Undo −5","Reset −10"]);
    await page.waitForSelector('#keys [data-key="h"]:visible');
    const round = await records();
    assert.equal(round.turns, 4);
    assert.deepEqual([round.p1,round.p2,round.p3,round.p4], [5,5,2,5]);
    await page.reload();
    await ready();
    assert.deepEqual(await records(), round);
    await press("Undo −5");
    assert.equal((await records()).turns, 0);
    if (width === 360) await press("Hint −8");
    else await page.locator("#surface").press("h");
    assert.equal((await records()).assists, 1);
    await press("Auto −8");
    assert.equal((await records()).assists, 2);
    await press("Undo −5");
    assert.equal((await records()).undos, 2);
    assert.equal((await records()).assists, 2);
  }
}
