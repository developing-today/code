import { existsSync, statSync, createReadStream } from "node:fs";
import { createServer, type Server } from "node:http";
import { resolve, sep } from "node:path";
import { fileURLToPath } from "node:url";

import { expect, test } from "@playwright/test";

// Oracle (issue #21857, slice 2): the normal packaged Checklist browser
// entry point lets a user explicitly select the packaged English baseline
// or the Arabic overlay for the same guest release. The presenter renders
// the selected catalog's title and pluralized count, keeps the overlay
// publisher visible, falls back to readable English for the message the
// overlay omits, leaves protected command/help text unchanged, and
// preserves item and event identity for edits and ticks made under a
// translation.
const ID_ROOT = resolve(fileURLToPath(new URL("..", import.meta.url)));
let server: Server;
let baseUrl: string;

test.beforeAll(async () => {
  const wasmPath = resolve(ID_ROOT, "apps/checklist/web/checklist-web.wasm");
  if (!existsSync(wasmPath)) throw new Error(`Checklist web module is missing: ${wasmPath}`);

  server = createServer((request, response) => {
    const url = new URL(request.url ?? "/", "http://127.0.0.1");
    const filePath = resolve(ID_ROOT, `.${decodeURIComponent(url.pathname)}`);
    if (filePath !== ID_ROOT && !filePath.startsWith(`${ID_ROOT}${sep}`)) {
      response.writeHead(400).end("bad path");
      return;
    }
    if (!existsSync(filePath) || !statSync(filePath).isFile()) {
      response.writeHead(404).end("not found");
      return;
    }
    response.setHeader(
      "Content-Type",
      filePath.endsWith(".wasm") ? "application/wasm" : filePath.endsWith(".mjs") ? "text/javascript" : "text/html",
    );
    createReadStream(filePath).pipe(response);
  });

  await new Promise<void>((resolveListen, reject) => {
    server.once("error", reject);
    server.listen(0, "127.0.0.1", () => resolveListen());
  });
  const address = server.address();
  if (!address || typeof address === "string") throw new Error("Checklist test server did not bind TCP");
  baseUrl = `http://127.0.0.1:${address.port}`;
});

test.afterAll(async () => {
  if (server?.listening) {
    server.closeAllConnections?.();
    await new Promise<void>((resolveClose, reject) =>
      server.close((error) => (error ? reject(error) : resolveClose())),
    );
  }
});

type ChecklistRecords = {
  app_id: string;
  app_release: string;
  locale: string;
  locale_source: string;
  ops: number;
  items: number;
  last_msg: string;
  tasks: { id: string; text: string; done: boolean }[];
};

async function records(page: import("@playwright/test").Page, sessionId: string) {
  return page.evaluate((id) => {
    const result = (
      window as Window & {
        checklistRecords: (sessionId: string) => ChecklistRecords;
      }
    ).checklistRecords(id);
    return {
      app_id: result.app_id,
      app_release: result.app_release,
      locale: result.locale,
      locale_source: result.locale_source,
      ops: result.ops,
      items: result.items,
      last_msg: result.last_msg,
      tasks: result.tasks,
    };
  }, sessionId);
}

async function send(page: import("@playwright/test").Page, sessionId: string, command: string) {
  await page.evaluate(
    ([id, cmd]) => {
      (
        window as Window & {
          checklistSend: (sessionId: string, command: string) => void;
        }
      ).checklistSend(id, cmd);
    },
    [sessionId, command] as const,
  );
}

async function expectWasmReady(page: import("@playwright/test").Page) {
  const host = page.locator("roc-wasm-app");
  await expect
    .poll(() =>
      host.evaluate((element: HTMLElement & { sessionState: string }) => ({
        state: element.sessionState,
        shadowText: element.shadowRoot?.textContent?.trim() ?? "",
      })),
    )
    .toMatchObject({ state: "ready" });
}

async function expectChecklistReady(page: import("@playwright/test").Page) {
  await expect(page.getByRole("textbox", { name: "New task" })).toBeVisible();
}

