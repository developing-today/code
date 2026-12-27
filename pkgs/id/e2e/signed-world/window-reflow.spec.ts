import { expect, test } from "@playwright/test";

test("the Explorer world pane reflows with the browser window", async ({ page }) => {
  await page.setViewportSize({ width: 1280, height: 720 });
  await page.goto("/world");
  const pane = page.locator("[data-world-view]");
  const screen = pane.getByRole("img");
  const status = page.locator("[data-world-status]");
  const widths: number[] = [];

  page.on("websocket", (socket) => {
    if (new URL(socket.url()).pathname !== "/ws/world") return;
    socket.on("framesent", ({ payload }) => {
      if (typeof payload !== "string") return;
      const frame = JSON.parse(payload);
      if (frame.type === "resize" && typeof frame.width === "number") widths.push(frame.width);
    });
  });
  await page.locator("[data-world-name]").fill("window-reflow-guest");
  await page.locator("[data-world-admin]").fill("signed-world-e2e-local-only");
  await page.locator("[data-world-invite]").click();
  await expect(page.locator("[data-world-capability]")).not.toHaveValue("", { timeout: 15_000 });
  await page.locator("[data-world-join]").click();
  await expect(status).toHaveText("Review the verified release before connecting", { timeout: 15_000 });
  await page.locator("[data-world-connect-once]").click();
  await expect(status).toHaveText("Connected", { timeout: 15_000 });
  await expect.poll(() => widths.at(-1) ?? 0).toBeGreaterThanOrEqual(30);
  await expect(screen).toHaveAttribute("aria-label", "World screen, 30 columns by 3 rows");

  const count = async () => {
    const text = (await pane.innerText()).replace(/\r?\n/g, "");
    return Number(/count=(\d+)/.exec(text)?.[1] ?? -1);
  };
  await expect.poll(count).toBeGreaterThanOrEqual(0);
  const afterInput = (await count()) + 1;
  await pane.focus();
  await page.keyboard.press("+");
  await expect.poll(count).toBe(afterInput);

  const beforeNarrow = widths.length;
  await page.setViewportSize({ width: 200, height: 800 });
  await expect.poll(() => widths.length).toBeGreaterThan(beforeNarrow);
  await expect.poll(() => widths.at(-1) ?? Infinity).toBeLessThan(30);
  const paneRight = await pane.evaluate((element) => element.getBoundingClientRect().right);
  expect(paneRight).toBeLessThanOrEqual(200);
  await expect(screen).toHaveAttribute("aria-label", /^World screen, (?:[1-9]|1\d|2\d) columns by 3 rows$/);

  const beforeWiden = widths.length;
  await page.setViewportSize({ width: 1280, height: 720 });
  await expect.poll(() => widths.length).toBeGreaterThan(beforeWiden);
  await expect.poll(() => widths.at(-1) ?? 0).toBeGreaterThanOrEqual(30);
  await expect(screen).toHaveAttribute("aria-label", "World screen, 30 columns by 3 rows");
  await expect.poll(count).toBe(afterInput);
});
