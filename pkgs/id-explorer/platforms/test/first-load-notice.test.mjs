import test from "node:test";
import assert from "node:assert/strict";

import {
  HIDE_FIRST_LOAD_NOTICE_KEY,
  isFirstLoadNoticeHidden,
  setFirstLoadNoticeHidden,
  showSuperFirstLoadNotice,
  showWebNoticeToast,
} from "../first-load-notice.mjs";

function makeMemoryStorage(initial = {}) {
  const map = new Map(Object.entries(initial));
  return {
    getItem(k) {
      return map.has(k) ? map.get(k) : null;
    },
    setItem(k, v) {
      map.set(String(k), String(v));
    },
    removeItem(k) {
      map.delete(String(k));
    },
    _map: map,
  };
}

function makeMockDom() {
  const createEl = (tag) => {
    const attrs = new Map();
    const children = [];
    const listeners = new Map();
    const node = {
      tagName: tag.toUpperCase(),
      className: "",
      style: {},
      parentNode: null,
      ownerDocument: null,
      _text: "",
      setAttribute(k, v) {
        attrs.set(String(k), String(v));
      },
      getAttribute(k) {
        return attrs.get(String(k)) ?? null;
      },
      appendChild(child) {
        child.parentNode = node;
        children.push(child);
        return child;
      },
      removeChild(child) {
        const idx = children.indexOf(child);
        if (idx >= 0) {
          children.splice(idx, 1);
          child.parentNode = null;
        }
        return child;
      },
      remove() {
        if (node.parentNode) node.parentNode.removeChild(node);
      },
      addEventListener(type, fn) {
        if (!listeners.has(type)) listeners.set(type, new Set());
        listeners.get(type).add(fn);
      },
      removeEventListener(type, fn) {
        listeners.get(type)?.delete(fn);
      },
      dispatch(type, event = {}) {
        for (const fn of [...(listeners.get(type) || [])]) fn(event);
      },
      get children() {
        return children;
      },
      get textContent() {
        return this._text + children.map((c) => c.textContent).join("");
      },
      set textContent(v) {
        this._text = String(v);
        children.length = 0;
      },
    };
    return node;
  };

  const doc = {
    createElement(tag) {
      const el = createEl(tag);
      el.ownerDocument = doc;
      return el;
    },
    createTextNode(text) {
      return { textContent: String(text), parentNode: null };
    },
  };

  const container = doc.createElement("div");
  const winListeners = new Map();
  let nextRafId = 1;
  const rafCallbacks = new Map();
  let mockGamepads = [];

  const win = {
    addEventListener(type, fn, opts) {
      if (!winListeners.has(type)) winListeners.set(type, new Set());
      winListeners.get(type).add({ fn, capture: Boolean(opts?.capture) });
    },
    removeEventListener(type, fn, opts) {
      const set = winListeners.get(type);
      if (!set) return;
      for (const rec of [...set]) {
        if (rec.fn === fn && rec.capture === Boolean(opts?.capture)) set.delete(rec);
      }
    },
    dispatch(type, event = {}) {
      for (const rec of [...(winListeners.get(type) || [])]) rec.fn(event);
    },
    listenerCount(type) {
      return winListeners.get(type)?.size ?? 0;
    },
    requestAnimationFrame(cb) {
      const id = nextRafId++;
      rafCallbacks.set(id, cb);
      return id;
    },
    cancelAnimationFrame(id) {
      rafCallbacks.delete(id);
    },
    stepRaf() {
      const entries = [...rafCallbacks.entries()];
      rafCallbacks.clear();
      for (const [, cb] of entries) cb();
    },
    pendingRafCount() {
      return rafCallbacks.size;
    },
    setGamepads(pads) {
      mockGamepads = pads;
    },
    navigator: {
      getGamepads() {
        return mockGamepads;
      },
    },
  };
  doc.defaultView = win;
  return { doc, win, container };
}

function findAll(root, pred, acc = []) {
  if (!root || typeof root !== "object") return acc;
  if (pred(root)) acc.push(root);
  if (Array.isArray(root.children)) {
    for (const c of root.children) findAll(c, pred, acc);
  }
  return acc;
}

