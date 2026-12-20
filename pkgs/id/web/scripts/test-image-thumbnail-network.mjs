// Native IntersectionObserver and local HTTP witness for deferred thumbnails.
// Run with pinned Chromium + Node on an isolated Fleet runner.
import { strict as assert } from "node:assert";
import { spawn } from "node:child_process";
import { mkdtemp, readFile, rm } from "node:fs/promises";
import { createServer } from "node:http";
import { stripTypeScriptTypes } from "node:module";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { setTimeout as pause } from "node:timers/promises";

const last = 59;
const expected = Array.from({ length: last + 1 }, (_, i) => ({
    hash: `test-${i}`, name: `Image ${i}`, url: `/thumb/${i}`, size: 94,
}));
const hits = [];
let releaseTail;
const css = await readFile(new URL("../src/editor-compat.css", import.meta.url));
const source = stripTypeScriptTypes(await readFile(new URL("../src/image-browser.ts", import.meta.url), "utf8"));
const init = 'import {openImageBrowser,closeImageBrowser} from "/browser.js";'
    + 'window.closeFixture=closeImageBrowser; openImageBrowser({focus(){}}, {});';
const html = '<!doctype html><html lang=en><title>Image picker witness</title>'
    + '<link rel=stylesheet href=/fixture.css><script type=module src=/fixture.js></script>';
const svg = '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 1 1"><path d="M0 0h1v1H0z" fill="red"/></svg>';
const resources = new Map([
    ["/", ["text/html", html]],
    ["/fixture.css", ["text/css", css]],
    ["/fixture.js", ["text/javascript", init]],
    ["/browser.js", ["text/javascript", source]],
    ["/api/images", ["application/json", JSON.stringify({ images: expected, next_cursor: null })]],
]);
const server = createServer((req, res) => {
    const known = resources.get(req.url);
    if (known) {
        res.writeHead(200, {
            "Content-Type": known[0],
            "Content-Security-Policy": "default-src 'none'; script-src 'self'; style-src 'self'; img-src 'self'; connect-src 'self'",
            "Cache-Control": "no-store",
        }).end(known[1]);
        return;
    }
    const found = req.url.match(/^\/thumb\/(\d+)$/u);
    if (found && Number(found[1]) <= last) {
        const id = Number(found[1]);
        hits.push(id);
        if (id === 1) {
            res.writeHead(404).end();
        } else {
            const send = () => res.writeHead(200, {
                "Content-Type": "image/svg+xml", "Cache-Control": "no-store",
            }).end(svg);
            if (id === last) releaseTail = send;
            else send();
        }
        return;
    }
    res.writeHead(404).end();
});

