import { execFileSync, spawn } from "node:child_process";
import { readFile, writeFile } from "node:fs/promises";
import { once } from "node:events";
import { fileURLToPath } from "node:url";
import { expect, test } from "@playwright/test";

const app = fileURLToPath(new URL("../../apps/meeting-planner/planner.py", import.meta.url));
const fixture = new URL("../../contract/examples/calendar-date-selection.v1.json", import.meta.url);
const both = "both";
const cli = (...args: string[]) => execFileSync("python3", [app, ...args], { encoding: "utf8", timeout: 10000 });

async function serve(handlers: string, journal: string, run: (base: string) => Promise<void>) {
  const child = spawn("python3", [app, "serve", "--port", "0", "--date-destinations", handlers, "--journal", journal]);
  try {
    const [data] = await Promise.race([
      once(child.stdout, "data"),
      once(child, "exit").then(() => {
        throw Error("Planner exited");
      }),
    ]);
    await run(data.toString().trim());
  } finally {
    child.kill();
  }
}

test("no handler exports only a portable date from the visible review", async ({ page }, info) => {
  const source = info.outputPath("selection.json");
  const value = { ...JSON.parse(await readFile(fixture, "utf8")), expires_at: "2099-01-02T12:00:00Z" };
  await writeFile(source, JSON.stringify(value));
  await serve("none", info.outputPath("unused.db"), async (base) => {
    await page.goto(
      base + "/handoff?" + new URLSearchParams({ date: value.selection.date, expires_at: value.expires_at }),
    );
    await expect(page.getByText("No installed handler.")).toBeVisible();
    await expect(page.getByRole("link", { name: "Open local draft" })).toHaveCount(0);
    const ready = page.waitForEvent("download");
    await page.getByRole("link", { name: /Download date/ }).click();
    const file = await ready;
    expect(file.suggestedFilename()).toBe("calendar-date-selection.json");
    expect(await readFile((await file.path())!, "utf8")).toEqual(cli("portable", "--selection-file", source));
  });
});

test("choose, cancel, revoke and retry across browser and fresh terminal processes", async ({ page }, info) => {
  const source = info.outputPath("selection.json");
  const journal = info.outputPath("drafts.db");
  const original = JSON.stringify({
    ...JSON.parse(await readFile(fixture, "utf8")),
    expires_at: "2099-03-08T12:00:00Z",
  });
  await writeFile(source, original);
  const issue = () =>
    cli("review", "--selection-file", source, "--issue", "--journal", journal).split("\n")[0].split(" ")[1];
  const ticket = issue();
  const route = "/handoff?ticket=" + ticket + "&origin=America%2FChicago";
  await page.setViewportSize({ width: 365, height: 780 });
  await serve(both, journal, async (base) => {
    await page.goto(base + route);
    await expect(page.getByRole("link", { name: "Open local draft" })).toHaveCount(2);
    await page.getByRole("link", { name: "Decline handoff" }).click();
    await expect(page).toHaveURL(base);
    await page.goto(base + route);
    await page.getByRole("listitem").filter({ hasText: "meeting-planner (" }).getByRole("link").click();
    await expect(page.getByLabel("Duration in minutes")).toHaveValue("30");
    await expect(page.getByLabel("Starting time zone")).toHaveValue("America/Chicago");
    await page.getByRole("link", { name: "Cancel draft" }).click();
    await page.goto(base + route);
    await page.getByRole("listitem").filter({ hasText: "meeting-planner-utc" }).getByRole("link").click();
    await expect(page.getByLabel("Local start")).toHaveValue("2026-03-08T09:00");
    await expect(page.getByLabel("Starting time zone")).toHaveValue("UTC");
    await expect(page.getByLabel("Duration in minutes")).toHaveValue("30");
    await page.getByRole("button", { name: "Save initial draft" }).click();
    await expect(page.getByRole("status")).toContainText("Initial draft saved");
  });
  expect(
    cli(
      "draft",
      "--ticket",
      ticket,
      "--journal",
      journal,
      "--save",
      "--date-destinations",
      both,
      "--recipient",
      "meeting-planner-utc",
      "--from-zone",
      "America/Chicago",
    ),
  ).toContain("Initial draft saved");
  await serve(both, journal, async (base) => {
    await page.goto(base + route);
    await expect(page.getByRole("link", { name: "Open local draft" })).toHaveCount(1);
    await page.getByRole("link", { name: "Open local draft" }).click();
    await expect(page.getByLabel("Starting time zone")).toHaveValue("UTC");
    await expect(page.getByRole("status")).toContainText("Initial draft saved");
    const revoked = base + "/handoff?ticket=" + issue();
    await page.goto(revoked);
    await page.getByRole("button", { name: "Revoke handoff" }).click();
    await expect(page.getByText(/Handoff revoked/)).toBeVisible();
    expect((await page.goto(revoked))?.status()).toEqual(400);
    await expect(page.getByRole("alert")).toContainText("revoked");
  });
  expect(await readFile(source, "utf8")).toEqual(original);
});

