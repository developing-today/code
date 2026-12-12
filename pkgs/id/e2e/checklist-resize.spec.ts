import { createReadStream, existsSync, statSync } from "node:fs";
import { createServer, type Server } from "node:http";
import { resolve, sep } from "node:path";
import { fileURLToPath } from "node:url";

import { expect, test } from "@playwright/test";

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
  if (server?.listening) await new Promise<void>((resolveClose, reject) => server.close((error) => error ? reject(error) : resolveClose()));
});

async function records(page: import("@playwright/test").Page, sessionId: string) {
  return page.evaluate((id) => (window as Window & {
    checklistRecords: (sessionId: string) => { ops: number; items: number };
  }).checklistRecords(id), sessionId);
}

async function expectWasmReady(page: import("@playwright/test").Page) {
  const host = page.locator("roc-wasm-app");
  await expect.poll(() => host.evaluate((element: HTMLElement & { sessionState: string }) => ({
    state: element.sessionState,
    shadowText: element.shadowRoot?.textContent?.trim() ?? "",
  }))).toMatchObject({ state: "ready" });
}

async function expectChecklistHeading(page: import("@playwright/test").Page) {
  const heading = page.getByRole("heading", { name: "Checklist: todo" });
  if (!(await heading.isVisible())) {
    const diagnostics = await page.locator("roc-wasm-app").evaluate((host: HTMLElement & { sessionState: string }) => {
      const stage = host.shadowRoot?.querySelector(".roc-stage") as HTMLElement | null;
      const title = stage?.querySelector("h1") as HTMLElement | null;
      return {
        state: host.sessionState,
        stageHidden: stage?.hidden,
        stageDisplay: stage ? getComputedStyle(stage).display : null,
        stageVisibility: stage ? getComputedStyle(stage).visibility : null,
        hostRect: host.getBoundingClientRect().toJSON(),
        stageRect: stage?.getBoundingClientRect().toJSON() ?? null,
        titleRect: title?.getBoundingClientRect().toJSON() ?? null,
        titleStyle: title ? {
          fontSize: getComputedStyle(title).fontSize,
          lineHeight: getComputedStyle(title).lineHeight,
          height: getComputedStyle(title).height,
          minHeight: getComputedStyle(title).minHeight,
          maxHeight: getComputedStyle(title).maxHeight,
          margin: getComputedStyle(title).margin,
          padding: getComputedStyle(title).padding,
          position: getComputedStyle(title).position,
          overflow: getComputedStyle(title).overflow,
          contentVisibility: getComputedStyle(title).contentVisibility,
          transform: getComputedStyle(title).transform,
        } : null,
        title: title?.outerHTML ?? null,
        stageHtml: stage?.innerHTML ?? "",
        shadowText: host.shadowRoot?.textContent?.trim() ?? "",
      };
    });
    throw new Error(`Checklist heading is hidden: ${JSON.stringify(diagnostics)}`);
  }
  await expect(heading).toBeVisible();
}

test("Checklist keeps the selected draft through resize and writes one edit per window", async ({ browser }) => {
  const context = await browser.newContext();
  const first = await context.newPage();
  const second = await context.newPage();

  await first.goto(`${baseUrl}/apps/checklist/tests/web-resume.html`);
  await expectWasmReady(first);
  await expectChecklistHeading(first);

  await first.getByRole("textbox", { name: "New task" }).fill("Morning plan");
  await first.getByRole("textbox", { name: "Task id" }).fill("task-1");
  await first.getByRole("button", { name: "Add task" }).click();
  await first.getByRole("textbox", { name: "New task" }).fill("Afternoon plan");
  await first.getByRole("textbox", { name: "Task id" }).fill("task-2");
  await first.getByRole("button", { name: "Add task" }).click();
  await first.getByRole("button", { name: "Select Morning plan" }).click();
  await expect(first.getByText("Selected: task-1")).toBeVisible();
  await expect.poll(async () => records(first, "checklist-primary")).toMatchObject({ ops: 2, items: 2 });

  await first.getByRole("button", { name: "Edit selected task" }).click();
  const cancelledDraft = first.getByRole("textbox", { name: "Edit task" });
  await cancelledDraft.fill("Discard this draft");
  await first.getByRole("button", { name: "Cancel edit" }).click();
  await expect.poll(async () => records(first, "checklist-primary")).toMatchObject({ ops: 2, items: 2 });

  await first.getByRole("button", { name: "Edit selected task" }).click();
  const edit = first.getByRole("textbox", { name: "Edit task" });
  await edit.fill("Reconcile the");
  await edit.evaluate((element: HTMLInputElement) => {
    element.focus();
    element.setSelectionRange(13, 13);
  });
  await first.setViewportSize({ width: 390, height: 844 });
  await expect(first.getByRole("status")).toContainText("vp=44x");
  await expect(edit).toHaveValue("Reconcile the");
  await expect(edit).toBeFocused();
  await first.setViewportSize({ width: 1180, height: 820 });
  await expect(first.getByRole("status")).toContainText("vp=120x");
  await expect(edit).toHaveValue("Reconcile the");
  await expect(edit).toBeFocused();
  await first.setViewportSize({ width: 390, height: 844 });
  await expect(first.getByRole("status")).toContainText("vp=44x");
  await expect(edit).toHaveValue("Reconcile the");
  await expect(edit).toBeFocused();
  await expect(first.getByText("Selected: task-1")).toBeVisible();
  await expect.poll(() => edit.evaluate((element: HTMLInputElement) => element.selectionStart)).toBe(13);
  await edit.pressSequentially(" weekly plan");
  await first.getByRole("button", { name: "Save edit" }).click();
  await expect.poll(async () => records(first, "checklist-primary")).toMatchObject({ ops: 3, items: 2 });
  await expect(first.getByText("Selected: task-1")).toBeVisible();
  await expect(first.getByRole("table")).toContainText("Reconcile the weekly plan");

  await second.goto(`${baseUrl}/apps/checklist/tests/web-resume.html?window=second`);
  await expectWasmReady(second);
  await expectChecklistHeading(second);
  await expect.poll(async () => records(second, "checklist-second")).toMatchObject({ ops: 0, items: 0 });
  await second.getByRole("textbox", { name: "New task" }).fill("Separate window");
  await second.getByRole("textbox", { name: "Task id" }).fill("other-1");
  await second.getByRole("button", { name: "Add task" }).click();
  await expect.poll(async () => records(second, "checklist-second")).toMatchObject({ ops: 1, items: 1 });
  await expect(second.getByText("Selected: other-1")).toBeVisible();
  await expect.poll(async () => records(first, "checklist-primary")).toMatchObject({ ops: 3, items: 2 });

  await context.close();
});
