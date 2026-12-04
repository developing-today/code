import { expect, test } from "@playwright/test";

test("verified signed world renders and updates the real counter after consent", async ({ page }) => {
  await page.goto("/world");
  const view = page.locator("[data-world-view]");
  const status = page.locator("[data-world-status]");
  await expect(view).toContainText("Waiting for a world view");

  await page.locator("[data-world-name]").fill("signed-release-fixture-guest");
  await page.locator("[data-world-admin]").fill("signed-world-e2e-local-only");
  await page.locator("[data-world-invite]").click();
  await expect(page.locator("[data-world-capability]")).not.toHaveValue("", { timeout: 15_000 });

  await page.locator("[data-world-join]").click();
  await expect(status).toHaveText("Review the verified release before connecting", { timeout: 15_000 });
  await expect(page.locator("[data-world-release-summary]")).toContainText("Verified release");
  await expect(view).toContainText("Waiting for a world view");
  await page.locator("[data-world-connect-once]").click();
  await expect(status).toHaveText("Connected", { timeout: 15_000 });

  await expect(view.locator(".id-world-screen")).toBeVisible();
  const count = () => view.innerText().then((s) => s.replace(/\r?\n/g, ""));
  await expect.poll(count).toContain("count=0");
  await view.focus();
  await page.keyboard.press("+");
  await expect.poll(count).toContain("count=1");
  await page.locator("[data-world-records-refresh]").click();
  await expect(page.locator("[data-world-records]")).toContainText(/"count":\s*1/);
});
