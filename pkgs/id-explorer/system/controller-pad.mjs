/**
 * Built-In Interactive User Controller (/try/system/controller-pad.mjs).
 *
 * Pure ES module with zero DOM globals required at import time.
 * Uses `createElement` + `textContent` / `setAttribute` exclusively (zero `innerHTML`).
 *
 * Supports:
 * - System-adaptive layouts keyed by `systemDescriptor.capabilities.input` and `systemId`:
 *   - CHIP-8 family (`hex-keypad`): 4x4 tactile hex grid with keyboard hints.
 *   - Interactive fiction (`keyboard-text`): quick-command pills (`look`, `inventory`, ...).
 *   - Gamepad consoles & Roc apps: D-pad + system-appropriate face/shoulder/Start/Select buttons
 *     with visible keyboard-mapping legend.
 * - Multi-touch pointer tracking (`pointerdown`/`pointerup`/`pointercancel`/`pointerleave`).
 * - Web Gamepad API (`navigator.getGamepads()`) polling with axis deadzone and edge-triggered diffs.
 */

const GAMEPAD_AXIS_DEADZONE = 0.35;

const HEX_KEYPAD_BUTTONS = Object.freeze([
  { label: "1", key: "1", hint: "1" },
  { label: "2", key: "2", hint: "2" },
  { label: "3", key: "3", hint: "3" },
  { label: "C", key: "c", hint: "4" },
  { label: "4", key: "4", hint: "Q" },
  { label: "5", key: "5", hint: "W" },
  { label: "6", key: "6", hint: "E" },
  { label: "D", key: "d", hint: "R" },
  { label: "7", key: "7", hint: "A" },
  { label: "8", key: "8", hint: "S" },
  { label: "9", key: "9", hint: "D" },
  { label: "E", key: "e", hint: "F" },
  { label: "A", key: "a", hint: "Z" },
  { label: "0", key: "0", hint: "X" },
  { label: "B", key: "b", hint: "C" },
  { label: "F", key: "f", hint: "V" },
]);

const TEXT_QUICK_COMMANDS = Object.freeze([
  "look",
  "inventory",
  "north",
  "south",
  "east",
  "west",
  "help",
]);

const DPAD_BUTTONS = Object.freeze([
  { id: "up", label: "▲", ariaLabel: "Up", key: "ArrowUp", hint: "↑" },
  { id: "left", label: "◀", ariaLabel: "Left", key: "ArrowLeft", hint: "←" },
  { id: "right", label: "▶", ariaLabel: "Right", key: "ArrowRight", hint: "→" },
  { id: "down", label: "▼", ariaLabel: "Down", key: "ArrowDown", hint: "↓" },
]);

const FACE_PROFILES = Object.freeze({
  twoButton: Object.freeze({
    shoulders: [],
    system: [{ label: "Start", key: "Enter", hint: "Enter" }],
    face: [
      { label: "B", key: "z", hint: "Z" },
      { label: "A", key: "x", hint: "X" },
    ],
  }),
  eightButton: Object.freeze({
    shoulders: [],
    system: [
      { label: "Select", key: "Shift", hint: "Shift" },
      { label: "Start", key: "Enter", hint: "Enter" },
    ],
    face: [
      { label: "B", key: "z", hint: "Z" },
      { label: "A", key: "x", hint: "X" },
    ],
  }),
  tenButton: Object.freeze({
    shoulders: [
      { label: "L", key: "q", hint: "Q" },
      { label: "R", key: "w", hint: "W" },
    ],
    system: [
      { label: "Select", key: "Shift", hint: "Shift" },
      { label: "Start", key: "Enter", hint: "Enter" },
    ],
    face: [
      { label: "B", key: "z", hint: "Z" },
      { label: "A", key: "x", hint: "X" },
    ],
  }),
  genesis: Object.freeze({
    shoulders: [],
    system: [{ label: "Start", key: "Enter", hint: "Enter" }],
    face: [
      { label: "A", key: "a", hint: "A" },
      { label: "B", key: "z", hint: "Z" },
      { label: "C", key: "x", hint: "X" },
    ],
  }),
  twelvePlus: Object.freeze({
    shoulders: [
      { label: "L", key: "q", hint: "Q" },
      { label: "R", key: "w", hint: "W" },
    ],
    system: [
      { label: "Select", key: "Shift", hint: "Shift" },
      { label: "Start", key: "Enter", hint: "Enter" },
    ],
    face: [
      { label: "Y", key: "a", hint: "A" },
      { label: "X", key: "s", hint: "S" },
      { label: "B", key: "z", hint: "Z" },
      { label: "A", key: "x", hint: "X" },
    ],
  }),
});

