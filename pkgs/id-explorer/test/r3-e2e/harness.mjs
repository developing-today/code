// Shared opaque-box E2E test harness for Round 3 (F1–F17).
// Provides contract module loading, DO SQLite/WebSocket mocks, W3C WASM binary
// inspection, negative WASM fixture builders, fixture loaders, and graph-pack helpers.

import assert from "node:assert/strict";
import { createHash, webcrypto } from "node:crypto";
import { existsSync, readFileSync } from "node:fs";
import { readFile } from "node:fs/promises";
import { dirname, join, resolve } from "node:path";
import { DatabaseSync } from "node:sqlite";
import { fileURLToPath, pathToFileURL } from "node:url";
import { pack as packGraph, unpack as unpackGraph } from "../../graph/pack.mjs";

const HERE = dirname(fileURLToPath(import.meta.url));
export const ID_EXPLORER_ROOT = resolve(HERE, "../..");
export const REPO_ROOT = resolve(ID_EXPLORER_ROOT, "../..");

// ---------------------------------------------------------------------------
// 1. Path & Module Helpers
// ---------------------------------------------------------------------------

export function resolveExplorerPath(relPath) {
  return resolve(ID_EXPLORER_ROOT, relPath);
}

export function fileExists(relPath) {
  return existsSync(resolveExplorerPath(relPath));
}

export async function readExplorerFile(relPath) {
  return readFile(resolveExplorerPath(relPath), "utf8");
}

export async function readExplorerBytes(relPath) {
  const buf = await readFile(resolveExplorerPath(relPath));
  return new Uint8Array(buf.buffer, buf.byteOffset, buf.byteLength);
}

/**
 * Dynamically imports a contracted module relative to pkgs/id-explorer/.
 * Throws a clear AssertionError if the file does not exist or any required export is missing.
 */
export async function loadContractModule(relPath, requiredExports = []) {
  const abs = resolveExplorerPath(relPath);
  if (!existsSync(abs)) {
    throw new assert.AssertionError({
      message: `Contract module not yet implemented: ${relPath} (expected at ${abs})`,
      operator: "fileExists",
    });
  }
  const mod = await import(pathToFileURL(abs).href);
  for (const name of requiredExports) {
    if (!(name in mod) || mod[name] === undefined) {
      throw new assert.AssertionError({
        message: `Missing contracted export "${name}" in ${relPath}. Available exports: [${Object.keys(mod).join(", ")}]`,
        operator: "hasExport",
      });
    }
  }
  return mod;
}

// ---------------------------------------------------------------------------
// 2. DO / SQLite / Store / SuperWorld / Fake DOM Helpers
// ---------------------------------------------------------------------------

function bindSqliteArg(value) {
  return value instanceof ArrayBuffer ? new Uint8Array(value) : value;
}

function convertRowBuffers(row) {
  return Object.fromEntries(
    Object.entries(row).map(([key, value]) => [
      key,
      value instanceof Uint8Array ? value.slice().buffer : value,
    ]),
  );
}

/**
 * Wraps node:sqlite DatabaseSync(':memory:') matching Catalog DO storage.sql.exec().toArray()
 * with ArrayBuffer <-> Uint8Array conversion and real BEGIN/COMMIT/ROLLBACK transactions.
 */
export function createMockCatalogDb() {
  const db = new DatabaseSync(":memory:");
  return {
    sql: {
      exec(query, ...args) {
        const bound = args.map(bindSqliteArg);
        const rows = db.prepare(query).all(...bound);
        const converted = rows.map(convertRowBuffers);
        return {
          toArray: () => converted,
          one: () => {
            if (converted.length !== 1) {
              throw new Error(`Expected 1 row, got ${converted.length}`);
            }
            return converted[0];
          },
          [Symbol.iterator]() {
            return converted[Symbol.iterator]();
          },
        };
      },
    },
    transactionSync(fn) {
      db.exec("BEGIN");
      try {
        const result = fn();
        db.exec("COMMIT");
        return result;
      } catch (error) {
        db.exec("ROLLBACK");
        throw error;
      }
    },
    close: () => db.close(),
  };
}

/**
 * Wraps node:sqlite DatabaseSync(':memory:') matching SuperWorld DO iterable sql.exec(...)
 * contract (supports multi-statement DDL with zero args, iterable cursor, toArray(), one()).
 */
export function createMockSuperWorldDb() {
  const db = new DatabaseSync(":memory:");
  return {
    sql: {
      exec(query, ...args) {
        const bound = args.map(bindSqliteArg);
        let rows = [];
        if (bound.length === 0 && /;\s*\S/.test(query.trim())) {
          db.exec(query);
        } else {
          rows = db.prepare(query).all(...bound).map(convertRowBuffers);
        }
        return {
          toArray: () => rows,
          one: () => {
            if (rows.length !== 1) {
              throw new Error(`Expected 1 row, got ${rows.length}`);
            }
            return rows[0];
          },
          [Symbol.iterator]() {
            return rows[Symbol.iterator]();
          },
        };
      },
    },
    transactionSync(fn) {
      db.exec("BEGIN");
      try {
        const result = fn();
        db.exec("COMMIT");
        return result;
      } catch (error) {
        db.exec("ROLLBACK");
        throw error;
      }
    },
    close: () => db.close(),
  };
}

