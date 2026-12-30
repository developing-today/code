// Oracle: the opening board selects +6, the best pair pays +12 and each
// human has three hints at two points each. Use a fresh context per width.
import assert from "node:assert/strict";

export async function checkDominoDocks(page, base, width) {
  await page.setViewportSize({width,height:820});
  const writes = [];
  page.on("request", request => {
    if (!["GET","HEAD","OPTIONS"].includes(request.method())) writes.push(request.url());
  });
  await page.clock.setFixedTime(new Date(1800000000000)); // seed % 100 = 0
  await page.goto(base+"?app=domino-docks");
  const hint = page.getByRole("button",{name:/^Hint, costs 2 points/});
  const key = k => page.locator(`#keys [data-key="${k}"]`);
  const board = () => page.locator("#surface").textContent();
  const records = async () => JSON.parse(await page.locator("#records").textContent());
  const allowance = async (left, seat="A") => {
    await page.locator('body[data-state="ready"]').waitFor();
    await hint.waitFor();
    assert.equal(await hint.getAttribute("aria-label"),`Hint, costs 2 points, ${left} left for ${seat}`);
    assert.equal(await hint.isEnabled(),left>0);
    assert.ok(await hint.evaluate(el => document.documentElement.scrollWidth<=innerWidth &&
      el.scrollWidth<=el.clientWidth+1 && el.getBoundingClientRect().right<=innerWidth));
  };
  await allowance(3);
  assert.match(await board(),/Cargo \+6 selected/);
  if (width>=1000) await hint.press("Enter");
  else await hint.tap();
  await allowance(2);
  assert.match(await board(),/Cargo \+12 selected/);
  assert.equal((await records()).p1,-2);
  await key("x").click();
  await page.waitForFunction(()=>JSON.parse(document.querySelector("#records").textContent).turns===4);
  for (const reload of [false,true]) {
    if (reload) await page.reload();
    await allowance(2);
    const {p1,p2,p3,p4,hints,owed} = await records();
    assert.deepEqual([p1,p2,p3,p4,hints,owed],[10,14,16,18,1,2]);
  }
  await hint.click();
  await hint.click();
  await allowance(0);
  assert.equal((await records()).p1,6);
  await page.goto(base+"?app=domino-docks&seed=1");
  await allowance(3);
  await key("u").click();
  await hint.click();
  await allowance(2);
  await key("x").click();
  await allowance(3,"B");
  await hint.click();
  await allowance(2,"B");
  assert.equal((await records()).p2,0);
  assert.deepEqual(writes,[]);
}

// Run against a staged /try/player/ URL in fresh, guest-only contexts.
if (import.meta.main) {
  const {chromium} = await import("playwright-core");
  const browser = await chromium.launch({executablePath:process.env.CHROME_BIN});
  try {
    for (const width of [1280,360,390]) {
      const page = await browser.newPage({hasTouch:width<1000,serviceWorkers:"block"});
      await page.route("**/*",route=>route.request().method()==="GET" ? route.continue() : route.abort());
      await checkDominoDocks(page,process.argv[2],width);
      await page.close();
      console.log("Domino Docks OK",width);
    }
  } finally {
    await browser.close();
  }
}
