import { expect, test } from "@playwright/test";

test("signed plain counter keeps browser text and records in sync", async ({ page }) => {
  await page.goto("/world");
  const view = page.locator("[data-world-view]");
  const status = page.locator("[data-world-status]");
  const log = page.locator("[data-world-log]");
  const input = page.locator("[data-world-input]");
  const submit = page.locator("[data-world-input-form] button[type='submit']");
  const records = page.locator("[data-world-records]");
  const refresh = page.locator("[data-world-records-refresh]");
  const readCount = async () => JSON.parse((await records.innerText()) || "{}").count;

  // Observe only final records pages from the actual guest socket. Never
  // touch the outgoing capability or inject a protocol response.
  const replies: { sequence: number; count: number }[] = [];
  let guestSocketObserved = false;
  page.on("websocket", (socket) => {
    if (guestSocketObserved || new URL(socket.url()).pathname !== "/ws/world") return;
    guestSocketObserved = true;
    socket.on("framereceived", ({ payload }) => {
      if (typeof payload !== "string") return;
      const frame = JSON.parse(payload);
      if (
        frame.type === "records" &&
        frame.next_after == null &&
        typeof frame.sequence === "number" &&
        typeof frame.records?.count === "number"
      ) {
        replies.push({ sequence: frame.sequence, count: frame.records.count });
      }
    });
  });

  await expect(view).toContainText("Waiting for a world view");
  await page.locator("[data-world-name]").fill("plain-counter-guest");
  await page.locator("[data-world-admin]").fill("signed-world-e2e-local-only");
  await page.locator("[data-world-invite]").click();
  await expect(page.locator("[data-world-capability]")).not.toHaveValue("", { timeout: 15_000 });
  await page.locator("[data-world-join]").click();
  await expect(status).toHaveText("Review the verified release before connecting", { timeout: 15_000 });
  await expect(page.locator("[data-world-release-summary]")).toContainText("Verified release");
  await expect(view).toContainText("Waiting for a world view");
  await page.locator("[data-world-connect-once]").click();
  await expect(status).toHaveText("Connected", { timeout: 15_000 });
  await expect(view).toHaveText("count=0");
  await expect(view.locator(".id-world-screen")).toHaveCount(0);
  await refresh.click();
  await expect.poll(readCount).toBe(0);

  const inputSequences = async () =>
    [...(await log.innerText()).matchAll(/input #(\d+) from player/g)].map((match) => Number(match[1]));
  const inputEvents = async () => (await inputSequences()).length;
  const before = await inputEvents();
  await input.fill("inc");
  await submit.click();
  await expect.poll(inputEvents).toBe(before + 1);
  await expect(view).toHaveText("count=1");
  await refresh.click();
  await expect.poll(readCount).toBe(1);

  // A near-match reaches the hosted guest. Do not accept a stale count=1
  // as proof of refusal: follow it with a second genuine increment.
  await input.fill("increment");
  await submit.click();
  await expect.poll(inputEvents).toBe(before + 2);
  await input.fill("inc");
  await submit.click();
  await expect.poll(inputEvents).toBe(before + 3);

  // A host records page must cover the final acknowledged input, not a
  // cached or intermediate count. The browser's normal refresh is enough;
  // the socket's terminal records frame carries the authoritative sequence.
  const thirdSequence = (await inputSequences())[before + 2];
  expect(thirdSequence).toBeGreaterThan(0);
  await refresh.click();
  await expect.poll(() => replies.find((reply) => reply.sequence >= thirdSequence)?.count).toBe(2);
  await expect.poll(readCount).toBe(2);
  await expect(view).toHaveText("count=2");
});