/**
 * Mock Durable Object WebSocket with structuredClone attachment serialization and packet log.
 */
export function createMockWebSocket(user, opts = {}) {
  const packets = [];
  const rawPackets = [];
  const now = opts.at ?? Date.now();
  let attachment = {
    user,
    rootAdmin: Boolean(opts.rootAdmin),
    at: now,
    opened: opts.opened ?? now,
    ...(opts.attachment || {}),
  };
  let closed = false;
  let closeInfo = null;

  return {
    packets,
    rawPackets,
    get closed() {
      return closed;
    },
    get closeInfo() {
      return closeInfo;
    },
    get readyState() {
      return closed ? 3 : 1;
    },
    accept() {},
    send(data) {
      rawPackets.push(data);
      if (typeof data === "string") {
        try {
          packets.push(JSON.parse(data));
          return;
        } catch {
          // Fall through and store raw string
        }
      }
      packets.push(data);
    },
    close(code = 1000, reason = "") {
      closed = true;
      closeInfo = { code, reason };
    },
    serializeAttachment(value) {
      attachment = structuredClone(value);
    },
    deserializeAttachment() {
      return structuredClone(attachment);
    },
  };
}

export function makeActor(opts = {}) {
  const actor = {
    id: opts.id ?? (opts.admin ? "root-admin" : "test-user"),
    admin: Boolean(opts.admin),
    guest: Boolean(opts.guest),
  };
  if (opts.apiToken !== undefined) actor.apiToken = opts.apiToken;
  if (opts.scopes !== undefined) actor.scopes = [...opts.scopes];
  if (opts.email !== undefined) actor.email = opts.email;
  return actor;
}

export function makeStoreRequest(op, payload = {}, opts = {}) {
  const origin = opts.origin ?? "https://id.test";
  const method = opts.method ?? "POST";
  const contentType = opts.contentType ?? "application/json";
  const body =
    typeof payload === "string"
      ? payload
      : JSON.stringify(op !== undefined && op !== null ? { op, ...payload } : payload);
  return new Request(`${origin}/try/store/api`, {
    method,
    headers: {
      origin,
      "content-type": contentType,
      ...(opts.headers || {}),
    },
    body,
  });
}

export function makeGetStoreRequest(query = "", opts = {}) {
  const origin = opts.origin ?? "https://id.test";
  let qs = "";
  if (typeof query === "string" && query.length > 0) {
    qs = query.startsWith("?") ? query : `?${query}`;
  } else if (query && typeof query === "object") {
    const params = new URLSearchParams();
    for (const [k, v] of Object.entries(query)) {
      if (v !== undefined && v !== null) params.set(k, String(v));
    }
    const encoded = params.toString();
    if (encoded) qs = `?${encoded}`;
  }
  return new Request(`${origin}/try/store/api${qs}`, {
    method: "GET",
    headers: {
      origin,
      ...(opts.headers || {}),
    },
  });
}

/**
 * Lightweight DOM + Canvas 2D stub for headless Node testing of browser modules.
 */
