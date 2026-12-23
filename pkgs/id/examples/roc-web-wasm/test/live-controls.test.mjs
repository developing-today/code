// ABI reference: tests `../web/live-controls.mjs` input bindings for
// `../ABI.md` (`../platform.roc`, Web Wasm ABI v1, `web_abi_version() -> 1`,
// 14 `web_*` exports + linear `memory`; peer to `../../roc-world/ABI.md`).
import assert from "node:assert/strict";
import test from "node:test";
import { liveControls } from "../web/live-controls.mjs";

function makeTarget(rect = { left: 0, top: 0, width: 640, height: 800 }, captureThrows = false) {
  const et = new EventTarget();
  et.getBoundingClientRect = () => rect;
  et.setPointerCapture = () => {
    if (captureThrows) throw new Error("NotFoundError");
  };
  return et;
}

function withDomGlobals(fn) {
  const prevWindow = globalThis.window;
  const prevDocument = globalThis.document;
  const prevNavigator = globalThis.navigator;
  const win = new EventTarget();
  const doc = new EventTarget();
  doc.hidden = false;
  globalThis.window = win;
  globalThis.document = doc;
  try {
    Object.defineProperty(globalThis, "navigator", {
      value: { getGamepads: () => [] },
      configurable: true,
    });
  } catch {
    // Node 18 exposes navigator as a getter in some builds; skip if non-configurable.
  }
  try {
    return fn({ win, doc });
  } finally {
    globalThis.window = prevWindow;
    globalThis.document = prevDocument;
    try {
      Object.defineProperty(globalThis, "navigator", {
        value: prevNavigator,
        configurable: true,
      });
    } catch {
      // Ignore if non-configurable.
    }
  }
}

test("liveControls tolerates window-targeted keydown, zero-sized rect, pointer capture failure, and null pilot", () => {
  withDomGlobals(({ win }) => {
    let paused = 0;
    const target = makeTarget({ left: 0, top: 0, width: 0, height: 0 }, true);
    const action = makeTarget({ left: 0, top: 0, width: 80, height: 80 }, true);
    const ctrl = liveControls(target, action, {
      enabled: () => true,
      blur: () => {},
      togglePause: () => {
        paused += 1;
      },
    });

    // Dispatch keydown where target has no .matches() method (e.g., window)
    const keyEvent = new Event("keydown");
    keyEvent.code = "KeyP";
    keyEvent.repeat = false;
    win.dispatchEvent(keyEvent);
    assert.equal(paused, 1);

    // Zero-sized rect + throwing setPointerCapture should not throw or set NaN aim
    const pdown = new Event("pointerdown");
    pdown.button = 0;
    pdown.pointerId = 7;
    pdown.clientX = 100;
    pdown.clientY = 100;
    target.dispatchEvent(pdown);
    assert.equal(ctrl.sample(null), 0);

    // Action button with throwing setPointerCapture still latches fire bit (16)
    const adown = new Event("pointerdown");
    adown.button = 0;
    adown.pointerId = 8;
    action.dispatchEvent(adown);
    assert.equal(ctrl.sample(null), 16);

    ctrl.dispose();
  });
});

test("liveControls computes valid aim direction when rect and pilot are valid", () => {
  withDomGlobals(() => {
    const target = makeTarget({ left: 0, top: 0, width: 640, height: 800 }, false);
    const action = makeTarget({ left: 0, top: 0, width: 80, height: 80 }, false);
    const ctrl = liveControls(target, action, {
      enabled: () => true,
      blur: () => {},
      togglePause: () => {},
    });

    const pdown = new Event("pointerdown");
    pdown.button = 0;
    pdown.pointerId = 1;
    pdown.clientX = 400;
    pdown.clientY = 200;
    target.dispatchEvent(pdown);

    // Aim (400, 200) vs pilot (300, 300) => right (2) | up (4) = 6
    assert.equal(ctrl.sample({ x: 300, y: 300 }), 6);
    assert.equal(ctrl.sample(null), 0);

    ctrl.dispose();
  });
});
