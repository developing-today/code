import { expect, type Page } from "@playwright/test";

/** This link is the real transition from Default View into the Explorer shell. */
export async function openFilesFromDefaultView(page: Page): Promise<void> {
  await page.goto("/");
  await expect(page).toHaveTitle("ID Default View");
  await page.getByRole("link", { name: "Browse local files", exact: true }).click();
  await expect(page).toHaveURL(/\/files$/);
  await expect(page.locator("#new-file-form")).toBeVisible();
}

/** The shell's id link mounts the legacy Explorer discovery via SPA. */
export async function openExplorerHome(page: Page): Promise<void> {
  await openFilesFromDefaultView(page);
  // The shell HTML arrives before identity initialization. Wait until the
  // app publishes its live instance before clicking the SPA-only home link.
  await page.waitForFunction(() => "idApp" in window);
  await page.locator("header a[data-nav][href='/']").click();
  await expect(page.getByRole("heading", { name: "World explorer" })).toBeVisible();
}