test("storage helpers manage id.hideFirstLoadNotice safely across normal and throwing storage (oracle: Interface Contract #3)", () => {
  assert.equal(HIDE_FIRST_LOAD_NOTICE_KEY, "id.hideFirstLoadNotice");
  const storage = makeMemoryStorage();
  assert.equal(isFirstLoadNoticeHidden(storage), false);

  setFirstLoadNoticeHidden(true, storage);
  assert.equal(storage.getItem(HIDE_FIRST_LOAD_NOTICE_KEY), "1");
  assert.equal(isFirstLoadNoticeHidden(storage), true);

  setFirstLoadNoticeHidden(false, storage);
  assert.equal(storage.getItem(HIDE_FIRST_LOAD_NOTICE_KEY), null);
  assert.equal(isFirstLoadNoticeHidden(storage), false);

  assert.equal(isFirstLoadNoticeHidden(makeMemoryStorage({ [HIDE_FIRST_LOAD_NOTICE_KEY]: "0" })), false);
  assert.equal(isFirstLoadNoticeHidden(makeMemoryStorage({ [HIDE_FIRST_LOAD_NOTICE_KEY]: "" })), false);

  const throwingStorage = {
    getItem() {
      throw new Error("SecurityError");
    },
    setItem() {
      throw new Error("QuotaExceededError");
    },
    removeItem() {
      throw new Error("SecurityError");
    },
  };
  assert.equal(isFirstLoadNoticeHidden(throwingStorage), false);
  assert.doesNotThrow(() => setFirstLoadNoticeHidden(true, throwingStorage));
  assert.doesNotThrow(() => setFirstLoadNoticeHidden(false, throwingStorage));
});

test("showSuperFirstLoadNotice skips mount when hidden and calls onDone once (oracle: hidden fast-path)", () => {
  const { doc, win, container } = makeMockDom();
  const storage = makeMemoryStorage({ [HIDE_FIRST_LOAD_NOTICE_KEY]: "1" });
  let doneCount = 0;
  const handle = showSuperFirstLoadNotice({
    container,
    document: doc,
    window: win,
    storage,
    title: "CHIP-8",
    onDone: () => {
      doneCount += 1;
    },
  });
  assert.equal(handle.element, null);
  assert.equal(handle.dismissed, true);
  assert.equal(container.children.length, 0);
  assert.equal(doneCount, 1);
  assert.equal(win.pendingRafCount(), 0);
});

test("showSuperFirstLoadNotice renders license/source with vendor directly below true source, rejects XSS URLs, and skips on any input event once (oracle: Super cabinet overlay contract)", () => {
  const sha = "a".repeat(40);
  const vsha = "b".repeat(40);
  const sourceUrl = `https://github.com/JohnEarnest/chip8Archive/tree/${sha}`;
  const vendorUrl = `https://github.com/developing-today-vendored/chip8Archive/tree/${vsha}`;

  for (const evt of ["keydown", "pointerdown", "mousedown", "touchstart"]) {
    const { doc, win, container } = makeMockDom();
    const storage = makeMemoryStorage();
    let doneCount = 0;
    let stopped = false;

    const handle = showSuperFirstLoadNotice({
      container,
      document: doc,
      window: win,
      storage,
      title: "CHIP-8 <script>alert(1)</script>",
      license: "CC0-1.0",
      author: "John Earnest",
      copyright: "Public Domain",
      sourceUrl,
      vendorUrl,
      autoDismissMs: 60000,
      onDone: () => {
        doneCount += 1;
      },
    });

    assert.equal(handle.dismissed, false);
    assert.equal(container.children.length, 1);
    assert.equal(handle.element.getAttribute("role"), "dialog");
    assert.equal(handle.element.getAttribute("aria-modal"), "true");
    assert.equal(handle.element.getAttribute("data-first-load-notice"), "super");

    const linksBox = findAll(handle.element, (n) => n.className === "id-first-load-links")[0];
    assert.ok(linksBox);
    assert.equal(linksBox.children.length, 2);
    assert.equal(linksBox.children[0].className, "id-first-load-source");
    assert.equal(linksBox.children[1].className, "id-first-load-vendor");
    assert.equal(linksBox.children[0].children[1].getAttribute("data-notice-link"), "true-source");
    assert.equal(linksBox.children[0].children[1].getAttribute("href"), sourceUrl);
    assert.equal(linksBox.children[1].children[1].getAttribute("data-notice-link"), "vendor-mirror");
    assert.equal(linksBox.children[1].children[1].getAttribute("href"), vendorUrl);

    win.dispatch(evt, {
      stopPropagation() {
        stopped = true;
      },
    });
    assert.equal(stopped, true, `expected stopPropagation on ${evt}`);
    assert.equal(handle.dismissed, true);
    assert.equal(container.children.length, 0);
    assert.equal(doneCount, 1);
    assert.equal(win.listenerCount(evt), 0);
    assert.equal(win.pendingRafCount(), 0);

    // Extra dismiss / events never double-fire onDone
    handle.dismiss();
    win.dispatch(evt, {});
    assert.equal(doneCount, 1);
  }

  // Reject hostile javascript: / data: URLs
  const { doc, win, container } = makeMockDom();
  const handle = showSuperFirstLoadNotice({
    container,
    document: doc,
    window: win,
    storage: makeMemoryStorage(),
    title: "Unsafe URL test",
    sourceUrl: "javascript:alert(1)",
    vendorUrl: "data:text/html,evil",
    autoDismissMs: 60000,
  });
  const links = findAll(handle.element, (n) => n.tagName === "A");
  assert.equal(links.length, 0);
  handle.dismiss();
});