export function createFakeDom() {
  const makeCtx2d = () => {
    const ops = [];
    const record =
      (op) =>
      (...args) => {
        ops.push({ op, args });
      };
    return {
      ops,
      fillStyle: "#000000",
      strokeStyle: "#000000",
      lineWidth: 1,
      lineCap: "butt",
      lineJoin: "miter",
      globalAlpha: 1,
      font: "12px sans-serif",
      textAlign: "left",
      textBaseline: "alphabetic",
      clearRect: record("clearRect"),
      fillRect: record("fillRect"),
      strokeRect: record("strokeRect"),
      beginPath: record("beginPath"),
      closePath: record("closePath"),
      moveTo: record("moveTo"),
      lineTo: record("lineTo"),
      rect: record("rect"),
      roundRect: record("roundRect"),
      arc: record("arc"),
      arcTo: record("arcTo"),
      ellipse: record("ellipse"),
      quadraticCurveTo: record("quadraticCurveTo"),
      bezierCurveTo: record("bezierCurveTo"),
      clip: record("clip"),
      fill: record("fill"),
      stroke: record("stroke"),
      fillText: record("fillText"),
      strokeText: record("strokeText"),
      measureText: (text) => ({ width: String(text).length * 7 }),
      save: record("save"),
      restore: record("restore"),
      translate: record("translate"),
      scale: record("scale"),
      rotate: record("rotate"),
      setTransform: record("setTransform"),
      setLineDash: record("setLineDash"),
      drawImage: record("drawImage"),
      createImageData: (w, h) => ({ width: w, height: h, data: new Uint8ClampedArray(w * h * 4) }),
      putImageData: record("putImageData"),
    };
  };

  class FakeElement {
    constructor(tagName) {
      this.tagName = String(tagName || "div").toUpperCase();
      this.nodeName = this.tagName;
      this.id = "";
      this.className = "";
      this.style = {};
      this.dataset = {};
      this.attributes = new Map();
      this.children = [];
      this.parentNode = null;
      this.listeners = new Map();
      this.value = "";
      this.checked = false;
      this.disabled = false;
      this.type = "";
      this.name = "";
      this.width = 800;
      this.height = 600;
      this._textContent = "";
      this._innerHTML = "";
      this._ctx2d = null;
      this.classList = {
        add: (...cls) => {
          const set = new Set(this.className.split(/\s+/).filter(Boolean));
          for (const c of cls) set.add(c);
          this.className = [...set].join(" ");
        },
        remove: (...cls) => {
          const set = new Set(this.className.split(/\s+/).filter(Boolean));
          for (const c of cls) set.delete(c);
          this.className = [...set].join(" ");
        },
        toggle: (c, force) => {
          const has = this.classList.contains(c);
          const next = force !== undefined ? Boolean(force) : !has;
          if (next) this.classList.add(c);
          else this.classList.remove(c);
          return next;
        },
        contains: (c) => this.className.split(/\s+/).filter(Boolean).includes(c),
      };
    }

    get childNodes() {
      return this.children;
    }

    get textContent() {
      if (this.children.length === 0) return this._textContent;
      return this._textContent + this.children.map((c) => c.textContent).join("");
    }

    set textContent(val) {
      this._textContent = String(val ?? "");
      this.children = [];
    }

    get innerHTML() {
      return this._innerHTML || this._textContent;
    }

    set innerHTML(val) {
      this._innerHTML = String(val ?? "");
      if (this._innerHTML === "") {
        this.children = [];
        this._textContent = "";
      }
    }

    appendChild(child) {
      if (!child) return child;
      child.parentNode = this;
      this.children.push(child);
      return child;
    }

    append(...nodes) {
      for (const node of nodes) {
        if (typeof node === "string") {
          this._textContent += node;
        } else if (node) {
          this.appendChild(node);
        }
      }
    }

    prepend(...nodes) {
      for (const node of [...nodes].reverse()) {
        if (typeof node === "string") {
          this._textContent = node + this._textContent;
        } else if (node) {
          node.parentNode = this;
          this.children.unshift(node);
        }
      }
    }

    insertBefore(newNode, refNode) {
      const idx = this.children.indexOf(refNode);
      newNode.parentNode = this;
      if (idx === -1) this.children.push(newNode);
      else this.children.splice(idx, 0, newNode);
      return newNode;
    }

    removeChild(child) {
      const idx = this.children.indexOf(child);
      if (idx !== -1) {
        this.children.splice(idx, 1);
        child.parentNode = null;
      }
      return child;
    }

    replaceChildren(...nodes) {
      this.children = [];
      this._textContent = "";
      this.append(...nodes);
    }

    remove() {
      if (this.parentNode) this.parentNode.removeChild(this);
    }

    setAttribute(name, value) {
      const str = String(value);
      this.attributes.set(name, str);
      if (name === "id") this.id = str;
      else if (name === "class") this.className = str;
      else if (name.startsWith("data-")) {
        const key = name.slice(5).replace(/-([a-z])/g, (_, ch) => ch.toUpperCase());
        this.dataset[key] = str;
      }
    }

    getAttribute(name) {
      if (name === "id") return this.id || null;
      if (name === "class") return this.className || null;
      return this.attributes.has(name) ? this.attributes.get(name) : null;
    }

    removeAttribute(name) {
      this.attributes.delete(name);
      if (name === "id") this.id = "";
      else if (name === "class") this.className = "";
    }

    hasAttribute(name) {
      return this.attributes.has(name) || (name === "id" && Boolean(this.id));
    }

    addEventListener(type, listener) {
      if (!this.listeners.has(type)) this.listeners.set(type, new Set());
      this.listeners.get(type).add(listener);
    }

    removeEventListener(type, listener) {
      this.listeners.get(type)?.delete(listener);
    }

    dispatchEvent(event) {
      const ev = typeof event === "string" ? { type: event } : event;
      ev.target = ev.target ?? this;
      ev.currentTarget = this;
      ev.preventDefault = ev.preventDefault ?? (() => {});
      ev.stopPropagation = ev.stopPropagation ?? (() => {});
      for (const fn of this.listeners.get(ev.type) ?? []) {
        fn.call(this, ev);
      }
      return true;
    }

    click() {
      this.dispatchEvent({ type: "click" });
    }

    getContext(kind) {
      if (kind === "2d") {
        if (!this._ctx2d) this._ctx2d = makeCtx2d();
        return this._ctx2d;
      }
      return null;
    }

    getBoundingClientRect() {
      return { left: 0, top: 0, right: this.width, bottom: this.height, width: this.width, height: this.height };
    }

    matches(selector) {
      const sel = String(selector || "").trim();
      if (!sel) return false;
      if (sel.startsWith("#")) return this.id === sel.slice(1);
      if (sel.startsWith(".")) return this.classList.contains(sel.slice(1));
      const attrMatch = sel.match(/^\[([^=\]]+)(?:=["']?([^"'\]]+)["']?)?\]$/);
      if (attrMatch) {
        const val = this.getAttribute(attrMatch[1]);
        return attrMatch[2] === undefined ? val !== null : val === attrMatch[2];
      }
      return this.tagName === sel.toUpperCase();
    }

    querySelectorAll(selector) {
      const out = [];
      const walk = (node) => {
        for (const child of node.children) {
          if (child.matches(selector)) out.push(child);
          walk(child);
        }
      };
      walk(this);
      return out;
    }

    querySelector(selector) {
      return this.querySelectorAll(selector)[0] ?? null;
    }
  }

  const head = new FakeElement("head");
  const body = new FakeElement("body");
  const documentElement = new FakeElement("html");
  documentElement.appendChild(head);
  documentElement.appendChild(body);

  const storageMap = new Map();
  const localStorage = {
    getItem: (k) => (storageMap.has(String(k)) ? storageMap.get(String(k)) : null),
    setItem: (k, v) => storageMap.set(String(k), String(v)),
    removeItem: (k) => storageMap.delete(String(k)),
    clear: () => storageMap.clear(),
  };

  const docListeners = new Map();
  const document = {
    head,
    body,
    documentElement,
    createElement: (tag) => new FakeElement(tag),
    createElementNS: (_ns, tag) => new FakeElement(tag),
    createTextNode: (text) => {
      const el = new FakeElement("#text");
      el.textContent = text;
      return el;
    },
    createDocumentFragment: () => new FakeElement("#fragment"),
    getElementById: (id) => documentElement.querySelector(`#${id}`),
    querySelector: (sel) => documentElement.querySelector(sel),
    querySelectorAll: (sel) => documentElement.querySelectorAll(sel),
    addEventListener: (type, fn) => {
      if (!docListeners.has(type)) docListeners.set(type, new Set());
      docListeners.get(type).add(fn);
    },
    removeEventListener: (type, fn) => docListeners.get(type)?.delete(fn),
    dispatchEvent: (ev) => {
      for (const fn of docListeners.get(ev.type) ?? []) fn(ev);
      return true;
    },
  };

  let rafId = 1;
  const rafTimers = new Map();
  const requestAnimationFrame = (cb) => {
    const id = rafId++;
    const timer = setTimeout(() => {
      rafTimers.delete(id);
      cb(performance.now());
    }, 0);
    rafTimers.set(id, timer);
    return id;
  };
  const cancelAnimationFrame = (id) => {
    const timer = rafTimers.get(id);
    if (timer) {
      clearTimeout(timer);
      rafTimers.delete(id);
    }
  };

  const winListeners = new Map();
  const window = {
    document,
    localStorage,
    innerWidth: 1280,
    innerHeight: 800,
    devicePixelRatio: 1,
    location: new URL("https://id.test/"),
    requestAnimationFrame,
    cancelAnimationFrame,
    HTMLElement: FakeElement,
    addEventListener: (type, fn) => {
      if (!winListeners.has(type)) winListeners.set(type, new Set());
      winListeners.get(type).add(fn);
    },
    removeEventListener: (type, fn) => winListeners.get(type)?.delete(fn),
    dispatchEvent: (ev) => {
      for (const fn of winListeners.get(ev.type) ?? []) fn(ev);
      return true;
    },
  };

  const prev = {
    document: globalThis.document,
    window: globalThis.window,
    localStorage: globalThis.localStorage,
    requestAnimationFrame: globalThis.requestAnimationFrame,
    cancelAnimationFrame: globalThis.cancelAnimationFrame,
  };

  globalThis.document = document;
  globalThis.window = window;
  globalThis.localStorage = localStorage;
  globalThis.requestAnimationFrame = requestAnimationFrame;
  globalThis.cancelAnimationFrame = cancelAnimationFrame;

  const restore = () => {
    for (const timer of rafTimers.values()) clearTimeout(timer);
    rafTimers.clear();
    for (const [key, val] of Object.entries(prev)) {
      if (val === undefined) delete globalThis[key];
      else globalThis[key] = val;
    }
  };

  return { document, window, restore };
}

