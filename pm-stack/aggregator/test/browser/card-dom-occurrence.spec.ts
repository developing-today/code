import { expect, test } from "@playwright/test";
import { readFileSync } from "node:fs";
import { attentionFragment } from "../../src/render.ts";
import { occurrenceHtml, session } from "../card-dom-occurrence-fixture.ts";

const ORIGIN = "http://127.0.0.1:4797";

test("vendored Datastar morph preserves repeated session cards on reorder", async ({ page }) => {
  // Oracle: both copies stay in their original sections; semantic IDs stay
  // with their objects while the sessions section reverses its sorted order.
  const datastar = readFileSync(new URL("../../src/assets/datastar.js", import.meta.url), "utf8");
  const before = occurrenceHtml([session("A"), session("B")], [session("A"), session("B")]);
  const after = occurrenceHtml([session("B"), session("A")], [session("A"), session("B")]);
  await page.route(`${ORIGIN}/morph.js`, (route) => route.fulfill({ contentType: "text/javascript", body: datastar }));
  await page.route(`${ORIGIN}/patch`, (route) =>
    route.fulfill({ contentType: "text/html", body: attentionFragment("sessions", after.sessions) }),
  );
  await page.goto(`${ORIGIN}/api/health`);
  await page.setContent(`<div id="attn-queues">${before.queues}</div><div id="attn-sessions">${before.sessions}</div>`);
  await page.evaluate(() => {
    document.addEventListener("datastar-ready", () => (document.documentElement.dataset.morphReady = "true"), {
      once: true,
    });
  });
  // The vendored file is an ES module (it has exports). Await execution as
  // well as its ready event before delivering a patch to the real watcher.
  await page.addScriptTag({ url: `${ORIGIN}/morph.js`, type: "module" });
  await expect(page.locator("html")).toHaveAttribute("data-morph-ready", "true");
  const queueCards = page.locator("#attn-queues > .card[id]");
  const sessionCards = page.locator("#attn-sessions > .card[id]");
  const initialQueueIds = await queueCards.evaluateAll((els) => els.map((el) => el.id));
  const initialSessionIds = await sessionCards.evaluateAll((els) => els.map((el) => el.id));
  expect(initialQueueIds).toHaveLength(2);
  expect(initialSessionIds).toHaveLength(2);

  const patchHtml = await page.evaluate(async (origin) => await (await fetch(`${origin}/patch`)).text(), ORIGIN);
  await page.evaluate((html) => {
    document.dispatchEvent(
      new CustomEvent("datastar-fetch", {
        detail: {
          type: "datastar-patch-elements",
          el: document.body,
          argsRaw: { selector: "#attn-sessions", mode: "outer", elements: html },
        },
      }),
    );
  }, patchHtml);
  await expect(queueCards).toHaveCount(2);
  await expect(sessionCards).toHaveCount(2);
  const queueIds = await queueCards.evaluateAll((els) => els.map((el) => el.id));
  const sessionIds = await sessionCards.evaluateAll((els) => els.map((el) => el.id));
  expect(queueIds).toEqual(initialQueueIds);
  expect(sessionIds).toEqual([...initialSessionIds].reverse());
  expect(new Set([...queueIds, ...sessionIds]).size).toBe(4);
  await expect(page.locator("#drew")).toHaveText(`Needs User (${queueIds.length})`);
  await expect(page.locator("#sessions")).toHaveText(`All sessions (${sessionIds.length})`);
  await expect(page.locator("#attn-sessions .attention-card-header").first()).toContainText("B");

  for (const cards of [queueCards, sessionCards]) {
    for (const name of ["A", "B"]) {
      const card = cards.filter({ has: page.locator(`.attention-card-header a[href="/sessions?id=${name}#${name}"]`) });
      await expect(card).toHaveCount(1);
      await expect(card.locator(".carddetail code").filter({ hasText: new RegExp(`^session:${name}$`) })).toHaveCount(
        1,
      );
      const actionRefs = await card
        .locator("form.aform[data-object]")
        .evaluateAll((forms) => forms.map((form) => form.getAttribute("data-object")));
      expect(actionRefs.length).toBeGreaterThan(0);
      expect(actionRefs.every((ref) => ref === `session:${name}`)).toBe(true);
      await expect(card.locator("form.cform")).toHaveAttribute("data-object", `session:${name}`);
    }
  }
});
