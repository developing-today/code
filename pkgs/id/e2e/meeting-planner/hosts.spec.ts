import { execFileSync, spawnSync } from "node:child_process";
import { readFile } from "node:fs/promises";
import { fileURLToPath } from "node:url";
import { expect, test } from "@playwright/test";

const app = fileURLToPath(new URL("../../apps/meeting-planner/planner.py", import.meta.url));
const date = "2026-03-12T08:30";
const args = ["--from-zone", "America/Chicago", "--zones", "Europe/London", "--at", date, "--minutes", "30"];
const eventFields = (data: string) => data.split("\r\n").filter((line) => !line.startsWith("DTSTAMP:"));

test("terminal and browser find the same meeting during the US/UK DST divergence and export it", async ({ page }) => {
  const terminal = execFileSync("python3", [app, "plan", ...args], { encoding: "utf8" });
  expect(terminal).toContain("America/Chicago  2026-03-12 08:30-05:00");
  expect(terminal).toContain("+30 min  America/Chicago 2026-03-12 09:00-05:00 · Europe/London 2026-03-12 14:00+00:00");
  await page.goto("/meeting-planner");
  await page.getByLabel("Local start").fill(date);
  await page.getByLabel("Starting time zone").fill("America/Chicago");
  await page.getByLabel("Other IANA zones").fill("Europe/London");
  await page.getByRole("button", { name: "Find meeting times" }).click();
  await expect(page.getByRole("row", { name: /Europe\/London/ })).toContainText("2026-03-12 13:30+00:00");
  const first = page.getByRole("listitem").first();
  await expect(first).toContainText("America/Chicago 2026-03-12 09:00-05:00");
  await expect(first).toContainText("Europe/London 2026-03-12 14:00+00:00");
  const downloadReady = page.waitForEvent("download");
  await first.getByRole("link").click();
  const download = await downloadReady;
  const calendar = await readFile((await download.path())!, "utf8");
  expect(calendar).toContain("DTSTART:20260312T140000Z\r\nDTEND:20260312T143000Z");
  const fromCli = execFileSync("python3", [app, "calendar", ...args, "--offset", "30"], { encoding: "utf8" });
  expect(eventFields(calendar)).toEqual(eventFields(fromCli));
});

test("refuse the spring gap, require an explicit fall occurrence, and show a date rollover", async ({ page }) => {
  const spring = "2026-03-08T02:30";
  const fall = "2026-11-01T01:30";
  const cli = (at: string, ...more: string[]) =>
    spawnSync(
      "python3",
      [app, "plan", "--from-zone", "America/Chicago", "--zones", "Pacific/Honolulu", "--at", at, ...more],
      { encoding: "utf8" },
    );
  expect(cli(spring).status).toBe(2);
  expect(cli(fall).stderr).toContain("occurs twice");
  await page.goto("/meeting-planner");
  await page.getByLabel("Starting time zone").fill("America/Chicago");
  await page.getByLabel("Other IANA zones").fill("Pacific/Honolulu");
  await page.getByLabel("Local start").fill(spring);
  await page.getByRole("button").click();
  await expect(page.getByRole("alert")).toContainText("does not exist");
  await page.getByLabel("Local start").fill(fall);
  await page.getByRole("button").click();
  await expect(page.getByRole("alert")).toContainText("occurs twice");
  for (const [occurrence, actual] of [
    ["earlier", "2026-10-31 20:30-10:00"],
    ["later", "2026-10-31 21:30-10:00"],
  ]) {
    await page.getByLabel("Repeated local time").selectOption(occurrence);
    await page.getByRole("button").click();
    await expect(page.getByRole("row", { name: /Pacific\/Honolulu/ })).toContainText(actual);
    expect(cli(fall, "--occurrence", occurrence).stdout).toContain(actual);
  }
});