// ---------------------------------------------------------------------------
// 3. WASM ABI & VM Constants, Fixtures & Binary Inspection
// ---------------------------------------------------------------------------

export const WAVE1_SYSTEMS = Object.freeze(["uxn", "vircon32", "zmachine", "glulx"]);
export const CHIP8_FAMILY = Object.freeze(["chip8", "superchip", "xochip"]);
export const WAVE2_SYSTEMS = Object.freeze(["zzt", "makecode-arcade", "lowres-nx"]);
export const WAVE3_SYSTEMS = Object.freeze(["tic80", "pico8", "liko12", "pyxel"]);
export const ALL_11_REWRITTEN_SYSTEMS = Object.freeze([
  ...WAVE1_SYSTEMS,
  ...WAVE2_SYSTEMS,
  ...WAVE3_SYSTEMS,
]);
export const NATIVE_WASM_SYSTEMS = Object.freeze(["wasm4", "microw8"]);
export const ALL_25_SYSTEMS = Object.freeze([
  "wasm4",
  "chip8",
  "superchip",
  "xochip",
  "tic80",
  "uxn",
  "zmachine",
  "glulx",
  "pico8",
  "microw8",
  "pyxel",
  "vircon32",
  "liko12",
  "zzt",
  "makecode-arcade",
  "lowres-nx",
  "nes",
  "gb",
  "gbc",
  "gba",
  "dos",
  "snes",
  "genesis",
  "psx",
  "n64",
]);