test("showSuperFirstLoadNotice dismisses on gamepad button press and auto-dismisses on timeout (oracle: gamepad RAF & timer cleanup)", async () => {
  // Gamepad press dismissal
  const { doc, win, container } = makeMockDom();
  let doneCount = 0;
  const handle = showSuperFirstLoadNotice({
    container,
    document: doc,
    window: win,
    storage: makeMemoryStorage(),
    title: "Gamepad Test",
    autoDismissMs: 60000,
    onDone: () => {
      doneCount += 1;
    },
  });
  assert.equal(win.pendingRafCount(), 1);
  win.setGamepads([{ buttons: [{ pressed: false, value: 0 }] }]);
  win.stepRaf();
  assert.equal(handle.dismissed, false);
  assert.equal(win.pendingRafCount(), 1);

  win.setGamepads([{ buttons: [{ pressed: true, value: 1 }] }]);
  win.stepRaf();
  assert.equal(handle.dismissed, true);
  assert.equal(doneCount, 1);
  assert.equal(win.pendingRafCount(), 0);
  assert.equal(container.children.length, 0);

  // Auto-dismiss timeout
  const dom2 = makeMockDom();
  let autoDone = 0;
  const handle2 = showSuperFirstLoadNotice({
    container: dom2.container,
    document: dom2.doc,
    window: dom2.win,
    storage: makeMemoryStorage(),
    title: "Timeout Test",
    autoDismissMs: 15,
    onDone: () => {
      autoDone += 1;
    },
  });
  await new Promise((r) => setTimeout(r, 45));
  assert.equal(handle2.dismissed, true);
  assert.equal(autoDone, 1);
  assert.equal(dom2.container.children.length, 0);
  assert.equal(dom2.win.pendingRafCount(), 0);
});

test("showWebNoticeToast renders controls, respects Don't show again, invokes Credits & Licenses, and auto-dismisses (oracle: website banner toast contract)", async () => {
  const sha = "c".repeat(40);
  const vsha = "d".repeat(40);
  const sourceUrl = `https://github.com/developing-today/code/tree/${sha}/pkgs/id/apps/chip8`;
  const vendorUrl = `https://github.com/developing-today-vendored/chip8Archive/tree/${vsha}`;

  // Hidden fast-path
  const hiddenDom = makeMockDom();
  const hiddenHandle = showWebNoticeToast({
    container: hiddenDom.container,
    document: hiddenDom.doc,
    storage: makeMemoryStorage({ [HIDE_FIRST_LOAD_NOTICE_KEY]: "1" }),
    title: "Hidden",
  });
  assert.equal(hiddenHandle.element, null);
  assert.equal(hiddenHandle.dismissed, true);
  assert.equal(hiddenDom.container.children.length, 0);

  // Dismiss button does NOT set storage flag
  const dom1 = makeMockDom();
  const st1 = makeMemoryStorage();
  const h1 = showWebNoticeToast({
    container: dom1.container,
    document: dom1.doc,
    storage: st1,
    title: "CHIP-8",
    license: "MIT OR Apache-2.0",
    author: "developing.today LLC & contributors",
    copyright: "Copyright developing.today LLC & contributors to the project.",
    sourceUrl,
    vendorUrl,
    autoDismissMs: 60000,
  });
  assert.equal(h1.element.getAttribute("role"), "status");
  assert.equal(h1.element.getAttribute("data-first-load-notice"), "web-toast");
  const linksBox = findAll(h1.element, (n) => n.className === "id-first-load-links")[0];
  assert.equal(linksBox.children[0].children[1].getAttribute("href"), sourceUrl);
  assert.equal(linksBox.children[1].children[1].getAttribute("href"), vendorUrl);

  const dismissBtn = findAll(h1.element, (n) => n.getAttribute?.("data-action") === "dismiss")[0];
  dismissBtn.dispatch("click");
  assert.equal(h1.dismissed, true);
  assert.equal(dom1.container.children.length, 0);
  assert.equal(isFirstLoadNoticeHidden(st1), false);

  // Don't show again button sets storage flag and invokes onHideChange
  const dom2 = makeMockDom();
  const st2 = makeMemoryStorage();
  let hideNotified = false;
  const h2 = showWebNoticeToast({
    container: dom2.container,
    document: dom2.doc,
    storage: st2,
    title: "CHIP-8",
    autoDismissMs: 60000,
    onHideChange: (v) => {
      hideNotified = v;
    },
  });
  const dontShowBtn = findAll(h2.element, (n) => n.getAttribute?.("data-action") === "dont-show-again")[0];
  dontShowBtn.dispatch("click");
  assert.equal(h2.dismissed, true);
  assert.equal(isFirstLoadNoticeHidden(st2), true);
  assert.equal(hideNotified, true);

  // Credits & Licenses button dismisses and invokes onOpenNotices
  const dom3 = makeMockDom();
  let openedNotices = 0;
  const h3 = showWebNoticeToast({
    container: dom3.container,
    document: dom3.doc,
    storage: makeMemoryStorage(),
    title: "CHIP-8",
    autoDismissMs: 60000,
    onOpenNotices: () => {
      openedNotices += 1;
    },
  });
  const creditsBtn = findAll(h3.element, (n) => n.getAttribute?.("data-action") === "open-notices")[0];
  creditsBtn.dispatch("click");
  assert.equal(h3.dismissed, true);
  assert.equal(openedNotices, 1);

  // Auto-dismiss timeout
  const dom4 = makeMockDom();
  const h4 = showWebNoticeToast({
    container: dom4.container,
    document: dom4.doc,
    storage: makeMemoryStorage(),
    title: "Auto",
    autoDismissMs: 15,
  });
  await new Promise((r) => setTimeout(r, 45));
  assert.equal(h4.dismissed, true);
  assert.equal(dom4.container.children.length, 0);
});