const TWO_BUTTON_SYSTEMS = new Set([
  "wasm4",
  "pico8",
  "liko12",
  "lowres-nx",
  "makecode-arcade",
  "vircon32",
  "zzt",
  "roc",
]);
const EIGHT_BUTTON_SYSTEMS = new Set([
  "nes",
  "gb",
  "gbc",
  "microw8",
  "dos",
  "uxn",
  "tic80",
  "pyxel",
]);
const TEN_BUTTON_SYSTEMS = new Set(["gba"]);
const TWELVE_PLUS_SYSTEMS = new Set(["snes", "psx", "n64"]);

/**
 * Determine the adaptive controller layout for a registered system descriptor.
 *
 * @param {object | null | undefined} systemDescriptor
 */
export function getControllerLayout(systemDescriptor) {
  const systemId =
    typeof systemDescriptor?.systemId === "string" && systemDescriptor.systemId.trim()
      ? systemDescriptor.systemId.trim().toLowerCase()
      : "gamepad";
  const displayName =
    typeof systemDescriptor?.displayName === "string" && systemDescriptor.displayName.trim()
      ? systemDescriptor.displayName.trim()
      : systemId.toUpperCase();
  const inputs = Array.isArray(systemDescriptor?.capabilities?.input)
    ? systemDescriptor.capabilities.input.map((v) => String(v).toLowerCase())
    : [];

  if (
    inputs.includes("hex-keypad") ||
    systemId === "chip8" ||
    systemId === "superchip" ||
    systemId === "xochip"
  ) {
    return {
      kind: "hex-keypad",
      systemId,
      title: `${displayName} 4×4 Hex Keypad`,
      dpad: null,
      shoulders: [],
      system: [],
      face: [],
      hexKeys: HEX_KEYPAD_BUTTONS,
      quickCommands: null,
      legend: [
        "1-4 → 1 2 3 C",
        "Q-R → 4 5 6 D",
        "A-F → 7 8 9 E",
        "Z-V → A 0 B F",
        "Arrows → 2/8/4/6",
      ],
    };
  }

  if (
    inputs.includes("keyboard-text") ||
    systemId === "zmachine" ||
    systemId === "glulx"
  ) {
    return {
      kind: "keyboard-text",
      systemId,
      title: `${displayName} Quick Commands`,
      dpad: null,
      shoulders: [],
      system: [],
      face: [],
      hexKeys: null,
      quickCommands: TEXT_QUICK_COMMANDS,
      legend: ["Click a command pill or type below and press Enter"],
    };
  }

  let profile = FACE_PROFILES.eightButton;
  if (systemId === "genesis") {
    profile = FACE_PROFILES.genesis;
  } else if (
    TWELVE_PLUS_SYSTEMS.has(systemId) ||
    inputs.includes("gamepad-12") ||
    inputs.includes("gamepad-14")
  ) {
    profile = FACE_PROFILES.twelvePlus;
  } else if (TEN_BUTTON_SYSTEMS.has(systemId) || inputs.includes("gamepad-10")) {
    profile = FACE_PROFILES.tenButton;
  } else if (EIGHT_BUTTON_SYSTEMS.has(systemId) || inputs.includes("gamepad-8")) {
    profile = FACE_PROFILES.eightButton;
  } else if (
    TWO_BUTTON_SYSTEMS.has(systemId) ||
    inputs.includes("gamepad-2") ||
    inputs.includes("gamepad-1") ||
    inputs.includes("gamepad-4")
  ) {
    profile = FACE_PROFILES.twoButton;
  }

  const legend = ["Arrows = D-Pad"];
  for (const b of [...profile.face, ...profile.shoulders, ...profile.system]) {
    legend.push(`${b.hint} = ${b.label}`);
  }
  if (inputs.includes("mouse") || inputs.includes("pointer")) {
    legend.push("Pointer/Mouse on screen");
  }

  return {
    kind: "gamepad",
    systemId,
    title: `${displayName} Controller`,
    dpad: DPAD_BUTTONS,
    shoulders: profile.shoulders,
    system: profile.system,
    face: profile.face,
    hexKeys: null,
    quickCommands: null,
    legend,
  };
}