export const POSITIVE_FIXTURES = Object.freeze({
  uxn: "uxn/beacon.rom",
  vircon32: "vircon32/beacon.v32",
  zmachine: "zmachine/beacon.z3",
  glulx: "glulx/beacon.ulx",
  chip8: "chip8/base_smoke.ch8",
  superchip: "chip8/schip_hires_smoke.ch8",
  xochip: "chip8/xochip_dualplane_smoke.ch8",
  zzt: "zzt/beacon_hall.zzt",
  "makecode-arcade": "makecode-arcade/sprite_dash.mkcd",
  "lowres-nx": "lowres-nx/starbox.nx",
  tic80: "tic80/beacon.tic",
  pico8: "pico8/beacon.p8",
  liko12: "liko12/scout.lk12",
  pyxel: "pyxel/beacon.pyxapp",
  wasm4: "wasm4/beacon.wasm",
  microw8: "microw8/beacon.wasm",
  nes: "nes/homebrew.nes",
  gb: "gb/homebrew.gb",
  gbc: "gb/homebrew.gbc",
  gba: "gba/homebrew.gba",
  dos: "dos/homebrew.com",
  snes: "snes/homebrew.sfc",
  genesis: "genesis/homebrew.md",
  psx: "psx/homebrew.exe",
  n64: "n64/homebrew.z64",
});

export function loadFixtureBytes(relPath) {
  const abs = resolveExplorerPath(join("platforms/fixtures", relPath));
  const buf = readFileSync(abs);
  return new Uint8Array(buf.buffer, buf.byteOffset, buf.byteLength);
}

export function sha256Hex(bytes) {
  const input = typeof bytes === "string" ? Buffer.from(bytes, "utf8") : bytes;
  return createHash("sha256").update(input).digest("hex");
}

// W3C WASM section canonical ordering (section 12 DataCount appears between 9 and 10)
const WASM_SECTION_ORDER = new Map([
  [1, 1],
  [2, 2],
  [3, 3],
  [4, 4],
  [5, 5],
  [6, 6],
  [7, 7],
  [8, 8],
  [9, 9],
  [12, 10],
  [10, 11],
  [11, 12],
]);

function readUleb128(bytes, offset, limit = bytes.length) {
  let result = 0;
  let shift = 0;
  let pos = offset;
  while (pos < limit) {
    const byte = bytes[pos++];
    result |= (byte & 0x7f) << shift;
    if ((byte & 0x80) === 0) {
      return { value: result >>> 0, nextOffset: pos };
    }
    shift += 7;
    if (shift > 35) {
      throw new Error(`Invalid uLEB128 integer at offset ${offset}`);
    }
  }
  throw new Error(`Truncated uLEB128 integer at offset ${offset}`);
}

function encodeUleb128(value) {
  const out = [];
  let v = value >>> 0;
  do {
    let byte = v & 0x7f;
    v >>>= 7;
    if (v !== 0) byte |= 0x80;
    out.push(byte);
  } while (v !== 0);
  return out;
}

function encodeWasmString(str) {
  const encoded = new TextEncoder().encode(str);
  return [...encodeUleb128(encoded.length), ...encoded];
}

function encodeWasmSection(id, payload) {
  return [id, ...encodeUleb128(payload.length), ...payload];
}

/**
 * Independent W3C WebAssembly binary section parser + WebAssembly.Module/Instance verifier.
 * Enforces:
 *  - Valid \0asm v1 header and canonical section ordering
 *  - No section 2 (import) and WebAssembly.Module.imports(mod).length === 0
 *  - No section 8 (start)
 *  - Single bounded section 5 (memory) within maxMemoryBytes (default 64 MiB)
 *  - Optional maxCoreBytes size bound
 *  - Instantiation with {} and plaza_abi_version() === 1
 */
