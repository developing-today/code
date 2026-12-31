import test from "node:test";
import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

import {
  createControllerPad,
  diffKeySets,
  getControllerLayout,
  mapStandardGamepadState,
} from "../../system/controller-pad.mjs";
import { defaultRegistry } from "../system-registry.mjs";

const here = path.dirname(fileURLToPath(import.meta.url));
const controllerPadPath = path.resolve(here, "../../system/controller-pad.mjs");

function createMockDoc() {
  class MockElement {
    constructor(tag) {
      this.tagName = tag.toUpperCase();
      this.className = "";
      this.type = "";
      this.attributes = new Map();
      this.children = [];
      this.listeners = new Map();
      this._text = "";
      this.capturedPointers = new Set();
    }
    set innerHTML(_v) {
      throw new Error("SECURITY VIOLATION: innerHTML must never be used in controller-pad.mjs");
    }
    set outerHTML(_v) {
      throw new Error("SECURITY VIOLATION: outerHTML must never be used in controller-pad.mjs");
    }
    insertAdjacentHTML() {
      throw new Error("SECURITY VIOLATION: insertAdjacentHTML must never be used");
    }
    get textContent() {
      if (this.children.length === 0) return this._text;
      return this._text + this.children.map((c) => c.textContent).join("");
    }
    set textContent(v) {
      this._text = String(v ?? "");
      this.children = [];
    }
    setAttribute(k, v) {
      this.attributes.set(k, String(v));
    }
    getAttribute(k) {
      return this.attributes.has(k) ? this.attributes.get(k) : null;
    }
    appendChild(child) {
      this.children.push(child);
      return child;
    }
    replaceChildren(...nodes) {
      this.children = [...nodes];
    }
    setPointerCapture(pid) {
      this.capturedPointers.add(pid);
    }
    hasPointerCapture(pid) {
      return this.capturedPointers.has(pid);
    }
    addEventListener(type, fn) {
      if (!this.listeners.has(type)) this.listeners.set(type, []);
      this.listeners.get(type).push(fn);
    }
    dispatch(type, event = {}) {
      for (const fn of this.listeners.get(type) || []) {
        fn(event);
      }
    }
    findAll(pred, acc = []) {
      if (pred(this)) acc.push(this);
      for (const c of this.children) c.findAll(pred, acc);
      return acc;
    }
  }
  return {
    createElement(tag) {
      return new MockElement(tag);
    },
  };
}

test("F2 getControllerLayout adapts cleanly across all 25 registered VMs plus Roc apps (oracle: R6 F2 system-adaptive controller layouts)", () => {
  const systems = defaultRegistry.list();
  assert.equal(systems.length, 25);

  for (const sys of systems) {
    const layout = getControllerLayout(sys);
    assert.equal(layout.systemId, sys.systemId);
    assert.ok(layout.legend.length > 0, `expected legend for ${sys.systemId}`);
    if (["chip8", "superchip", "xochip"].includes(sys.systemId)) {
      assert.equal(layout.kind, "hex-keypad");
      assert.equal(layout.hexKeys.length, 16);
    } else if (["zmachine", "glulx"].includes(sys.systemId)) {
      assert.equal(layout.kind, "keyboard-text");
      assert.ok(layout.quickCommands.includes("look"));
      assert.ok(layout.quickCommands.includes("inventory"));
    } else {
      assert.equal(layout.kind, "gamepad");
      assert.equal(layout.dpad.length, 4);
      assert.ok(layout.face.length >= 2);
    }
  }

  // Verify SNES / PSX / N64 get 4 face + L/R shoulder buttons
  const snes = getControllerLayout(defaultRegistry.get("snes"));
  assert.equal(snes.face.length, 4);
  assert.equal(snes.shoulders.length, 2);

  // Verify NES / GB get 2 face + Start/Select
  const nes = getControllerLayout(defaultRegistry.get("nes"));
  assert.equal(nes.face.length, 2);
  assert.equal(nes.system.length, 2);

  // Verify source has strictly zero innerHTML / outerHTML / insertAdjacentHTML
  const src = fs.readFileSync(controllerPadPath, "utf8");
  assert.doesNotMatch(src, /\.innerHTML\b/);
  assert.doesNotMatch(src, /\.outerHTML\b/);
  assert.doesNotMatch(src, /insertAdjacentHTML/);
});