test("Checklist browser switches the packaged guest locale and preserves identity", async ({ page }) => {
  await page.setViewportSize({ width: 1280, height: 1600 });
  await page.goto(`${baseUrl}/apps/checklist/tests/web-locale.html`);
  await expectWasmReady(page);
  await expectChecklistReady(page);

  // English baseline: base catalog title, empty state, and provenance.
  await expect(page.getByRole("heading", { name: "Checklist: todo" })).toBeVisible();
  await expect(page.getByText("No items yet")).toBeVisible();
  await expect(page.getByText("Locale: en-US · base catalog · checklist 0.1.0 · fluent/1")).toBeVisible();
  const baseline = await records(page, "checklist-primary");
  expect(baseline).toMatchObject({
    app_id: "checklist",
    app_release: "0.1.0",
    locale: "en-US",
    locale_source: "base",
    items: 0,
  });
  console.log(
    `app=${baseline.app_id} release=${baseline.app_release} locale=${baseline.locale} source=${baseline.locale_source}`,
  );

  await page.getByRole("textbox", { name: "New task" }).fill("Morning plan");
  await page.getByRole("textbox", { name: "Task id" }).fill("task-1");
  await page.getByRole("button", { name: "Add task" }).click();
  await expect(page.getByRole("table")).toContainText("1 item ·");
  await page.getByRole("textbox", { name: "New task" }).fill("Afternoon plan");
  await page.getByRole("textbox", { name: "Task id" }).fill("task-2");
  await page.getByRole("button", { name: "Add task" }).click();
  await expect(page.getByRole("table")).toContainText("2 items ·");
  await expect.poll(async () => records(page, "checklist-primary")).toMatchObject({ ops: 2, items: 2 });

  // Explicitly select the packaged Arabic overlay from the presenter.
  await page.getByRole("button", { name: "Arabic overlay (example)" }).click();
  await expect(page.getByRole("heading", { name: "قائمة التحقق: todo" })).toBeVisible();
  await expect(page.getByRole("table")).toContainText("عنصران");
  await expect(
    page.getByText(
      "Locale: ar · overlay checklist-ar-example-v1 by example:checklist-translations · checklist 0.1.0 · fluent/1",
    ),
  ).toBeVisible();
  const arabic = await records(page, "checklist-primary");
  expect(arabic).toMatchObject({ app_release: "0.1.0", locale: "ar", locale_source: "overlay", ops: 2, items: 2 });
  expect(arabic.last_msg).toBe(
    "LOCALE ar app=checklist release=0.1.0 source=overlay overlay=checklist-ar-example-v1 publisher=example:checklist-translations",
  );
  console.log(
    `app=${arabic.app_id} release=${arabic.app_release} locale=${arabic.locale} source=${arabic.locale_source}`,
  );

  // Ticking and editing under the translation keep item and event identity:
  // same ids, same op count growth as the English baseline would produce.
  await send(page, "checklist-primary", "check task-1");
  await expect.poll(async () => records(page, "checklist-primary")).toMatchObject({ ops: 3, items: 2 });
  await page.getByRole("button", { name: "Select Afternoon plan" }).click();
  await page.getByRole("button", { name: "Edit selected task" }).click();
  const edit = page.getByRole("textbox", { name: "Edit task" });
  await edit.fill("Afternoon plan, revised");
  await page.getByRole("button", { name: "Save edit" }).click();
  await expect
    .poll(async () => records(page, "checklist-primary"))
    .toMatchObject({
      ops: 4,
      items: 2,
      last_msg: "EDITED task-2 superseded=1",
    });
  const afterEdit = await records(page, "checklist-primary");
  // Records also carry each task's author and conflicts; identity is the
  // id, text and done state, item for item.
  expect(afterEdit.tasks).toMatchObject([
    { id: "task-1", text: "Morning plan", done: true },
    { id: "task-2", text: "Afternoon plan, revised", done: false },
  ]);

  // The overlay omits the empty-state message: clearing the list shows the
  // readable English fallback, not a blank or a raw message id.
  await send(page, "checklist-primary", "delete task-1");
  await send(page, "checklist-primary", "delete task-2");
  await expect(page.getByText("No items yet")).toBeVisible();
  await expect(page.getByRole("table")).toContainText("لا عناصر");

  // Protected command text is not translated by the overlay.
  await send(page, "checklist-primary", "help");
  await expect
    .poll(async () => records(page, "checklist-primary"))
    .toMatchObject({
      last_msg: expect.stringContaining("COMMANDS: as <writer> | list <name>"),
    });

  // Switching back to the English baseline restores the base catalog.
  await page.getByRole("button", { name: "English" }).click();
  await expect(page.getByRole("heading", { name: "Checklist: todo" })).toBeVisible();
  await expect
    .poll(async () => records(page, "checklist-primary"))
    .toMatchObject({ locale: "en-US", locale_source: "base" });
});