export function inspectWasmBinary(bytes, opts = {}) {
  const errors = [];
  const sections = [];
  let memory = null;
  let imports = [];
  let exportsList = [];
  let abiVersion = null;
  let instance = null;

  const maxCoreBytes = opts.maxCoreBytes ?? null;
  const maxMemoryBytes = opts.maxMemoryBytes ?? 64 * 1024 * 1024;

  if (!(bytes instanceof Uint8Array)) {
    return {
      ok: false,
      errors: ["Expected Uint8Array WASM binary"],
      sections,
      memory,
      imports,
      exports: exportsList,
      abiVersion,
      instance,
    };
  }

  if (maxCoreBytes !== null && bytes.length > maxCoreBytes) {
    errors.push(`WASM core size ${bytes.length} exceeds maxCoreBytes ${maxCoreBytes}`);
  }

  if (
    bytes.length < 8 ||
    bytes[0] !== 0x00 ||
    bytes[1] !== 0x61 ||
    bytes[2] !== 0x73 ||
    bytes[3] !== 0x6d ||
    bytes[4] !== 0x01 ||
    bytes[5] !== 0x00 ||
    bytes[6] !== 0x00 ||
    bytes[7] !== 0x00
  ) {
    errors.push("Invalid or truncated WASM header (expected \\0asm version 1)");
    return { ok: false, errors, sections, memory, imports, exports: exportsList, abiVersion, instance };
  }

  let offset = 8;
  let lastOrder = 0;

  try {
    while (offset < bytes.length) {
      const sectionStart = offset;
      const id = bytes[offset++];
      const { value: size, nextOffset } = readUleb128(bytes, offset);
      offset = nextOffset;
      const payloadEnd = offset + size;
      if (payloadEnd > bytes.length) {
        errors.push(`Truncated WASM section ${id} at offset ${sectionStart}`);
        break;
      }
      sections.push({ id, offset: sectionStart, size });

      if (id !== 0) {
        const order = WASM_SECTION_ORDER.get(id);
        if (order === undefined) {
          errors.push(`Unknown WASM section id ${id}`);
        } else if (order <= lastOrder) {
          errors.push(`Out-of-order or duplicate WASM section id ${id}`);
        } else {
          lastOrder = order;
        }
      }

      if (id === 2) {
        errors.push("Forbidden WASM import section (section 2)");
      } else if (id === 8) {
        errors.push("Forbidden WASM start section (section 8)");
      } else if (id === 5) {
        const countRes = readUleb128(bytes, offset, payloadEnd);
        const count = countRes.value;
        let memPos = countRes.nextOffset;
        if (count !== 1) {
          errors.push(`Expected exactly 1 WASM memory in section 5, found ${count}`);
        }
        if (count >= 1 && memPos < payloadEnd) {
          const flags = bytes[memPos++];
          const minRes = readUleb128(bytes, memPos, payloadEnd);
          const minPages = minRes.value;
          memPos = minRes.nextOffset;
          let maxPages = null;
          if ((flags & 0x01) !== 0) {
            const maxRes = readUleb128(bytes, memPos, payloadEnd);
            maxPages = maxRes.value;
            memPos = maxRes.nextOffset;
          } else {
            errors.push("Unbounded WASM memory in section 5 (flags missing max pages)");
          }
          const minBytes = minPages * 65536;
          const maxBytes = maxPages !== null ? maxPages * 65536 : null;
          memory = { count, flags, minPages, maxPages, minBytes, maxBytes };
          if (maxPages !== null && maxPages < minPages) {
            errors.push(`Invalid WASM memory bounds: maxPages (${maxPages}) < minPages (${minPages})`);
          }
          if (maxBytes !== null && maxBytes > maxMemoryBytes) {
            errors.push(`WASM memory maxBytes (${maxBytes}) exceeds maxMemoryBytes (${maxMemoryBytes})`);
          }
        }
      }

      offset = payloadEnd;
    }
  } catch (err) {
    errors.push(`WASM binary parse error: ${err.message}`);
  }

  if (memory === null) {
    errors.push("Missing WASM memory section (section 5)");
  }

  try {
    const mod = new WebAssembly.Module(bytes);
    imports = WebAssembly.Module.imports(mod);
    exportsList = WebAssembly.Module.exports(mod).map((e) => e.name);
    if (imports.length > 0) {
      errors.push(`Expected 0 WASM imports, found ${imports.length}`);
    }
    if (imports.length === 0) {
      instance = new WebAssembly.Instance(mod, {});
      if (typeof instance.exports.plaza_abi_version === "function") {
        abiVersion = instance.exports.plaza_abi_version();
        if (abiVersion !== 1) {
          errors.push(`Expected plaza_abi_version() === 1, got ${abiVersion}`);
        }
      } else {
        errors.push("Missing required export plaza_abi_version()");
      }
    }
  } catch (err) {
    errors.push(`WebAssembly compilation/instantiation failed: ${err.message}`);
  }

  return {
    ok: errors.length === 0,
    errors,
    sections,
    memory,
    imports,
    exports: exportsList,
    abiVersion,
    instance,
  };
}

const WASM_HEADER = [0x00, 0x61, 0x73, 0x6d, 0x01, 0x00, 0x00, 0x00];

/**
 * Valid W3C WASM module containing a forbidden section 2 import ("env"."probe").
 */
