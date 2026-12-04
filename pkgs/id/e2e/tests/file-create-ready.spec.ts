import { expect, test } from "@playwright/test";

test("the Files create button waits for its handler on first load and stays usable after SPA return", async ({ page }) => {
  // Defer one real registration request to widen the server-HTML interval,
  // then forward it untouched. The server supplies the actual identity.
  let releaseRegistration = () => {};
  const registrationGate = new Promise<void>((resolve) => {
    releaseRegistration = resolve;
  });
  await page.route("**/api/identity/register", async (route) => {
    await registrationGate;
    await route.continue();
  });
  const registration = page.waitForRequest(
    (request) => new URL(request.url()).pathname === "/api/identity/register" && request.method() === "POST",
  );
  const create = page.locator("#new-file-form button[type='submit']");
  try {
    await page.goto("/files", { waitUntil: "domcontentloaded" });
    await registration;
    await expect(create).toBeVisible();
    await expect(create).toBeDisabled();
  } finally {
    releaseRegistration();
  }

  await expect(create).toBeEnabled();
  const browserDocument = await page.evaluate(() => performance.timeOrigin);
  const fileName = `create-ready-${Date.now()}.md`;
  await page.locator("#new-file-name").fill(fileName);
  await create.click();
  await expect(page).toHaveURL(new RegExp(`/edit/${fileName.replace(".", "\\.")}$`));
  await expect(page.locator("#editor-container")).toBeVisible();

  await page.locator("a[data-nav][href='/files']").first().click();
  await expect(page).toHaveURL(/\/files$/);
  expect(await page.evaluate(() => performance.timeOrigin)).toBe(browserDocument);
  await expect(create).toBeEnabled();
  const createdFile = page.locator("#file-list-content").getByRole("link", { name: fileName, exact: true });
  await expect(createdFile).toBeVisible();
});
