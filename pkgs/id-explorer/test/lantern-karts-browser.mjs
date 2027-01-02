// Run with a fresh staged player page, once with a mouse and once with touch.
import assert from "node:assert/strict";

export async function checkLanternKarts(page, base, touch) {
  const press = selector => touch ? page.tap(selector) : page.click(selector);
  const key = name => press(`#keys [data-key="${name}"]`);
  const view = () => page.textContent("#surface");
  const ready = () => page.waitForSelector("body[data-state=ready]");
  await page.goto(base + "?app=lantern-karts");
  await ready();
  assert.match(await view(), /^LANTERN KARTS C1 .*\nGOAL:/);
  await key("circuit");
  await key("rival");
  assert.match(await view(), /C2 Harbor Switch .*Drafter/);
  await key("hint");
  assert.match(await view(), /hint debt 1\/9/);
  await key("help");
  assert.equal(await page.innerText("#keys"), "Close help\nReset");
  const legend = await page.innerText("#surface");
  assert.match(legend, /Circuit 2\/3: Harbor Switch \| Rival: Drafter\nGOAL: /);
  assert.match(legend, /\nSCORE: /);
  assert.equal(await page.locator("#surface .plain-pre [class^=midway-]:not(.midway-title)").count(), 0);
  if (touch) await key("help");
  else await page.keyboard.press("Escape");
  await key("w");
  await page.waitForFunction(() => document.querySelector("#surface").textContent.includes("2/72"));
  await press("#pause");
  const frozen = await view();
  assert.match(frozen, /2\/72/);
  assert.doesNotMatch(await page.innerText("#keys"), /Change circuit/);
  await page.waitForTimeout(650);
  assert.equal(await view(), frozen);
  await page.reload();
  await ready();
  assert.equal(await view(), frozen);
  assert.equal(await page.innerText("#pause"), "Resume");
  await press("#pause");
  await page.waitForFunction(old => document.querySelector("#surface").textContent !== old, frozen);
  await key("help");
  const help = await view();
  page.once("dialog", dialog => dialog.dismiss());
  await key("quit");
  assert.equal(await view(), help);
  page.once("dialog", dialog => dialog.accept());
  await key("quit");
  assert.match(await view(), /GRADE: F/);
  await key("next");
  assert.match(await view(), /C3 Citadel Night/);
}