export function buildBadImportWasm() {
  const typeSection = encodeWasmSection(1, [
    0x02, // 2 types
    0x60, 0x00, 0x00, // type 0: () -> ()
    0x60, 0x00, 0x01, 0x7f, // type 1: () -> i32
  ]);
  const importSection = encodeWasmSection(2, [
    0x01, // 1 import
    ...encodeWasmString("env"),
    ...encodeWasmString("probe"),
    0x00, // func import
    0x00, // type index 0
  ]);
  const funcSection = encodeWasmSection(3, [
    0x01, // 1 defined function (func index 1)
    0x01, // type index 1
  ]);
  const memSection = encodeWasmSection(5, [
    0x01, // 1 memory
    0x01, // bounded
    0x01, // min 1 page
    0x02, // max 2 pages
  ]);
  const exportSection = encodeWasmSection(7, [
    0x02, // 2 exports
    ...encodeWasmString("memory"), 0x02, 0x00,
    ...encodeWasmString("plaza_abi_version"), 0x00, 0x01,
  ]);
  const body = [0x00, 0x41, 0x01, 0x0b]; // 0 locals, i32.const 1, end
  const codeSection = encodeWasmSection(10, [0x01, ...encodeUleb128(body.length), ...body]);
  return new Uint8Array([
    ...WASM_HEADER,
    ...typeSection,
    ...importSection,
    ...funcSection,
    ...memSection,
    ...exportSection,
    ...codeSection,
  ]);
}

/**
 * Valid W3C WASM module containing a forbidden section 8 start function.
 */
export function buildStartSectionWasm() {
  const typeSection = encodeWasmSection(1, [
    0x02,
    0x60, 0x00, 0x00, // type 0: () -> ()
    0x60, 0x00, 0x01, 0x7f, // type 1: () -> i32
  ]);
  const funcSection = encodeWasmSection(3, [0x02, 0x00, 0x01]);
  const memSection = encodeWasmSection(5, [0x01, 0x01, 0x01, 0x02]);
  const exportSection = encodeWasmSection(7, [
    0x02,
    ...encodeWasmString("memory"), 0x02, 0x00,
    ...encodeWasmString("plaza_abi_version"), 0x00, 0x01,
  ]);
  const startSection = encodeWasmSection(8, [0x00]); // start func 0
  const startBody = [0x00, 0x0b]; // 0 locals, end
  const abiBody = [0x00, 0x41, 0x01, 0x0b]; // 0 locals, i32.const 1, end
  const codeSection = encodeWasmSection(10, [
    0x02,
    ...encodeUleb128(startBody.length), ...startBody,
    ...encodeUleb128(abiBody.length), ...abiBody,
  ]);
  return new Uint8Array([
    ...WASM_HEADER,
    ...typeSection,
    ...funcSection,
    ...memSection,
    ...exportSection,
    ...startSection,
    ...codeSection,
  ]);
}

/**
 * Valid W3C WASM module with bounded memory exceeding the allowed limit (default 2048 pages = 128 MiB).
 */
export function buildOversizedMemoryWasm(pages = 2048) {
  const maxPages = Math.max(2, Math.floor(pages));
  const typeSection = encodeWasmSection(1, [0x01, 0x60, 0x00, 0x01, 0x7f]);
  const funcSection = encodeWasmSection(3, [0x01, 0x00]);
  const memSection = encodeWasmSection(5, [0x01, 0x01, 0x01, ...encodeUleb128(maxPages)]);
  const exportSection = encodeWasmSection(7, [
    0x02,
    ...encodeWasmString("memory"), 0x02, 0x00,
    ...encodeWasmString("plaza_abi_version"), 0x00, 0x00,
  ]);
  const body = [0x00, 0x41, 0x01, 0x0b];
  const codeSection = encodeWasmSection(10, [0x01, ...encodeUleb128(body.length), ...body]);
  return new Uint8Array([
    ...WASM_HEADER,
    ...typeSection,
    ...funcSection,
    ...memSection,
    ...exportSection,
    ...codeSection,
  ]);
}

/**
 * Valid W3C WASM module with unbounded memory (flags = 0x00, no max pages).
 */
export function buildUnboundedMemoryWasm() {
  const typeSection = encodeWasmSection(1, [0x01, 0x60, 0x00, 0x01, 0x7f]);
  const funcSection = encodeWasmSection(3, [0x01, 0x00]);
  const memSection = encodeWasmSection(5, [0x01, 0x00, 0x01]); // flags = 0x00 (unbounded), min 1
  const exportSection = encodeWasmSection(7, [
    0x02,
    ...encodeWasmString("memory"), 0x02, 0x00,
    ...encodeWasmString("plaza_abi_version"), 0x00, 0x00,
  ]);
  const body = [0x00, 0x41, 0x01, 0x0b];
  const codeSection = encodeWasmSection(10, [0x01, ...encodeUleb128(body.length), ...body]);
  return new Uint8Array([
    ...WASM_HEADER,
    ...typeSection,
    ...funcSection,
    ...memSection,
    ...exportSection,
    ...codeSection,
  ]);
}

