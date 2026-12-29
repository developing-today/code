import { expect, test } from "@playwright/test";

test("author and grade in the browser, reload privately, and share a fresh deck", async ({ page, browser }) => {
  await page.goto("/apps/study/web/");
  await expect(page.getByText("Day 0 · 0 cards · 0 due")).toBeVisible();
  await page.getByLabel("Prompt", { exact: true }).fill("What is 3 µm in metres?");
  await page.getByLabel("Answer", { exact: true }).fill("0.000003 m");
  await page.getByRole("button", { name: "Add card" }).click();
  await expect(page.getByRole("heading", { name: "What is 3 µm in metres?" })).toBeVisible();
  await expect(page.getByText("0.000003 m", { exact: true })).toHaveCount(0);
  await page.getByRole("button", { name: "Reveal answer" }).click();
  await expect(page.getByText("0.000003 m", { exact: true })).toBeVisible();
  await page.getByRole("button", { name: "Remembered" }).click();
  await page.reload();
  await expect(page.getByText("Day 0 · 1 cards · 0 due")).toBeVisible();
  await page.getByText("Study day and deck exchange").click();
  await page.getByRole("button", { name: "Export deck", exact: true }).click();
  const deckText = await page.getByLabel("Exchange document").inputValue();
  const deck = JSON.parse(deckText);
  expect(deck.cards[0].back).toBe("0.000003 m");
  expect(deck.reviews).toBeUndefined();

  const secondContext = await browser.newContext();
  try {
    const second = await secondContext.newPage();
    await second.goto("http://127.0.0.1:18792/apps/study/web/");
    await expect(second.getByText("Day 0 · 0 cards · 0 due")).toBeVisible();
    await second.getByText("Study day and deck exchange").click();
    await second.getByLabel("Exchange document").fill(deckText);
    await second.getByRole("button", { name: "Import deck" }).click();
    await expect(second.getByText("Day 0 · 1 cards · 1 due")).toBeVisible();
    await expect(second.getByRole("heading", { name: "What is 3 µm in metres?" })).toBeVisible();
  } finally {
    await secondContext.close();
  }
});