test("F2 createControllerPad handles multi-touch pointer events, text quick-commands, setPressedKeys, and system switching without stuck keys (oracle: R6 F2 multi-touch & lifecycle)", () => {
  const doc = createMockDoc();
  const mount = doc.createElement("section");
  const events = [];

  const pad = createControllerPad({
    mount,
    systemDescriptor: defaultRegistry.get("nes"),
    doc,
    onKeyDown: (k) => events.push(["down", k]),
    onKeyUp: (k) => events.push(["up", k]),
    onTextCommand: (cmd) => events.push(["text", cmd]),
  });

  const rightBtn = mount.findAll((el) => el.getAttribute("data-cpad-key") === "ArrowRight")[0];
  const aBtn = mount.findAll((el) => el.getAttribute("data-cpad-key") === "x")[0];
  assert.ok(rightBtn && aBtn);

  // Simultaneous multi-touch: pointer 1 holds D-pad Right, pointer 2 presses Jump (A/x)
  rightBtn.dispatch("pointerdown", { pointerId: 1 });
  aBtn.dispatch("pointerdown", { pointerId: 2 });
  assert.equal(rightBtn.getAttribute("data-pressed"), "true");
  assert.equal(aBtn.getAttribute("data-pressed"), "true");

  // Releasing pointer 2 releases 'x' while pointer 1 keeps 'ArrowRight' held
  aBtn.dispatch("pointerup", { pointerId: 2 });
  assert.equal(aBtn.getAttribute("data-pressed"), "false");
  assert.equal(rightBtn.getAttribute("data-pressed"), "true");

  // Switching system auto-releases held pointer keys (no stuck keys!)
  pad.setSystem(defaultRegistry.get("zmachine"));
  assert.deepEqual(events, [
    ["down", "ArrowRight"],
    ["down", "x"],
    ["up", "x"],
    ["up", "ArrowRight"],
  ]);

  // Quick-command pill in Z-Machine calls onTextCommand
  const lookPill = mount.findAll((el) => el.getAttribute("data-cpad-command") === "look")[0];
  assert.ok(lookPill);
  lookPill.dispatch("click");
  assert.deepEqual(events[events.length - 1], ["text", "look"]);

  // Switch to CHIP-8 -> 16 hex buttons rendered, external setPressedKeys highlights matching button
  pad.setSystem(defaultRegistry.get("chip8"));
  const hexBtns = mount.findAll((el) => el.className.includes("cpad-hex-btn"));
  assert.equal(hexBtns.length, 16);
  pad.setPressedKeys(new Set(["5"]));
  const key5 = mount.findAll((el) => el.getAttribute("data-cpad-key") === "5")[0];
  assert.equal(key5.getAttribute("data-pressed"), "true");

  pad.destroy();
  assert.equal(mount.children.length, 0);
});

test("F2 Web Gamepad API polling applies axis deadzone and emits edge-triggered keyDown/keyUp diffs (oracle: R6 F2 Web Gamepad API)", () => {
  const doc = createMockDoc();
  const mount = doc.createElement("section");
  const events = [];

  let mockPad = {
    axes: [0.1, -0.2], // inside 0.35 deadzone -> ignored
    buttons: Array.from({ length: 16 }, () => ({ pressed: false, value: 0 })),
  };

  const pad = createControllerPad({
    mount,
    systemDescriptor: defaultRegistry.get("snes"),
    doc,
    navigatorObj: { getGamepads: () => [mockPad] },
    onKeyDown: (k) => events.push(["down", k]),
    onKeyUp: (k) => events.push(["up", k]),
  });

  // Poll 1: inside deadzone -> no keys pressed
  const r1 = pad.pollGamepads();
  assert.equal(r1.connected, 1);
  assert.deepEqual(r1.pressed, []);
  assert.deepEqual(events, []);

  // Poll 2: push stick right (0.8) + press A (button 0) + L (button 4)
  mockPad = {
    axes: [0.8, 0],
    buttons: Array.from({ length: 16 }, (_, i) => ({
      pressed: i === 0 || i === 4,
      value: i === 0 || i === 4 ? 1 : 0,
    })),
  };
  const r2 = pad.pollGamepads();
  assert.deepEqual(r2.pressed.sort(), ["ArrowRight", "q", "x"]);

  // Poll 3: steady state -> zero duplicate edge events
  const r3 = pad.pollGamepads();
  assert.deepEqual(r3.pressed, []);
  assert.deepEqual(r3.released, []);

  // Poll 4: release stick + buttons -> edge-triggered keyUp
  mockPad = {
    axes: [0, 0],
    buttons: Array.from({ length: 16 }, () => ({ pressed: false, value: 0 })),
  };
  const r4 = pad.pollGamepads();
  assert.deepEqual(r4.released.sort(), ["ArrowRight", "q", "x"]);

  // Pure helper unit check
  const hexKeys = mapStandardGamepadState(
    { axes: [0, -0.9], buttons: [{ pressed: true, value: 1 }] },
    getControllerLayout(defaultRegistry.get("chip8")),
  );
  assert.equal(hexKeys.has("2"), true);
  assert.equal(hexKeys.has("5"), true);

  assert.deepEqual(diffKeySets(new Set(["a", "b"]), new Set(["b", "c"])), {
    pressed: ["c"],
    released: ["a"],
  });

  pad.destroy();
});