test("revocation while another tab holds an open draft blocks stale confirmation", async ({ page, context }, info) => {
  const source = info.outputPath("selection.json");
  const journal = info.outputPath("drafts.db");
  const original = JSON.stringify({
    ...JSON.parse(await readFile(fixture, "utf8")),
    expires_at: "2099-03-08T12:00:00Z",
  });
  await writeFile(source, original);
  const ticket = cli("review", "--selection-file", source, "--issue", "--journal", journal)
    .split("\n")[0]
    .split(" ")[1];
  await serve(both, journal, async (base) => {
    const url = base + "/handoff?ticket=" + ticket + "&origin=America%2FChicago";
    const sender = await context.newPage();
    await Promise.all([sender.goto(url), page.goto(url)]);
    await page.getByRole("listitem").filter({ hasText: "meeting-planner (" }).getByRole("link").click();
    await expect(page.getByRole("button", { name: "Save initial draft" })).toBeVisible();
    await sender.getByRole("button", { name: "Revoke handoff" }).click();
    await expect(sender.getByText(/Handoff revoked/)).toBeVisible();
    await page.getByRole("button", { name: "Save initial draft" }).click();
    await expect(page.getByRole("alert")).toContainText("Unknown or revoked handoff.");
    await expect(page.getByRole("status")).toHaveCount(0);
  });
  const remaining = execFileSync(
    "python3",
    [
      "-c",
      "import sqlite3,sys; db=sqlite3.connect(sys.argv[1]); print(db.execute('SELECT count(*) FROM date_drafts').fetchone()[0])",
      journal,
    ],
    { encoding: "utf8", timeout: 10000 },
  ).trim();
  expect(remaining).toBe("0");
  expect(await readFile(source, "utf8")).toEqual(original);
});

test("competing open destination tabs save exactly one durable draft", async ({ page, context }, info) => {
  const source = info.outputPath("selection.json");
  const journal = info.outputPath("drafts.db");
  const original = JSON.stringify({
    ...JSON.parse(await readFile(fixture, "utf8")),
    expires_at: "2099-03-08T12:00:00Z",
  });
  await writeFile(source, original);
  const ticket = cli("review", "--selection-file", source, "--issue", "--journal", journal)
    .split("\n")[0]
    .split(" ")[1];
  const route = "/handoff?ticket=" + ticket + "&origin=America%2FChicago";
  const other = await context.newPage();
  let winner = "";
  await serve(both, journal, async (base) => {
    await Promise.all([page.goto(base + route), other.goto(base + route)]);
    await Promise.all([
      page.getByRole("listitem").filter({ hasText: "meeting-planner (" }).getByRole("link").click(),
      other.getByRole("listitem").filter({ hasText: "meeting-planner-utc" }).getByRole("link").click(),
    ]);
    await Promise.all([page, other].map((tab) => tab.getByRole("button", { name: "Save initial draft" }).click()));
    const localSaved = await page.getByRole("status").count();
    const utcSaved = await other.getByRole("status").count();
    expect(localSaved + utcSaved).toBe(1);
    winner = localSaved === 1 ? "meeting-planner" : "meeting-planner-utc";
    await expect((localSaved === 1 ? other : page).getByRole("alert")).toContainText("already saved a different draft");
  });
  const row = execFileSync(
    "python3",
    [
      "-c",
      "import json,sqlite3,sys; db=sqlite3.connect(sys.argv[1]); print(json.dumps(db.execute('SELECT recipient, origin FROM date_drafts').fetchall()))",
      journal,
    ],
    { encoding: "utf8", timeout: 10000 },
  );
  expect(JSON.parse(row)).toEqual([[winner, winner === "meeting-planner" ? "America/Chicago" : "UTC"]]);
  await serve(both, journal, async (base) => {
    await page.goto(base + route);
    const link = page.getByRole("link", { name: "Open local draft" });
    await expect(link).toHaveCount(1);
    await link.click();
    await expect(page.getByRole("status")).toContainText("Initial draft saved");
    await expect(page.getByLabel("Starting time zone")).toHaveValue(
      winner === "meeting-planner" ? "America/Chicago" : "UTC",
    );
  });
  expect(await readFile(source, "utf8")).toEqual(original);
});