const stage = await mkdtemp(join(tmpdir(), "id-thumbnail-witness-"));
let child;
let sock;
let stderr = "";
async function until(get, explanation) {
    for (let attempt = 0; attempt < 120; attempt++) {
        const value = await get();
        if (value) return value;
        await pause(50);
    }
    assert.fail(explanation);
}
try {
    await new Promise((done) => server.listen(0, "127.0.0.1", done));
    child = spawn(process.env.CHROMIUM ?? "chromium", [
        "--headless", "--no-sandbox", "--disable-dev-shm-usage", "--no-first-run",
        "--disable-background-networking", "--disable-component-update",
        `--user-data-dir=${stage}`, "--remote-debugging-port=0", "--window-size=800,520", "about:blank",
    ], { stdio: ["ignore", "ignore", "pipe"] });
    child.stderr.on("data", (data) => { stderr = (stderr + data).slice(-3000); });
    let spawnError;
    child.once("error", (error) => { spawnError = error; });
    const port = await until(async () => {
        if (spawnError) throw spawnError;
        try {
            return Number((await readFile(join(stage, "DevToolsActivePort"), "utf8")).split("\n")[0]);
        } catch {
            return undefined;
        }
    }, "Chromium did not expose its local test endpoint");
    const pages = await (await fetch(`http://127.0.0.1:${port}/json/list`)).json();
    sock = new WebSocket(pages.find((page) => page.type === "page").webSocketDebuggerUrl);
    await new Promise((done, fail) => {
        sock.addEventListener("open", done, { once: true });
        sock.addEventListener("error", fail, { once: true });
    });
    let next = 0;
    const pending = new Map();
    sock.addEventListener("message", (event) => {
        const message = JSON.parse(event.data);
        const request = pending.get(message.id);
        if (!request) return;
        pending.delete(message.id);
        clearTimeout(request.timer);
        message.error ? request.reject(new Error(message.error.message)) : request.resolve(message.result);
    });
    const rpc = (method, params = {}) => new Promise((resolve, reject) => {
        const id = ++next;
        const timer = setTimeout(() => {
            pending.delete(id);
            reject(new Error(`DevTools timeout: ${method}`));
        }, 5000);
        pending.set(id, { resolve, reject, timer });
        sock.send(JSON.stringify({ id, method, params }));
    });
    const evaluate = async (expression) => {
        const result = await rpc("Runtime.evaluate", { expression, returnByValue: true });
        if (result.exceptionDetails) throw new Error(JSON.stringify(result.exceptionDetails));
        return result.result.value;
    };
    const inspect = (id) => evaluate(`(() => {
        const card = document.querySelector('[data-hash=test-${id}]');
        if (!card) return null;
        const image = card.querySelector('img');
        const placeholder = card.querySelector('.pm-image-browser-thumb-placeholder');
        return {
            src: image.getAttribute('src'), name: image.alt, ready: image.classList.contains('is-ready'),
            hidden: image.getAttribute('aria-hidden'), placeholder: placeholder.textContent,
            placeholderHidden: placeholder.hidden, card: card.getAttribute('aria-label'),
        };
    })()`);
    await rpc("Emulation.setDeviceMetricsOverride", { width: 800, height: 520, deviceScaleFactor: 1, mobile: false });
    await rpc("Page.navigate", { url: `http://127.0.0.1:${server.address().port}/` });
    await until(async () => (await inspect(0))?.ready, "initial image did not load");
    await until(async () => (await inspect(1))?.placeholder === "Preview unavailable", "no fallback on failed image");
    assert.equal(await evaluate('document.querySelectorAll(".pm-image-browser-card").length'), expected.length);
    assert.equal((await inspect(0)).hidden, null);
    assert.equal((await inspect(1)).hidden, "true");
    assert.ok(hits.includes(0) && hits.includes(1));
    const before = hits.length;
    const geometry = await evaluate(`(() => {
        const grid = document.querySelector(".pm-image-browser-grid");
        const tail = document.querySelector('[data-hash=test-59] .pm-image-browser-media');
        return { viewport: innerHeight, scroll: grid.scrollTop, gridHeight: grid.clientHeight,
            scrollHeight: grid.scrollHeight, gridBottom: grid.getBoundingClientRect().bottom,
            tailTop: tail.getBoundingClientRect().top, tailHeight: tail.getBoundingClientRect().height,
            display: getComputedStyle(grid).display, overflow: getComputedStyle(grid).overflowY };
    })()`);
    console.log("Initial thumbnail geometry", JSON.stringify({ geometry, hits }));
    assert.equal(geometry.display, "grid", "real gallery CSS did not apply");
    assert.ok(geometry.tailTop > geometry.gridBottom + 120 && geometry.tailHeight > 0,
        "fixture tail was not beyond initial native overscan");
    assert.ok(before < expected.length && !hits.includes(last), "offscreen image requested too early");
    const tail = await inspect(last);
    assert.equal(tail.src, null);
    assert.equal(tail.card, "Select image Image 59");
    assert.equal(tail.placeholder, "Preview pending");
    const scroll = await evaluate(`(() => {
        const grid = document.querySelector(".pm-image-browser-grid");
        grid.scrollTop = grid.scrollHeight;
        return grid.scrollTop;
    })()`);
    assert.ok(scroll > 0, "image grid did not scroll");
    await until(() => releaseTail, "tail image not requested after scrolling");
    assert.equal((await inspect(last)).placeholder, "Loading preview…");
    releaseTail();
    await until(async () => (await inspect(last))?.ready, "tail did not become ready after response");
    assert.deepEqual(await inspect(last), {
        src: "/thumb/59", name: "Image 59", ready: true, hidden: null,
        placeholder: "Loading preview…", placeholderHidden: true, card: "Select image Image 59",
    });
    assert.equal(hits.filter((id) => id === last).length, 1, "tail requested more than once");
    assert.equal(await evaluate('window.closeFixture(); !document.querySelector(".pm-image-browser-overlay")'), true);
    console.log(`Initial requests: ${before}/${expected.length}. Tail requests: 1 after scroll.`);
    console.log("ID_IMAGE_THUMBNAIL_NATIVE_NETWORK_OK");
} catch (error) {
    console.error(stderr);
    throw error;
} finally {
    sock?.close();
    if (child && child.exitCode === null && child.pid) {
        const stopped = new Promise((done) => child.once("exit", done));
        child.kill();
        await Promise.race([stopped, pause(2500)]);
    }
    server.closeAllConnections();
    server.close();
    await rm(stage, { recursive: true, force: true, maxRetries: 4, retryDelay: 50 });
}