test("F2 regression (C2-D1): touch/gamepad hold + keyboard tap + gamepad disconnect or setSystem() releases cleanly with zero stuck keys (oracle: M1 Challenger 2 D1)", () => {
  const doc = createMockDoc();
  const mount = doc.createElement("section");
  const pressedKeys = new Set();
  const keyboardPressedKeys = new Set();

  let mockGamepads = [
    {
      axes: [0.8, 0], // ArrowRight held via gamepad stick
      buttons: Array.from({ length: 16 }, () => ({ pressed: false, value: 0 })),
    },
  ];

  const pad = createControllerPad({
    mount,
    systemDescriptor: defaultRegistry.get("nes"),
    doc,
    navigatorObj: { getGamepads: () => mockGamepads },
    onKeyDown: (k) => pressedKeys.add(k),
    onKeyUp: (k) => pressedKeys.delete(k),
  });

  // 1. Gamepad holds ArrowRight
  pad.pollGamepads();
  assert.equal(pressedKeys.has("ArrowRight"), true);

  // 2. User taps keyboard 'z' while gamepad holds ArrowRight (keyboardPressedKeys only!)
  keyboardPressedKeys.add("z");
  pressedKeys.add("z");
  pad.setPressedKeys(keyboardPressedKeys);
  keyboardPressedKeys.delete("z");
  pressedKeys.delete("z");
  pad.setPressedKeys(keyboardPressedKeys);

  // 3. Gamepad disconnects ([null]) -> ArrowRight MUST be released (zero stuck keys)
  mockGamepads = [null];
  pad.pollGamepads();
  assert.equal(pressedKeys.has("ArrowRight"), false, "ArrowRight must not stick after gamepad disconnect");

  // 4. Touch hold + even if externalPressedKeys had stale key + setSystem() -> MUST release cleanly
  const rightBtn = mount.findAll((el) => el.getAttribute("data-cpad-key") === "ArrowRight")[0];
  assert.ok(rightBtn);
  rightBtn.dispatch("pointerdown", { pointerId: 7 });
  assert.equal(pressedKeys.has("ArrowRight"), true);
  // Even if caller passed a stale set containing ArrowRight, setSystem() clears externalPressedKeys first
  pad.setPressedKeys(new Set(["ArrowRight"]));
  pad.setSystem(defaultRegistry.get("snes"));
  assert.equal(pressedKeys.has("ArrowRight"), false, "ArrowRight must not stick after setSystem()");

  // 5. Touch hold + stale externalPressedKeys + destroy() -> MUST release cleanly
  const snesRightBtn = mount.findAll((el) => el.getAttribute("data-cpad-key") === "ArrowRight")[0];
  assert.ok(snesRightBtn);
  snesRightBtn.dispatch("pointerdown", { pointerId: 9 });
  assert.equal(pressedKeys.has("ArrowRight"), true);
  pad.setPressedKeys(new Set(["ArrowRight"]));
  pad.destroy();
  assert.equal(pressedKeys.has("ArrowRight"), false, "ArrowRight must not stick after destroy()");
});