/**
 * Map a Web Gamepad API snapshot (`{ axes, buttons }`) to a `Set<string>` of
 * adapter key identifiers for the active controller layout.
 *
 * @param {{ axes?: number[], buttons?: Array<{ pressed?: boolean, value?: number }> } | null} gamepad
 * @param {ReturnType<typeof getControllerLayout>} layout
 * @returns {Set<string>}
 */
export function mapStandardGamepadState(gamepad, layout) {
  const keys = new Set();
  if (!gamepad || typeof gamepad !== "object" || gamepad.connected === false) return keys;
  const axes = Array.isArray(gamepad.axes) ? gamepad.axes : [];
  const buttons = Array.isArray(gamepad.buttons) ? gamepad.buttons : [];
  const isPressed = (idx) => {
    const b = buttons[idx];
    if (!b) return false;
    return b.pressed === true || (typeof b.value === "number" && b.value > 0.5);
  };

  const axX = typeof axes[0] === "number" && Number.isFinite(axes[0]) ? axes[0] : 0;
  const axY = typeof axes[1] === "number" && Number.isFinite(axes[1]) ? axes[1] : 0;

  const up = axY < -GAMEPAD_AXIS_DEADZONE || isPressed(12);
  const down = axY > GAMEPAD_AXIS_DEADZONE || isPressed(13);
  const left = axX < -GAMEPAD_AXIS_DEADZONE || isPressed(14);
  const right = axX > GAMEPAD_AXIS_DEADZONE || isPressed(15);

  if (layout?.kind === "hex-keypad") {
    if (up) keys.add("2");
    if (down) keys.add("8");
    if (left) keys.add("4");
    if (right) keys.add("6");
    if (isPressed(0)) keys.add("5");
    if (isPressed(1)) keys.add("a");
    if (isPressed(2)) keys.add("b");
    if (isPressed(3)) keys.add("c");
    if (isPressed(8)) keys.add("0");
    if (isPressed(9)) keys.add("1");
    return keys;
  }

  if (layout?.kind === "keyboard-text") {
    return keys;
  }

  if (up) keys.add("ArrowUp");
  if (down) keys.add("ArrowDown");
  if (left) keys.add("ArrowLeft");
  if (right) keys.add("ArrowRight");

  if (isPressed(0)) keys.add("x"); // A / Cross
  if (isPressed(1)) keys.add("z"); // B / Circle
  if (isPressed(2)) keys.add("a"); // X / Square
  if (isPressed(3)) keys.add("s"); // Y / Triangle
  if (isPressed(4)) keys.add("q"); // L1
  if (isPressed(5)) keys.add("w"); // R1
  if (isPressed(8)) keys.add("Shift"); // Select / Back
  if (isPressed(9)) keys.add("Enter"); // Start

  return keys;
}

/**
 * Compute edge-triggered keyDown and keyUp transitions between two key sets.
 *
 * @param {Set<string>} prevKeys
 * @param {Set<string>} nextKeys
 * @returns {{ pressed: string[], released: string[] }}
 */
export function diffKeySets(prevKeys, nextKeys) {
  const pressed = [];
  const released = [];
  for (const k of nextKeys) {
    if (!prevKeys.has(k)) pressed.push(k);
  }
  for (const k of prevKeys) {
    if (!nextKeys.has(k)) released.push(k);
  }
  return { pressed, released };
}

/**
 * Create and mount the interactive built-in user controller.
 *
 * Contract:
 * `createControllerPad({ mount, systemDescriptor, onKeyDown, onKeyUp, onTextCommand })`
 * -> `{ setSystem(systemDescriptor), setPressedKeys(Set<string>), pollGamepads(), getLayout(), destroy() }`
 */