test("showSuperFirstLoadNotice gamepad polling is edge-triggered: button held on frame 1 does not dismiss until a new press (oracle: Tier 5 #7)", () => {
  const { doc, win, container } = makeMockDom();
  let doneCount = 0;
  // Simulate button 0 already held when the cabinet notice mounts.
  win.setGamepads([{ buttons: [{ pressed: true, value: 1 }, { pressed: false, value: 0 }] }]);
  const handle = showSuperFirstLoadNotice({
    container,
    document: doc,
    window: win,
    storage: makeMemoryStorage(),
    title: "Held Button Test",
    autoDismissMs: 60000,
    onDone: () => {
      doneCount += 1;
    },
  });

  // Frame 1: held button baseline captured; must NOT dismiss.
  win.stepRaf();
  assert.equal(handle.dismissed, false);
  assert.equal(doneCount, 0);

  // Frame 2: button 0 remains held; still must NOT dismiss.
  win.stepRaf();
  assert.equal(handle.dismissed, false);
  assert.equal(doneCount, 0);

  // Frame 3: button 0 released; still must NOT dismiss.
  win.setGamepads([{ buttons: [{ pressed: false, value: 0 }, { pressed: false, value: 0 }] }]);
  win.stepRaf();
  assert.equal(handle.dismissed, false);
  assert.equal(doneCount, 0);

  // Frame 4: button 0 pressed again (rising edge) -> dismisses immediately.
  win.setGamepads([{ buttons: [{ pressed: true, value: 1 }, { pressed: false, value: 0 }] }]);
  win.stepRaf();
  assert.equal(handle.dismissed, true);
  assert.equal(doneCount, 1);
  assert.equal(win.pendingRafCount(), 0);
});

