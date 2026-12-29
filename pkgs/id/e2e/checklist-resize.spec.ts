import { createReadStream, existsSync, statSync } from "node:fs";
import { createServer, type Server } from "node:http";
import { resolve, sep } from "node:path";
import { fileURLToPath } from "node:url";

import { chromium, expect, test } from "@playwright/test";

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

async function records(page: import("@playwright/test").Page, sessionId: string) {
  return page.evaluate((id) => {
    const result = (
      window as Window & {
        checklistRecords: (sessionId: string) => { ops: number; items: number; last_msg: string };
      }
    ).checklistRecords(id);
    return { ops: result.ops, items: result.items, last_msg: result.last_msg };
  }, sessionId);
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

test("Checklist keeps the selected draft through resize and writes one edit per window", async ({ page, context }) => {
  const first = page;
  const second = await context.newPage();

  await first.setViewportSize({ width: 1280, height: 1600 });
  await first.goto(`${baseUrl}/apps/checklist/tests/web-resume.html`);
  await expectWasmReady(first);
  await expectChecklistReady(first);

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
  await expect(first.getByRole("status", { name: "checklist" })).toContainText("vp=44x");
  await expect(edit).toHaveValue("Reconcile the");
  await expect(edit).toBeFocused();
  await first.setViewportSize({ width: 1180, height: 820 });
  await expect(first.getByRole("status", { name: "checklist" })).toContainText("vp=120x");
  await expect(edit).toHaveValue("Reconcile the");
  await expect(edit).toBeFocused();
  await first.setViewportSize({ width: 390, height: 844 });
  await expect(first.getByRole("status", { name: "checklist" })).toContainText("vp=44x");
  await expect(edit).toHaveValue("Reconcile the");
  await expect(edit).toBeFocused();
  await expect(first.getByText("Selected: task-1")).toBeVisible();
  await expect.poll(() => edit.evaluate((element: HTMLInputElement) => element.selectionStart)).toBe(13);
  await edit.pressSequentially(" weekly plan");
  await expect(edit).toHaveValue("Reconcile the weekly plan");
  await first.getByRole("button", { name: "Save edit" }).click();
  await expect
    .poll(async () => records(first, "checklist-primary"))
    .toMatchObject({
      ops: 3,
      items: 2,
      last_msg: "EDITED task-1 superseded=1",
    });
  await expect(first.getByText("Selected: task-1")).toBeVisible();
  await expect(first.getByRole("table")).toContainText("Reconcile the weekly plan");

  await second.goto(`${baseUrl}/apps/checklist/tests/web-resume.html?window=second`);
  await expectWasmReady(second);
  await expectChecklistReady(second);
  await expect.poll(async () => records(second, "checklist-second")).toMatchObject({ ops: 0, items: 0 });
  await second.getByRole("textbox", { name: "New task" }).fill("Separate window");
  await second.getByRole("textbox", { name: "Task id" }).fill("other-1");
  await second.getByRole("button", { name: "Add task" }).click();
  await expect.poll(async () => records(second, "checklist-second")).toMatchObject({ ops: 1, items: 1 });
  await expect(second.getByText("Selected: other-1")).toBeVisible();
  await expect.poll(async () => records(first, "checklist-primary")).toMatchObject({ ops: 3, items: 2 });
});

test("Checklist restores an unfinished edit in a fresh Chromium process at zoom-equivalent 200% and RTL", async ({
  page,
}) => {
  await page.setViewportSize({ width: 1280, height: 1600 });
  await page.goto(`${baseUrl}/apps/checklist/tests/web-resume.html`);
  await expectWasmReady(page);
  await expectChecklistReady(page);

  await page.getByRole("textbox", { name: "New task" }).fill("Finish report");
  await page.getByRole("textbox", { name: "Task id" }).fill("resume-1");
  await page.getByRole("button", { name: "Add task" }).click();
  await page.getByRole("button", { name: "Edit selected task" }).click();
  const edit = page.getByRole("textbox", { name: "Edit task" });
  await edit.fill("Finish the report tomorrow");
  await edit.evaluate((element: HTMLInputElement) => {
    element.focus();
    element.setSelectionRange(11, 11);
  });
  const checkpoint = await page.evaluate(() =>
    (
      window as Window & {
        checklistCheckpoint: (sessionId: string) => {
          snapshot: string;
          draft: string;
          focus: string;
          selectionStart: number;
        };
      }
    ).checklistCheckpoint("checklist-primary"),
  );
  expect(checkpoint.draft).toBe("Finish the report tomorrow");
  expect(checkpoint.focus).toBe("Edit task");

  const restartedBrowser = await chromium.launch({ headless: true });
  try {
    const restartedPage = await restartedBrowser.newPage({ viewport: { width: 640, height: 800 } });
    await restartedPage.goto(`${baseUrl}/apps/checklist/tests/web-resume.html?window=restarted`);
    await expectWasmReady(restartedPage);
    await restartedPage.evaluate((saved) => {
      const win = window as Window & {
        checklistRestore: (
          sessionId: string,
          checkpoint: { snapshot: string; draft: string; focus: string; selectionStart: number },
        ) => void;
      };
      win.checklistRestore("checklist-restarted", saved);
      document.documentElement.dir = "rtl";
      document.documentElement.dataset.zoomEmulation = "200%";
    }, checkpoint);

    const restoredEdit = restartedPage.getByRole("textbox", { name: "Edit task" });
    await expect(restoredEdit).toHaveValue(checkpoint.draft);
    await expect(restoredEdit).toBeVisible();
    await expect(restoredEdit).toBeFocused();
    await expect.poll(() => restoredEdit.evaluate((element: HTMLInputElement) => element.selectionStart)).toBe(11);
    await expect(restartedPage.getByText("Selected: resume-1")).toBeVisible();
    await expect(restartedPage.getByRole("button", { name: "Save edit" })).toBeVisible();
    await expect(restartedPage.getByRole("button", { name: "Cancel edit" })).toBeVisible();
    const controlsFit = await restartedPage.evaluate(() => {
      const host = document.querySelector("roc-wasm-app")!;
      const shadow = host.shadowRoot!;
      const save = shadow.querySelector('button[data-action="save_edit"]')!;
      const cancel = shadow.querySelector('button[data-action="cancel_edit"]')!;
      const rects = [save.getBoundingClientRect(), cancel.getBoundingClientRect()];
      return rects.every((rect) => rect.width > 0 && rect.height > 0 && rect.left >= 0 && rect.right <= innerWidth);
    });
    expect(controlsFit).toBe(true);

    await restoredEdit.pressSequentially("!");
    await restartedPage.getByRole("button", { name: "Save edit" }).click();
    await expect
      .poll(async () => records(restartedPage, "checklist-restarted"))
      .toMatchObject({
        ops: 2,
        items: 1,
        last_msg: "EDITED resume-1 superseded=1",
      });
    await expect(restartedPage.getByRole("button", { name: "Edit selected task" })).toBeVisible();
    await expect(restartedPage.getByRole("table")).toContainText("Finish the !report tomorrow");
    await expect.poll(async () => records(restartedPage, "checklist-restarted")).toMatchObject({ ops: 2, items: 1 });
  } finally {
    await restartedBrowser.close();
  }
});

test("Checklist continues an in-flight text composition across viewport changes", async ({ page, context }) => {
  await page.setViewportSize({ width: 1180, height: 1600 });
  await page.goto(`${baseUrl}/apps/checklist/tests/web-resume.html`);
  await expectWasmReady(page);
  await expectChecklistReady(page);
  await page.getByRole("textbox", { name: "New task" }).fill("Draft");
  await page.getByRole("textbox", { name: "Task id" }).fill("ime-1");
  await page.getByRole("button", { name: "Add task" }).click();
  await page.getByRole("button", { name: "Select Draft" }).click();
  await page.getByRole("button", { name: "Edit selected task" }).click();

  await page.setViewportSize({ width: 390, height: 844 });
  await expect(page.getByRole("status", { name: "checklist" })).toContainText("vp=44x");
  const edit = page.getByRole("textbox", { name: "Edit task" });
  await edit.fill("Draft ");
  await edit.evaluate((field: HTMLInputElement) => field.setSelectionRange(6, 6));
  const ime = await context.newCDPSession(page);
  try {
    // Drive the browser's actual composing input, not a synthetic DOM
    // composition event (which would not create a live composition range).
    await ime.send("Input.imeSetComposition", { text: "に", selectionStart: 1, selectionEnd: 1 });
    await expect(edit).toHaveValue("Draft に");

    const painted = () =>
      page.evaluate(
        () =>
          new Promise<void>((done) => {
            requestAnimationFrame(() => requestAnimationFrame(() => done()));
          }),
      );
    const status = page.getByRole("status", { name: "checklist" });
    for (const width of [1180, 390, 1180]) {
      await page.setViewportSize({ width, height: 844 });
      await painted();
      await expect(status).toContainText("vp=44x");
      await expect(edit).toBeFocused();
      await expect(edit).toHaveValue("Draft に");
    }
    await ime.send("Input.imeSetComposition", { text: "にほん", selectionStart: 3, selectionEnd: 3 });
    await expect(edit).toHaveValue("Draft にほん");
    await ime.send("Input.insertText", { text: "日本" });
    await expect(edit).toHaveValue("Draft 日本");
    await expect(status).toContainText("vp=120x");
    await expect(edit).toBeFocused();
  } finally {
    await ime.detach();
  }

  await expect.poll(async () => records(page, "checklist-primary")).toMatchObject({ ops: 1, items: 1 });
  await page.getByRole("button", { name: "Save edit" }).press("Enter");
  await expect(page.getByRole("table")).toContainText("Draft 日本");
  await expect
    .poll(async () => records(page, "checklist-primary"))
    .toMatchObject({
      ops: 2,
      items: 1,
      last_msg: "EDITED ime-1 superseded=1",
    });
});
