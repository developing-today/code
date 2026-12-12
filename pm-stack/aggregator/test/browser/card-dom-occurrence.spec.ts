import { expect, test } from "@playwright/test";
import { readFileSync } from "node:fs";
import { attentionFragment } from "../../src/render.ts";
import { occurrenceHtml, session } from "../card-dom-occurrence-fixture.ts";

const ORIGIN = "http://127.0.0.1:4797";

test("vendored Datastar morph preserves repeated session cards on reorder", async ({ page }) => {
  const datastar = readFileSync(new URL("../../src/assets/datastar.js", import.meta.url), "utf8");
  const before = occurrenceHtml([session("A"), session("B")], [session("A"), session("B")]);
  const after = occurrenceHtml([session("B"), session("A")], [session("A"), session("B")]);
  await page.route(`${ORIGIN}/morph.js`, (route) => route.fulfill({ contentType: "text/javascript", body: datastar }));
  await page.route(`${ORIGIN}/patch`, (route) => route.fulfill({ contentType: "text/html", body: attentionFragment("sessions", after.sessions) }));
  await page.goto(`${ORIGIN}/api/health`);
  await page.setContent(`<script src="${ORIGIN}/morph.js"></script><div id="attn-queues">${before.queues}</div><div id="attn-sessions">${before.sessions}</div>`);
  // Directly apply the fragment through Datastar's real watcher. The plugin
  // does the actual morph with the vendored asset; no replacement mock.
  const patchHtml = await page.evaluate(async (origin) => await (await fetch(`${origin}/patch`)).text(), ORIGIN);
  await page.evaluate((html) => {
    document.dispatchEvent(new CustomEvent("datastar-fetch", {
      detail: { type: "datastar-patch-elements", el: document.body, argsRaw: { selector: "#attn-sessions", mode: "outer", elements: html } },
    }));
  }, patchHtml);
  await expect(page.locator("#attn-queues .card[id]")).toHaveCount(2);
  await expect(page.locator("#attn-sessions .card[id]")).toHaveCount(2);
  const queueIds = await page.locator("#attn-queues .card[id]").evaluateAll((els) => els.map((el) => el.id));
  const sessionIds = await page.locator("#attn-sessions .card[id]").evaluateAll((els) => els.map((el) => el.id));
  expect(queueIds[0]).not.toBe(sessionIds[0]);
  expect(new Set([...queueIds, ...sessionIds]).size).toBe(4);
  await expect(page.locator('#attn-queues input[name="objectRef"][value="session:A"]')).toHaveCount(1);
  await expect(page.locator('#attn-sessions code').filter({ hasText: "session:A" })).toHaveCount(1);
  await expect(page.locator("#attn-sessions .attention-card-header").first()).toContainText("A");
});