test("showSuperFirstLoadNotice and showWebNoticeToast render clickable licenseUrl links (explicit, commit-pinned default, SPDX default) and reject unsafe URLs (oracle: Round 7 G2A)", () => {
  const sha = "e".repeat(40);
  const dtSourceUrl = `https://github.com/developing-today/code/tree/${sha}/pkgs/id/apps/chess`;
  const externalSourceUrl = `https://github.com/JohnEarnest/chip8Archive/tree/${sha}`;
  const explicitLicenseUrl = "https://opensource.org/licenses/MIT";

  // 1. Explicit licenseUrl in both Super splash and web toast
  {
    const { doc, win, container } = makeMockDom();
    const handle = showSuperFirstLoadNotice({
      container,
      document: doc,
      window: win,
      storage: makeMemoryStorage(),
      title: "Chess",
      license: "MIT",
      licenseUrl: explicitLicenseUrl,
      sourceUrl: dtSourceUrl,
      autoDismissMs: 60000,
    });
    const licLink = findAll(handle.element, (n) => n.getAttribute?.("data-notice-link") === "license")[0];
    assert.ok(licLink, "expected <a data-notice-link='license'> in Super splash");
    assert.equal(licLink.tagName, "A");
    assert.equal(licLink.getAttribute("href"), explicitLicenseUrl);
    assert.equal(licLink.getAttribute("target"), "_blank");
    assert.equal(licLink.getAttribute("rel"), "noopener noreferrer");
    assert.equal(licLink.textContent, "MIT");

    // Clicking the license link itself should not prematurely dismiss the overlay
    win.dispatch("pointerdown", { type: "pointerdown", target: licLink });
    assert.equal(handle.dismissed, false);

    // Pressing any key still dismisses immediately
    win.dispatch("keydown", { type: "keydown", target: licLink });
    assert.equal(handle.dismissed, true);
  }

  {
    const { doc, container } = makeMockDom();
    const handle = showWebNoticeToast({
      container,
      document: doc,
      storage: makeMemoryStorage(),
      title: "Chess",
      license: "MIT",
      licenseUrl: explicitLicenseUrl,
      sourceUrl: dtSourceUrl,
      autoDismissMs: 60000,
    });
    const licLink = findAll(handle.element, (n) => n.getAttribute?.("data-notice-link") === "license")[0];
    assert.ok(licLink, "expected <a data-notice-link='license'> in web toast");
    assert.equal(licLink.getAttribute("href"), explicitLicenseUrl);
    const creditsBtn = findAll(handle.element, (n) => n.getAttribute?.("data-action") === "open-notices")[0];
    assert.ok(creditsBtn, "Credits & Licenses button must remain present");
    handle.dismiss();
  }

  // 2. Derived commit-pinned license URL when sourceUrl is developing-today/code
  {
    const { doc, win, container } = makeMockDom();
    const handle = showSuperFirstLoadNotice({
      container,
      document: doc,
      window: win,
      storage: makeMemoryStorage(),
      title: "Chess",
      license: "MIT OR Apache-2.0",
      sourceUrl: dtSourceUrl,
      autoDismissMs: 60000,
    });
    const licLink = findAll(handle.element, (n) => n.getAttribute?.("data-notice-link") === "license")[0];
    assert.ok(licLink);
    assert.equal(
      licLink.getAttribute("href"),
      `https://github.com/developing-today/code/blob/${sha}/LICENSE-MIT`,
    );
    handle.dismiss();
  }

  // 3. Derived SPDX URL when sourceUrl is external or absent
  {
    const { doc, container } = makeMockDom();
    const handle = showWebNoticeToast({
      container,
      document: doc,
      storage: makeMemoryStorage(),
      title: "Octojam",
      license: "CC0-1.0",
      sourceUrl: externalSourceUrl,
      autoDismissMs: 60000,
    });
    const licLink = findAll(handle.element, (n) => n.getAttribute?.("data-notice-link") === "license")[0];
    assert.ok(licLink);
    assert.equal(licLink.getAttribute("href"), "https://spdx.org/licenses/CC0-1.0.html");
    handle.dismiss();
  }

  // 4. Reject javascript: and data: in licenseUrl (no license anchor rendered)
  for (const badUrl of ["javascript:alert(1)", "data:text/html,<script>alert(1)</script>"]) {
    const domSuper = makeMockDom();
    const hSuper = showSuperFirstLoadNotice({
      container: domSuper.container,
      document: domSuper.doc,
      window: domSuper.win,
      storage: makeMemoryStorage(),
      title: "Bad License URL",
      license: "MIT",
      licenseUrl: badUrl,
      autoDismissMs: 60000,
    });
    assert.equal(
      findAll(hSuper.element, (n) => n.getAttribute?.("data-notice-link") === "license").length,
      0,
      `Super splash must reject ${badUrl}`,
    );
    hSuper.dismiss();

    const domToast = makeMockDom();
    const hToast = showWebNoticeToast({
      container: domToast.container,
      document: domToast.doc,
      storage: makeMemoryStorage(),
      title: "Bad License URL",
      license: "MIT",
      licenseUrl: badUrl,
      autoDismissMs: 60000,
    });
    assert.equal(
      findAll(hToast.element, (n) => n.getAttribute?.("data-notice-link") === "license").length,
      0,
      `Web toast must reject ${badUrl}`,
    );
    hToast.dismiss();
  }
});

