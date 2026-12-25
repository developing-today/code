// Real Chromium layout witness for the server's Files batch controls.
// Run after build:css; pass the compiled stylesheet when not in dist/.
import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import { pathToFileURL } from "node:url";

const source = readFileSync(new URL("../../crates/id-web/src/templates.rs", import.meta.url), "utf8");
const fragment = source.match(/r#"(\x3cdiv id="bulk-action-bar"[\s\S]+?)"#/u);
assert.ok(fragment, "Files batch toolbar template moved");
assert.match(fragment[1], /id="bulk-send-dest"/u);
const css = readFileSync(resolve(process.argv[2] ?? "dist/styles.css"), "utf8");
assert.ok(css.includes("#bulk-action-bar"), "expected the actual compiled shell stylesheet");

function measure() {
    const bounds = (element) => {
        const { left, right, top, width, height } = element.getBoundingClientRect();
        return { left, right, top, width, height };
    };
    const layouts = [...document.querySelectorAll("iframe")].map((frame) => {
        const doc = frame.contentDocument;
        const win = frame.contentWindow;
        const main = doc.querySelector("main");
        const bar = doc.querySelector("#bulk-action-bar");
        const send = doc.querySelector("#bulk-send-dest");
        const sendButton = send.parentElement.querySelector("button");
        return {
            viewport: win.innerWidth,
            availableWidth: doc.documentElement.clientWidth,
            scrollWidth: doc.documentElement.scrollWidth,
            shell: bounds(main),
            toolbar: bounds(bar),
            input: bounds(send),
            action: bounds(sendButton),
            allControls: [...bar.querySelectorAll("input,button")].map(bounds),
            inputFont: win.getComputedStyle(send).fontSize,
        };
    });
    document.querySelector("#report").textContent = JSON.stringify(layouts);
}

const attrs = (value) => value.replaceAll("&", "&amp;").replaceAll('"', "&quot;").replaceAll("<", "&lt;");
const html = `<!doctype html><meta charset="utf-8"><style>\n${css}\n</style>
<main id="main">${fragment[1].replace('aria-label="Selected file actions" hidden', 'aria-label="Selected file actions"')}</main>`;
const outer = `<!doctype html><meta charset="utf-8">
<body style="margin:0"><pre id="report">pending</pre>
<iframe title="390 px" sandbox="allow-same-origin" style="display:block;border:0;width:390px;height:480px" srcdoc="${attrs(html)}"></iframe>
<iframe title="desktop" sandbox="allow-same-origin" style="display:block;border:0;width:1280px;height:480px" srcdoc="${attrs(html)}"></iframe>
<script>window.addEventListener("load", ${measure.toString()});</script></body>`;

const stage = mkdtempSync(join(tmpdir(), "id-shell-responsive-"));
try {
    const fixture = join(stage, "fixture.html");
    writeFileSync(fixture, outer);
    const chrome = spawnSync(process.env.CHROMIUM ?? "chromium", [
        "--headless",
        "--no-sandbox", // Fleet runs this self-contained inert fixture in its isolated container.
        "--disable-dev-shm-usage",
        "--no-first-run",
        "--no-default-browser-check",
        `--user-data-dir=${join(stage, "profile")}`,
        "--dump-dom",
        pathToFileURL(fixture).href,
    ], { encoding: "utf8", timeout: 30_000 });
    assert.ifError(chrome.error);
    assert.equal(chrome.status, 0, chrome.stderr);
    const found = chrome.stdout.match(/<pre id="report">(\[[^<]+\])<\/pre>/u);
    assert.ok(found, "Chromium did not report frame measurements");
    const [phone, desktop] = JSON.parse(found[1]);
    assert.equal(phone.viewport, 390);
    assert.equal(desktop.viewport, 1280);
    for (const row of [phone, desktop]) {
        assert.equal(row.scrollWidth, row.availableWidth, JSON.stringify(row));
        assert.ok(row.allControls.length >= 6, JSON.stringify(row));
        for (const item of [row.toolbar, ...row.allControls]) {
            assert.ok(item.width > 0 && item.height > 0, "control is hidden");
            assert.ok(item.left >= row.shell.left && item.right <= row.shell.right + 0.5, JSON.stringify(row));
        }
    }
    assert.equal(phone.inputFont, "16px");
    assert.ok(phone.action.height >= 44, "phone action should remain tappable");
    assert.ok(desktop.input.width > phone.input.width);
    assert.ok(Math.abs(desktop.input.top - desktop.action.top) < 12, "desktop preserves the inline send control");
    console.log(JSON.stringify({ phone, desktop }));
    console.log("ID_FILES_TOOLBAR_CHROMIUM_VIEWPORT_OK");
} finally {
    rmSync(stage, { recursive: true, force: true, maxRetries: 4, retryDelay: 50 });
}