export function createControllerPad({
  mount,
  systemDescriptor = null,
  onKeyDown = null,
  onKeyUp = null,
  onTextCommand = null,
  doc = typeof document !== "undefined" ? document : null,
  navigatorObj = typeof navigator !== "undefined" ? navigator : null,
} = {}) {
  let currentDescriptor = systemDescriptor;
  let currentLayout = getControllerLayout(systemDescriptor);
  let destroyed = false;

  /** @type {Map<string, Set<HTMLElement>>} */
  const buttonsByKey = new Map();
  /** @type {Map<number | string, string>} */
  const activePointers = new Map();
  /** @type {Set<string>} */
  let externalPressedKeys = new Set();
  /** @type {Set<string>} */
  let gamepadPressedKeys = new Set();
  /** @type {HTMLElement | null} */
  let gamepadBadgeEl = null;

  function registerKeyButton(key, el) {
    if (!buttonsByKey.has(key)) buttonsByKey.set(key, new Set());
    buttonsByKey.get(key).add(el);
  }

  function isKeyHeldByPointer(key) {
    for (const heldKey of activePointers.values()) {
      if (heldKey === key) return true;
    }
    return false;
  }

  function syncButtonHighlights() {
    for (const [key, els] of buttonsByKey.entries()) {
      const active =
        externalPressedKeys.has(key) ||
        gamepadPressedKeys.has(key) ||
        isKeyHeldByPointer(key);
      for (const el of els) {
        el.setAttribute("data-pressed", active ? "true" : "false");
        el.setAttribute("aria-pressed", active ? "true" : "false");
      }
    }
  }

  function releaseAllPointers() {
    const keysToRelease = new Set(activePointers.values());
    activePointers.clear();
    for (const key of keysToRelease) {
      if (!externalPressedKeys.has(key) && !gamepadPressedKeys.has(key)) {
        onKeyUp?.(key);
      }
    }
    syncButtonHighlights();
  }

  function releaseAllGamepadKeys() {
    if (gamepadPressedKeys.size === 0) return;
    const prev = gamepadPressedKeys;
    gamepadPressedKeys = new Set();
    for (const key of prev) {
      if (!externalPressedKeys.has(key) && !isKeyHeldByPointer(key)) {
        onKeyUp?.(key);
      }
    }
    syncButtonHighlights();
  }

  function makeHoldButton({ label, ariaLabel, key, hint, className = "cpad-btn" }) {
    const btn = doc.createElement("button");
    btn.type = "button";
    btn.className = className;
    btn.setAttribute("data-cpad-key", key);
    btn.setAttribute("data-pressed", "false");
    btn.setAttribute("aria-pressed", "false");
    btn.setAttribute("aria-label", ariaLabel || `${label} (${hint})`);

    const mainSpan = doc.createElement("span");
    mainSpan.className = "cpad-btn-label";
    mainSpan.textContent = label;
    btn.appendChild(mainSpan);

    if (hint) {
      const hintSpan = doc.createElement("span");
      hintSpan.className = "cpad-btn-hint";
      hintSpan.textContent = hint;
      btn.appendChild(hintSpan);
    }

    const handleDown = (ev) => {
      if (destroyed) return;
      ev.preventDefault?.();
      const pid = ev.pointerId !== undefined ? ev.pointerId : "mouse";
      if (typeof btn.setPointerCapture === "function" && typeof ev.pointerId === "number") {
        try {
          btn.setPointerCapture(ev.pointerId);
        } catch {
          // Ignore pointer capture errors in synthetic events.
        }
      }
      if (activePointers.has(pid) && activePointers.get(pid) !== key) {
        const prevKey = activePointers.get(pid);
        activePointers.delete(pid);
        if (
          prevKey &&
          !isKeyHeldByPointer(prevKey) &&
          !externalPressedKeys.has(prevKey) &&
          !gamepadPressedKeys.has(prevKey)
        ) {
          onKeyUp?.(prevKey);
        }
      }
      const alreadyHeld = isKeyHeldByPointer(key);
      activePointers.set(pid, key);
      if (!alreadyHeld) {
        onKeyDown?.(key);
      }
      syncButtonHighlights();
    };

    const handleUp = (ev, expectedKey = null) => {
      if (destroyed) return;
      const pid = ev.pointerId !== undefined ? ev.pointerId : "mouse";
      const heldKey = activePointers.get(pid);
      if (!heldKey) return;
      if (expectedKey !== null && heldKey !== expectedKey) return;
      activePointers.delete(pid);
      if (
        !isKeyHeldByPointer(heldKey) &&
        !externalPressedKeys.has(heldKey) &&
        !gamepadPressedKeys.has(heldKey)
      ) {
        onKeyUp?.(heldKey);
      }
      syncButtonHighlights();
    };

    btn.addEventListener("pointerdown", handleDown);
    btn.addEventListener("pointerup", (ev) => handleUp(ev));
    btn.addEventListener("pointercancel", (ev) => handleUp(ev));
    btn.addEventListener("pointerleave", (ev) => {
      // Only release on pointerleave if pointer is not captured.
      if (typeof btn.hasPointerCapture === "function" && typeof ev.pointerId === "number") {
        try {
          if (btn.hasPointerCapture(ev.pointerId)) return;
        } catch {
          // ignore
        }
      }
      handleUp(ev, key);
    });

    registerKeyButton(key, btn);
    return btn;
  }

  function render() {
    if (!mount || !doc) return;
    releaseAllPointers();
    buttonsByKey.clear();

    const root = doc.createElement("div");
    root.className = "cpad-shell";
    root.setAttribute("data-cpad-kind", currentLayout.kind);
    root.setAttribute("data-cpad-system", currentLayout.systemId);

    const header = doc.createElement("div");
    header.className = "cpad-header";

    const titleEl = doc.createElement("strong");
    titleEl.className = "cpad-title";
    titleEl.textContent = currentLayout.title;
    header.appendChild(titleEl);

    gamepadBadgeEl = doc.createElement("span");
    gamepadBadgeEl.className = "cpad-gamepad-badge";
    gamepadBadgeEl.textContent = "Gamepad: none";
    header.appendChild(gamepadBadgeEl);
    root.appendChild(header);

    if (currentLayout.kind === "hex-keypad") {
      const grid = doc.createElement("div");
      grid.className = "cpad-hex-grid";
      grid.setAttribute("role", "group");
      grid.setAttribute("aria-label", "CHIP-8 4 by 4 hexadecimal keypad");
      for (const spec of currentLayout.hexKeys) {
        grid.appendChild(
          makeHoldButton({
            label: spec.label,
            ariaLabel: `Hex key ${spec.label} (keyboard ${spec.hint})`,
            key: spec.key,
            hint: spec.hint,
            className: "cpad-btn cpad-hex-btn",
          }),
        );
      }
      root.appendChild(grid);
    } else if (currentLayout.kind === "keyboard-text") {
      const pills = doc.createElement("div");
      pills.className = "cpad-text-pills";
      pills.setAttribute("role", "group");
      pills.setAttribute("aria-label", "Quick text adventure commands");
      for (const cmd of currentLayout.quickCommands) {
        const pill = doc.createElement("button");
        pill.type = "button";
        pill.className = "cpad-pill";
        pill.setAttribute("data-cpad-command", cmd);
        pill.textContent = cmd;
        pill.addEventListener("click", () => {
          if (!destroyed) onTextCommand?.(cmd);
        });
        pills.appendChild(pill);
      }
      root.appendChild(pills);
    } else {
      if (currentLayout.shoulders.length > 0) {
        const shoulderRow = doc.createElement("div");
        shoulderRow.className = "cpad-shoulders";
        for (const s of currentLayout.shoulders) {
          shoulderRow.appendChild(
            makeHoldButton({
              label: s.label,
              key: s.key,
              hint: s.hint,
              className: "cpad-btn cpad-shoulder-btn",
            }),
          );
        }
        root.appendChild(shoulderRow);
      }

      const body = doc.createElement("div");
      body.className = "cpad-gamepad-body";

      const dpad = doc.createElement("div");
      dpad.className = "cpad-dpad";
      dpad.setAttribute("role", "group");
      dpad.setAttribute("aria-label", "Directional pad");
      for (const d of currentLayout.dpad) {
        const btn = makeHoldButton({
          label: d.label,
          ariaLabel: d.ariaLabel,
          key: d.key,
          hint: d.hint,
          className: `cpad-btn cpad-dpad-btn cpad-dpad-${d.id}`,
        });
        dpad.appendChild(btn);
      }
      body.appendChild(dpad);

      if (currentLayout.system.length > 0) {
        const centerCol = doc.createElement("div");
        centerCol.className = "cpad-system-btns";
        for (const s of currentLayout.system) {
          centerCol.appendChild(
            makeHoldButton({
              label: s.label,
              key: s.key,
              hint: s.hint,
              className: "cpad-btn cpad-sys-btn",
            }),
          );
        }
        body.appendChild(centerCol);
      }

      const faceWrap = doc.createElement("div");
      faceWrap.className = "cpad-face-btns";
      faceWrap.setAttribute("role", "group");
      faceWrap.setAttribute("aria-label", "Action buttons");
      for (const f of currentLayout.face) {
        faceWrap.appendChild(
          makeHoldButton({
            label: f.label,
            key: f.key,
            hint: f.hint,
            className: "cpad-btn cpad-face-btn",
          }),
        );
      }
      body.appendChild(faceWrap);
      root.appendChild(body);
    }

    if (currentLayout.legend.length > 0) {
      const legendEl = doc.createElement("p");
      legendEl.className = "cpad-legend";
      legendEl.textContent = currentLayout.legend.join(" · ");
      root.appendChild(legendEl);
    }

    if (typeof mount.replaceChildren === "function") {
      mount.replaceChildren(root);
    } else {
      mount.children = [root];
    }
    syncButtonHighlights();
  }

  render();

  return {
    setSystem(nextDescriptor) {
      if (destroyed) return;
      externalPressedKeys.clear();
      releaseAllPointers();
      releaseAllGamepadKeys();
      currentDescriptor = nextDescriptor;
      currentLayout = getControllerLayout(nextDescriptor);
      render();
    },

    setPressedKeys(keysSet) {
      if (destroyed) return;
      externalPressedKeys = keysSet instanceof Set ? new Set(keysSet) : new Set();
      syncButtonHighlights();
    },

    releaseAll() {
      if (destroyed) return;
      externalPressedKeys.clear();
      releaseAllPointers();
      releaseAllGamepadKeys();
      syncButtonHighlights();
    },

    pollGamepads() {
      if (destroyed) return { connected: 0, pressed: [], released: [] };
      if (!navigatorObj || typeof navigatorObj.getGamepads !== "function") {
        return { connected: 0, pressed: [], released: [] };
      }
      let pads = [];
      try {
        const raw = navigatorObj.getGamepads();
        pads = raw ? Array.from(raw).filter((p) => p && p.connected !== false) : [];
      } catch {
        pads = [];
      }

      const nextKeys = new Set();
      for (const pad of pads) {
        const padKeys = mapStandardGamepadState(pad, currentLayout);
        for (const k of padKeys) nextKeys.add(k);
      }

      if (gamepadBadgeEl) {
        gamepadBadgeEl.textContent =
          pads.length > 0
            ? `Gamepad: ${pads.length} connected`
            : "Gamepad: none";
      }

      const { pressed, released } = diffKeySets(gamepadPressedKeys, nextKeys);
      gamepadPressedKeys = nextKeys;

      for (const k of pressed) {
        onKeyDown?.(k);
      }
      for (const k of released) {
        if (!externalPressedKeys.has(k) && !isKeyHeldByPointer(k)) {
          onKeyUp?.(k);
        }
      }
      if (pressed.length > 0 || released.length > 0) {
        syncButtonHighlights();
      }
      return { connected: pads.length, pressed, released };
    },

    getLayout() {
      return currentLayout;
    },

    destroy() {
      if (destroyed) return;
      externalPressedKeys.clear();
      releaseAllPointers();
      releaseAllGamepadKeys();
      destroyed = true;
      buttonsByKey.clear();
      if (mount) {
        if (typeof mount.replaceChildren === "function") {
          mount.replaceChildren();
        } else {
          mount.children = [];
        }
      }
    },
  };
}