/**
 * Invalid truncated WASM binary (6-byte header).
 */
export function buildTruncatedWasm() {
  return new Uint8Array([0x00, 0x61, 0x73, 0x6d, 0x01, 0x00]);
}

// ---------------------------------------------------------------------------
// 4. Provenance Graph & Source Compile Helpers
// ---------------------------------------------------------------------------

function toMap(mapOrObj) {
  if (mapOrObj instanceof Map) return mapOrObj;
  if (mapOrObj && typeof mapOrObj === "object") return new Map(Object.entries(mapOrObj));
  return new Map();
}

const V2_PREFIX = new TextEncoder().encode("id.graph-pack/v2\n");

/**
 * Verifies an id.graph-pack/v1 or v2 binary or { objects, blobs } state via graph/pack.mjs round-trip.
 */
export function assertValidGraphPack(packOrBytes, opts = {}) {
  let rawBytes;
  let rootId = null;

  if (packOrBytes instanceof Uint8Array) {
    rawBytes = packOrBytes;
  } else if (packOrBytes && typeof packOrBytes === "object") {
    rootId = packOrBytes.rootId ?? null;
    if (packOrBytes.rawBytes instanceof Uint8Array) {
      rawBytes = packOrBytes.rawBytes;
    } else {
      const objects = toMap(packOrBytes.objects);
      const blobs = toMap(packOrBytes.blobs);
      const full = opts.full ?? blobs.size > 0;
      rawBytes = packGraph({ objects, blobs }, full);
    }
  } else {
    assert.fail("assertValidGraphPack expects a Uint8Array or { objects, blobs } object");
  }

  if (opts.expectV2) {
    assert.ok(
      rawBytes.length >= V2_PREFIX.length && V2_PREFIX.every((b, i) => rawBytes[i] === b),
      "Expected id.graph-pack/v2 header prefix",
    );
  }

  const unpacked = unpackGraph(rawBytes);
  const fullRoundTrip = unpacked.blobs.size > 0;
  const repacked = packGraph(unpacked, fullRoundTrip);
  assert.deepEqual(repacked, rawBytes, "Graph pack canonical round-trip must be byte-identical");

  return {
    objects: unpacked.objects,
    blobs: unpacked.blobs,
    rootId,
    rawBytes,
  };
}

export function findNodesBySchema(objects, schema, blobs = null) {
  const map = toMap(objects);
  const blobMap = blobs ? toMap(blobs) : null;
  const decoder = new TextDecoder("utf-8");
  const out = [];

  for (const [id, obj] of map.entries()) {
    if (obj?.kind !== "file") continue;
    let parsedBody = null;
    if (blobMap && blobMap.has(obj.hash)) {
      try {
        parsedBody = JSON.parse(decoder.decode(blobMap.get(obj.hash)));
      } catch {
        parsedBody = null;
      }
    }
    if (obj.label === schema || parsedBody?.schema === schema) {
      out.push([id, obj, parsedBody]);
    }
  }
  return out;
}

export function findNodesByLabel(objects, label) {
  const map = toMap(objects);
  const out = [];
  for (const [id, obj] of map.entries()) {
    if (obj?.kind === "file" && obj.label === label) {
      out.push([id, obj]);
    }
  }
  return out;
}

export function findLinks(objects, filter = {}) {
  const map = toMap(objects);
  const out = [];
  for (const [id, obj] of map.entries()) {
    if (obj?.kind !== "link") continue;
    if (filter.from !== undefined && obj.from !== filter.from) continue;
    if (filter.to !== undefined && obj.to !== filter.to) continue;
    if (filter.relation !== undefined && obj.relation !== filter.relation) continue;
    out.push([id, obj]);
  }
  return out;
}

export function findProperties(objects, filter = {}) {
  const map = toMap(objects);
  const out = [];
  for (const [id, obj] of map.entries()) {
    if (obj?.kind !== "property") continue;
    if (filter.subject !== undefined && obj.subject !== filter.subject) continue;
    if (filter.key !== undefined && obj.key !== filter.key) continue;
    out.push([id, obj]);
  }
  return out;
}

export async function makeTestEd25519KeyPair() {
  const { publicKey, privateKey } = await webcrypto.subtle.generateKey(
    { name: "Ed25519" },
    true,
    ["sign", "verify"],
  );
  const rawPub = new Uint8Array(await webcrypto.subtle.exportKey("raw", publicKey));
  const publicKeyHex = Buffer.from(rawPub).toString("hex");
  return {
    publicKey,
    privateKey,
    publicKeyHex,
    async sign(bytes) {
      const data = typeof bytes === "string" ? new TextEncoder().encode(bytes) : bytes;
      const sig = await webcrypto.subtle.sign({ name: "Ed25519" }, privateKey, data);
      return new Uint8Array(sig);
    },
  };
}
