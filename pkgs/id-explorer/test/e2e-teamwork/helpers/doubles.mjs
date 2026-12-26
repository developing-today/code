// Lightweight platform boundary adapters (D1/SQLite, R2, SuperWorld DO ctx,
// Canvas 2D recorders, Fake DOM/EventTarget, IndexedDB, Manual Clock).
// These adapt ONLY external platform APIs — NEVER mock the system under test.

import assert from "node:assert/strict";
import { createHash } from "node:crypto";
import { DatabaseSync } from "node:sqlite";

const lifoCleanupStacks = new WeakMap();

export function registerCleanup(t, fn) {
  if (!t || typeof t.after !== "function") return fn;
  let stack = lifoCleanupStacks.get(t);
  if (!stack) {
    stack = [];
    lifoCleanupStacks.set(t, stack);
    t.after(async () => {
      let firstErr = null;
      while (stack.length > 0) {
        const cb = stack.pop();
        try {
          await cb();
        } catch (err) {
          if (!firstErr) firstErr = err;
        }
      }
      if (firstErr) throw firstErr;
    });
  }
  stack.push(fn);
  return fn;
}

export const DELETE_GLOBAL = Symbol("DELETE_GLOBAL");

export function patchGlobal(t, key, value) {
  const prevDesc = Object.getOwnPropertyDescriptor(globalThis, key);
  if (value === DELETE_GLOBAL) {
    delete globalThis[key];
  } else {
    Object.defineProperty(globalThis, key, {
      value,
      configurable: true,
      writable: true,
      enumerable: prevDesc ? prevDesc.enumerable : true,
    });
  }
  const restore = () => {
    if (prevDesc) Object.defineProperty(globalThis, key, prevDesc);
    else delete globalThis[key];
  };
  registerCleanup(t, restore);
  return restore;
}

/**
 * Normalize createVirtualStick onStep callback payloads (tolerating
 * keys: string[], state: { keys }, or key: string).
 */
export function normalizeStepKeys(payload) {
  if (Array.isArray(payload)) return payload;
  if (payload && Array.isArray(payload.keys)) return payload.keys;
  if (typeof payload === "string" && payload.length > 0) return [payload];
  return [];
}

/**
 * Locate virtual stick root elements strictly via the contracted
 * aria-hidden="true" attribute (never overfitting to uncontracted CSS class names).
 * Excludes SVGs, icon primitives, buttons, canvases, and nested inner knobs.
 */
export function findVirtualSticks(root) {
  const candidates = root?.querySelectorAll?.('[aria-hidden="true"]') ?? [];
  return [...candidates].filter(el => {
    const tag = String(el.tagName || "").toUpperCase();
    if (["SVG", "PATH", "CIRCLE", "RECT", "LINE", "G", "I", "CANVAS", "BUTTON"].includes(tag)) return false;
    if (el.parentNode && typeof el.parentNode.closest === "function" && el.parentNode.closest('[aria-hidden="true"]')) return false;
    if (typeof el.closest === "function" && el.closest("svg")) return false;
    if (el.classList?.contains?.("profile-avatar") || el.classList?.contains?.("radio-icon") || el.classList?.contains?.("touch-label")) return false;
    return true;
  });
}

/** Compute exact matrix metrics for drawPixelSprite anti-cheating verification. */
export function spriteMetrics(sprite) {
  const rows = sprite.matrix.length;
  const cols = sprite.matrix[0].length;
  let naivePixels = 0;
  let expectedRuns = 0;
  const expectedColors = new Set();
  for (const row of sprite.matrix) {
    let prev = null;
    for (const ch of row) {
      const col = (ch === "." || ch === " " || ch === "_") ? null : (sprite.palette[ch] ?? null);
      if (col) {
        naivePixels++;
        expectedColors.add(col.toLowerCase());
        if (col !== prev) expectedRuns++;
      }
      prev = col;
    }
  }
  return { rows, cols, naivePixels, expectedRuns, expectedColors };
}

/** Assert drawPixelSprite RLE merging, painted area, palette colors, and strict bounds. */
export function assertDrawPixelSpriteContract(drawPixelSprite, sprite, x, y, w, h, roundRectOnly) {
  const pureSprite = { name: sprite.name ?? "test", matrix: sprite.matrix, palette: sprite.palette };
  const { rows, cols, naivePixels, expectedRuns, expectedColors } = spriteMetrics(pureSprite);
  const rec = roundRectOnly ? makeRecorderCtx() : makeFullCanvasCtx();
  if (roundRectOnly) assert.equal(typeof rec.c.fillRect, "undefined");

  drawPixelSprite(rec.c, pureSprite, x, y, w, h);
  const rects = roundRectOnly ? rec.roundRects : rec.fillRects;

  assert.ok(rects.length > 0, `${pureSprite.name}: drawPixelSprite must draw rects`);
  if (expectedRuns < naivePixels) {
    assert.ok(
      rects.length < naivePixels,
      `${pureSprite.name}: horizontal RLE merging must emit strictly < ${naivePixels} rects (got ${rects.length}, optimal ${expectedRuns})`,
    );
  }

  const stretchArea = (w / cols) * (h / rows) * naivePixels;
  const uniformArea = Math.min(w / cols, h / rows) ** 2 * naivePixels;
  const minArea = Math.min(stretchArea, uniformArea) * 0.9;
  const maxArea = Math.max(stretchArea, uniformArea) * 1.15;
  const paintedArea = rects.reduce((sum, r) => sum + r.w * r.h, 0);
  assert.ok(
    paintedArea >= minArea && paintedArea <= maxArea,
    `${pureSprite.name}: painted area ${paintedArea.toFixed(2)} outside expected [${minArea.toFixed(2)}, ${maxArea.toFixed(2)}]`,
  );

  const drawnColors = new Set(rects.map(r => String(r.fillStyle).toLowerCase()));
  for (const col of expectedColors) {
    assert.ok(drawnColors.has(col), `${pureSprite.name}: missing palette color ${col} in rendered rects`);
  }

  for (const r of rects) {
    assert.ok(Number.isFinite(r.x) && Number.isFinite(r.y) && Number.isFinite(r.w) && Number.isFinite(r.h));
    assert.ok(r.w > 0 && r.h > 0, `${pureSprite.name}: non-positive rect`);
    assert.ok(r.x >= x - 1e-6 && r.y >= y - 1e-6, `${pureSprite.name}: drew outside left/top bound`);
    assert.ok(r.x + r.w <= x + w + 1e-6 && r.y + r.h <= y + h + 1e-6, `${pureSprite.name}: drew outside right/bottom bound`);
    if (roundRectOnly) assert.equal(r.r, 0, `${pureSprite.name}: roundRect fallback must use radius 0`);
  }
  rec.balanced();
}

/** Count sub-tile pixel-sprite rects in grid-canvas.mjs (excluding translucent wall bevel highlights). */
export function countGridSpriteRects(rec, cell = 0) {
  const candidates = [...rec.fillRects, ...rec.roundRects.filter(r => r.r === 0)]
    .filter(r => !String(r.fillStyle || "").trim().toLowerCase().startsWith("rgba("));
  if (cell > 0) {
    return candidates.filter(r => r.w > 0 && r.h > 0 && r.w < cell * 0.75 && r.h < cell * 0.45).length;
  }
  return candidates.filter(r => r.w > 0 && r.h > 0 && r.w <= 48 && r.h <= 12).length;
}

/** Count sub-tile r===0 pixel-sprite roundRects in playhouse.mjs defaultBoard() (pre-M3 baseline === 0). */
export function countPlayhouseSpriteRects(rec, cellW) {
  return rec.roundRects.filter(
    r =>
      r.r === 0 &&
      !(r.x === 0 && r.y === 0 && r.w === 480 && r.h === 288) &&
      r.w > 0 &&
      r.h > 0 &&
      r.w <= cellW + 1e-6 &&
      r.h < cellW * 0.5,
  ).length;
}

/** Count sub-tile pixel-sprite rects on a touch/view.mjs drawTiles() canvas (pre-M3 baseline === 0). */
export function countTouchSpriteRects(canvas, board) {
  const rec = canvas._ctxRec;
  const cols = Math.max(...board.rows.map(r => r.length));
  const rows = board.rows.length;
  const cellW = canvas.width / cols;
  const cellH = canvas.height / rows;
  const candidates = [...rec.fillRects, ...rec.roundRects.filter(r => r.r === 0)];
  return candidates.filter(
    r => r.w > 0 && r.h > 0 && r.w <= cellW + 1e-6 && r.h < cellH * 0.45,
  ).length;
}

export function makeD1Adapter(sqlite) {
  return {
    prepare(sql) {
      let args = [];
      return {
        sql,
        bind(...values) {
          args = values.map(v => (v instanceof ArrayBuffer ? new Uint8Array(v) : v));
          return this;
        },
        first() {
          return sqlite.prepare(sql).get(...args) ?? null;
        },
        all() {
          return { results: sqlite.prepare(sql).all(...args), meta: { changes: 0 } };
        },
        run() {
          const info = sqlite.prepare(sql).run(...args);
          return { meta: { changes: info.changes, last_row_id: info.lastInsertRowid }, results: [] };
        },
      };
    },
    batch(stmts) {
      sqlite.exec("BEGIN");
      try {
        const res = stmts.map(s => {
          const stripped = String(s.sql ?? "")
            .replace(/^(?:\s|--[^\n]*\n|\/\*[\s\S]*?\*\/)+/, "");
          const noCommentsOrLiterals = stripped.replace(
            /'(?:''|[^'])*'|"(?:""|[^"])*"|--[^\n]*|\/\*[\s\S]*?\*\//g,
            m => (m.startsWith("'") ? "''" : m.startsWith('"') ? '""' : " "),
          );
          const returnsRows = /^(?:SELECT|WITH|PRAGMA)\b/i.test(stripped) || /\bRETURNING\b/i.test(noCommentsOrLiterals);
          if (returnsRows) {
            return typeof s.all === "function"
              ? s.all()
              : { results: sqlite.prepare(s.sql).all(), meta: { changes: 0 } };
          }
          return typeof s.run === "function"
            ? s.run()
            : { results: sqlite.prepare(s.sql).all(), meta: { changes: 0 } };
        });
        sqlite.exec("COMMIT");
        return res;
      } catch (e) {
        sqlite.exec("ROLLBACK");
        throw e;
      }
    },
  };
}

export function makeR2Mock() {
  const store = new Map();
  let failDelete = false;
  const bucket = {
    store,
    setFailDelete(v) { failDelete = v; },
    async head(k) {
      const entry = store.get(k);
      if (!entry) return null;
      return { key: k, size: entry.size, checksums: entry.checksums };
    },
    async put(k, data, opts = {}) {
      let bytes;
      if (data instanceof Uint8Array) bytes = new Uint8Array(data);
      else if (data instanceof ArrayBuffer) bytes = new Uint8Array(data);
      else if (data == null) bytes = new Uint8Array(0);
      else bytes = new Uint8Array(await new Response(data).arrayBuffer());
      await Promise.resolve();
      if (opts?.onlyIf?.etagDoesNotMatch === "*" && store.has(k)) return null;
      const shaBuf = createHash("sha256").update(bytes).digest();
      if (opts?.sha256 && Buffer.from(opts.sha256).toString("hex") !== shaBuf.toString("hex")) {
        throw new Error("Checksum mismatch");
      }
      const entry = { bodyBytes: bytes, size: bytes.byteLength, checksums: { sha256: shaBuf.buffer } };
      store.set(k, entry);
      return { key: k, size: entry.size, checksums: entry.checksums, etag: shaBuf.toString("hex") };
    },
    async get(k, opts) {
      const entry = store.get(k);
      if (!entry) return null;
      const slice = opts?.range
        ? entry.bodyBytes.subarray(opts.range.offset, opts.range.offset + opts.range.length)
        : entry.bodyBytes;
      return {
        size: entry.size,
        checksums: entry.checksums,
        body: new ReadableStream({
          start(c) {
            if (slice.byteLength) c.enqueue(slice.slice());
            c.close();
          },
        }),
        async arrayBuffer() {
          return slice.slice().buffer;
        },
      };
    },
    async delete(k) {
      if (failDelete) throw new Error("Injected R2 delete error");
      store.delete(k);
    },
    async createMultipartUpload(k) {
      const parts = new Map();
      return {
        async uploadPart(partNumber, chunk) {
          const bytes = chunk instanceof Uint8Array ? chunk.slice() : new Uint8Array(await new Response(chunk).arrayBuffer());
          parts.set(partNumber, bytes);
          return { partNumber, etag: "p-" + partNumber };
        },
        async complete(list) {
          const total = list.reduce((s, p) => s + parts.get(p.partNumber).byteLength, 0);
          const merged = new Uint8Array(total);
          let off = 0;
          for (const p of list) {
            const b = parts.get(p.partNumber);
            merged.set(b, off);
            off += b.byteLength;
          }
          await bucket.put(k, merged);
          return { key: k, size: total };
        },
        async abort() {
          parts.clear();
        },
      };
    },
  };
  return bucket;
}

export function makeSuperWorldCtx() {
  const db = new DatabaseSync(":memory:");
  const sockets = [];
  let execHook = null;
  const sql = {
    exec(q, ...args) {
      if (execHook) execHook(q, args);
      const rows = db.prepare(q).all(...args);
      rows.toArray = () => rows;
      return rows;
    },
  };
  const ctx = {
    storage: {
      sql,
      transactionSync(fn) {
        db.exec("BEGIN");
        try {
          const res = fn();
          db.exec("COMMIT");
          return res;
        } catch (err) {
          db.exec("ROLLBACK");
          throw err;
        }
      },
    },
    getWebSockets: () => sockets,
    acceptWebSocket: ws => { if (!sockets.includes(ws)) sockets.push(ws); },
  };
  return {
    db,
    ctx,
    sockets,
    setExecHook(fn) { execHook = fn; },
  };
}

export function makeMockVisitor(user, extra = {}) {
  let saved = { user, at: Date.now(), tokens: 35, ...extra };
  const ws = {
    readyState: 1,
    packets: [],
    serializeAttachment(a) { saved = structuredClone(a); },
    deserializeAttachment() { return structuredClone(saved); },
    send(v) { ws.packets.push(JSON.parse(v)); },
    close() { ws.readyState = 3; },
  };
  return ws;
}

// Strict roundRect-only, write-only fillStyle canvas recorder matching test/playhouse-art.test.mjs.
export function makeRecorderCtx(canvas = null) {
  const calls = [];
  const labels = [];
  const colors = new Set();
  const roundRects = [];
  let depth = 0;
  let lastFillStyle = "";
  const c = {
    canvas,
    save() { depth++; },
    restore() { assert.ok(depth > 0, "canvas restore without matching save"); depth--; },
    set fillStyle(value) {
      if (typeof value === "string") {
        lastFillStyle = value;
        colors.add(value);
      }
    },
    createLinearGradient() {
      return { addColorStop(_, color) { if (typeof color === "string") colors.add(color); } };
    },
    fillText(text, ...args) {
      assert.equal(typeof text, "string");
      labels.push(text);
      this.moveTo(...args);
    },
  };
  for (const name of [
    "translate", "scale", "beginPath", "lineTo", "moveTo",
    "closePath", "roundRect", "ellipse", "stroke", "fill",
  ]) {
    c[name] = (...args) => {
      assert.ok(args.every(Number.isFinite), `${name} takes finite coordinates, got ${JSON.stringify(args)}`);
      calls.push([name, ...args]);
      if (name === "roundRect") {
        roundRects.push({ x: args[0], y: args[1], w: args[2], h: args[3], r: args[4], fillStyle: lastFillStyle });
      }
    };
  }
  return {
    c,
    calls,
    labels,
    colors,
    roundRects,
    balanced: () => assert.equal(depth, 0, `unbalanced canvas save/restore depth: ${depth}`),
  };
}

// Full 2D canvas recorder tracking fillRect/roundRect/fill/fillText/strokeRect/arc/drawImage & transform stack.
export function makeFullCanvasCtx(canvas = null) {
  const stack = [[0, 0]];
  const calls = [];
  const fillRects = [];
  const roundRects = [];
  const fills = [];
  const texts = [];
  const arcs = [];
  const segments = [];
  const images = [];
  const colors = new Set();
  let cur = null;
  let depth = 0;
  let fillStyleVal = "#000000";
  let strokeStyleVal = "#000000";
  const top = () => stack[stack.length - 1];

  const c = {
    canvas,
    lineCap: "butt",
    lineWidth: 1,
    font: "",
    textAlign: "left",
    textBaseline: "alphabetic",
    get fillStyle() { return fillStyleVal; },
    set fillStyle(v) {
      fillStyleVal = v;
      if (typeof v === "string") colors.add(v);
    },
    get strokeStyle() { return strokeStyleVal; },
    set strokeStyle(v) {
      strokeStyleVal = v;
      if (typeof v === "string") colors.add(v);
    },
    save() {
      depth++;
      const [tx, ty] = top();
      stack.push([tx, ty]);
    },
    restore() {
      if (depth > 0) depth--;
      if (stack.length > 1) stack.pop();
    },
    translate(dx, dy) {
      const t = top();
      t[0] += dx;
      t[1] += dy;
      calls.push(["translate", dx, dy]);
    },
    scale(sx, sy) { calls.push(["scale", sx, sy]); },
    rotate(a) { calls.push(["rotate", a]); },
    setTransform(...args) { calls.push(["setTransform", ...args]); },
    setLineDash() {},
    beginPath() { cur = null; calls.push(["beginPath"]); },
    closePath() { calls.push(["closePath"]); },
    moveTo(x, y) {
      const [tx, ty] = top();
      cur = [tx + x, ty + y];
      calls.push(["moveTo", x, y]);
    },
    lineTo(x, y) {
      const [tx, ty] = top();
      const next = [tx + x, ty + y];
      if (cur) segments.push({ x1: cur[0], y1: cur[1], x2: next[0], y2: next[1] });
      cur = next;
      calls.push(["lineTo", x, y]);
    },
    quadraticCurveTo(...args) { calls.push(["quadraticCurveTo", ...args]); },
    bezierCurveTo(...args) { calls.push(["bezierCurveTo", ...args]); },
    rect(x, y, w, h) { calls.push(["rect", x, y, w, h]); },
    fillRect(x, y, w, h) {
      const [tx, ty] = top();
      fills.push(String(fillStyleVal));
      fillRects.push({ x, y, w, h, wx: tx + x, wy: ty + y, fillStyle: String(fillStyleVal) });
      calls.push(["fillRect", x, y, w, h]);
    },
    clearRect(x, y, w, h) { calls.push(["clearRect", x, y, w, h]); },
    strokeRect(x, y, w, h) { calls.push(["strokeRect", x, y, w, h]); },
    roundRect(x, y, w, h, r = 0) {
      const [tx, ty] = top();
      roundRects.push({ x, y, w, h, r, wx: tx + x, wy: ty + y, fillStyle: String(fillStyleVal) });
      calls.push(["roundRect", x, y, w, h, r]);
    },
    arc(cx, cy, r, a0, a1) {
      const [tx, ty] = top();
      arcs.push({ cx, cy, wx: tx + cx, wy: ty + cy, r, a0, a1 });
      calls.push(["arc", cx, cy, r, a0, a1]);
    },
    ellipse(...args) { calls.push(["ellipse", ...args]); },
    fill() {
      fills.push(String(fillStyleVal));
      calls.push(["fill"]);
    },
    stroke() { calls.push(["stroke"]); },
    fillText(text, x, y) {
      texts.push({ text: String(text), x, y, fillStyle: String(fillStyleVal) });
      calls.push(["fillText", String(text), x, y]);
    },
    measureText: s => ({ width: String(s).length * 7 }),
    drawImage(src, ...args) {
      images.push({ src, width: src?.width ?? 0, height: src?.height ?? 0, args });
      calls.push(["drawImage", src?.width ?? 0, src?.height ?? 0, ...args]);
    },
    createLinearGradient: () => ({ addColorStop(_, col) { if (typeof col === "string") colors.add(col); } }),
    createRadialGradient: () => ({ addColorStop(_, col) { if (typeof col === "string") colors.add(col); } }),
  };

  return {
    c,
    calls,
    fillRects,
    roundRects,
    fills,
    texts,
    arcs,
    segments,
    images,
    colors,
    balanced: () => assert.equal(depth, 0, `unbalanced canvas save/restore depth: ${depth}`),
  };
}

export function makeManualClock() {
  let now = 0;
  let nextId = 1;
  const timers = new Map();

  function setTimeoutFn(fn, ms = 0, ...args) {
    const id = nextId++;
    timers.set(id, { id, fn, args, at: now + Math.max(0, Number(ms) || 0), interval: null });
    return id;
  }
  function clearTimeoutFn(id) {
    timers.delete(id);
  }
  function setIntervalFn(fn, ms = 0, ...args) {
    const id = nextId++;
    const period = Math.max(1, Number(ms) || 1);
    timers.set(id, { id, fn, args, at: now + period, interval: period });
    return id;
  }
  function clearIntervalFn(id) {
    timers.delete(id);
  }
  function advance(ms) {
    const target = now + ms;
    while (true) {
      let earliest = null;
      for (const t of timers.values()) {
        if (t.at <= target && (!earliest || t.at < earliest.at || (t.at === earliest.at && t.id < earliest.id))) {
          earliest = t;
        }
      }
      if (!earliest) break;
      now = earliest.at;
      if (earliest.interval !== null) {
        earliest.at = now + earliest.interval;
      } else {
        timers.delete(earliest.id);
      }
      earliest.fn(...earliest.args);
    }
    now = target;
  }
  return {
    get now() { return now; },
    get activeCount() { return timers.size; },
    setTimeout: setTimeoutFn,
    clearTimeout: clearTimeoutFn,
    setInterval: setIntervalFn,
    clearInterval: clearIntervalFn,
    advance,
    clearAll() { timers.clear(); },
  };
}

export function makePointerEvent(type, init = {}) {
  const { bubbles = true, cancelable = true, composed = false, ...rest } = init;
  const evt = new Event(type, { bubbles, cancelable, composed });
  return Object.assign(evt, {
    pointerId: rest.pointerId ?? 1,
    isPrimary: rest.isPrimary ?? true,
    button: rest.button ?? 0,
    buttons: rest.buttons ?? (type === "pointerup" || type === "pointercancel" ? 0 : 1),
    clientX: rest.clientX ?? 0,
    clientY: rest.clientY ?? 0,
    detail: rest.detail ?? 0,
    pointerType: rest.pointerType ?? "touch",
    ...rest,
  });
}

function splitSelectorList(sel) {
  const out = [];
  let cur = "";
  let bracketDepth = 0;
  let quote = null;
  for (let i = 0; i < sel.length; i++) {
    const ch = sel[i];
    if (quote) {
      cur += ch;
      if (ch === quote && sel[i - 1] !== "\\") quote = null;
      continue;
    }
    if (ch === '"' || ch === "'") {
      quote = ch;
      cur += ch;
    } else if (ch === "[") {
      bracketDepth++;
      cur += ch;
    } else if (ch === "]") {
      bracketDepth = Math.max(0, bracketDepth - 1);
      cur += ch;
    } else if (ch === "," && bracketDepth === 0) {
      if (cur.trim()) out.push(cur.trim());
      cur = "";
    } else {
      cur += ch;
    }
  }
  if (cur.trim()) out.push(cur.trim());
  return out;
}

function tokenizeSelectorBranch(branch) {
  const tokens = [];
  let cur = "";
  let bracketDepth = 0;
  let quote = null;
  let pendingComb = null;

  const flush = () => {
    const s = cur.trim();
    if (s) {
      tokens.push({ combinator: tokens.length === 0 ? null : (pendingComb ?? " "), compound: s });
      pendingComb = null;
    }
    cur = "";
  };

  for (let i = 0; i < branch.length; i++) {
    const ch = branch[i];
    if (quote) {
      cur += ch;
      if (ch === quote && branch[i - 1] !== "\\") quote = null;
      continue;
    }
    if (ch === '"' || ch === "'") {
      quote = ch;
      cur += ch;
    } else if (ch === "[") {
      bracketDepth++;
      cur += ch;
    } else if (ch === "]") {
      bracketDepth = Math.max(0, bracketDepth - 1);
      cur += ch;
    } else if (bracketDepth === 0 && ch === ">") {
      flush();
      pendingComb = ">";
    } else if (bracketDepth === 0 && /\s/.test(ch)) {
      flush();
      if (pendingComb !== ">") pendingComb = " ";
    } else {
      cur += ch;
    }
  }
  flush();
  return tokens;
}

function matchesCompoundSelector(el, sel) {
  const s = sel.trim();
  if (!s) return false;
  if (s === "*") return true;
  let rest = s;

  // 1. Parse and strip attribute selectors FIRST so dots/hashes inside values aren't misread
  const attrMatches = [...rest.matchAll(/\[([^\]=~^$*]+)(?:([*^$]?=)(?:"([^"]*)"|'([^']*)'|([^\]]+?))(?:\s+([iI]))?)?\]/g)];
  for (const m of attrMatches) {
    const attrName = m[1].trim();
    const op = m[2];
    const expectedRaw = m[3] ?? m[4] ?? m[5];
    const caseInsensitive = Boolean(m[6]);
    const val = el.getAttribute(attrName);
    if (!op) {
      if (val === null) return false;
    } else {
      if (val === null) return false;
      const lhs = caseInsensitive ? val.toLowerCase() : val;
      const rhs = caseInsensitive ? String(expectedRaw).toLowerCase() : String(expectedRaw);
      if (op === "=" && lhs !== rhs) return false;
      if (op === "*=" && !lhs.includes(rhs)) return false;
      if (op === "^=" && !lhs.startsWith(rhs)) return false;
      if (op === "$=" && !lhs.endsWith(rhs)) return false;
    }
    rest = rest.replace(m[0], "");
  }

  // 2. Leading tag name
  const tagMatch = rest.match(/^([a-zA-Z0-9_-]+)/);
  if (tagMatch) {
    if (el.tagName.toLowerCase() !== tagMatch[1].toLowerCase()) return false;
    rest = rest.slice(tagMatch[0].length);
  }

  // 3. IDs
  const idMatch = rest.match(/#([a-zA-Z0-9_-]+)/g);
  if (idMatch) {
    for (const m of idMatch) {
      if (el.id !== m.slice(1)) return false;
      rest = rest.replace(m, "");
    }
  }

  // 4. Classes
  const clsMatches = rest.match(/\.([a-zA-Z0-9_-]+)/g);
  if (clsMatches) {
    for (const m of clsMatches) {
      if (!el.classList.contains(m.slice(1))) return false;
      rest = rest.replace(m, "");
    }
  }

  return rest.trim() === "";
}

function matchesBranch(el, tokens, idx = tokens.length - 1) {
  if (!el || idx < 0) return false;
  if (!matchesCompoundSelector(el, tokens[idx].compound)) return false;
  if (idx === 0) return true;
  const comb = tokens[idx].combinator;
  if (comb === ">") {
    return el.parentNode && typeof el.parentNode.tagName === "string"
      ? matchesBranch(el.parentNode, tokens, idx - 1)
      : false;
  }
  let p = el.parentNode;
  while (p) {
    if (typeof p.tagName === "string" && matchesBranch(p, tokens, idx - 1)) return true;
    p = p.parentNode;
  }
  return false;
}

function matchesSelectorList(el, sel) {
  const branches = splitSelectorList(String(sel ?? "")).map(tokenizeSelectorBranch).filter(b => b.length > 0);
  return branches.some(b => matchesBranch(el, b));
}

export function makeFakeDom({ viewportWidth = 1280, viewportHeight = 800, clock = null } = {}) {
  const activeClock = clock ?? makeManualClock();
  const winListenerCounts = new Map();
  const docListenerCounts = new Map();

  function wrapListenerTracking(target, counts) {
    const origAdd = target.addEventListener.bind(target);
    const origRem = target.removeEventListener.bind(target);
    const activeEntries = [];

    target.addEventListener = (type, fn, opts) => {
      if (!fn) return origAdd(type, fn, opts);
      const isObj = opts && typeof opts === "object";
      if (isObj && opts.signal?.aborted) return;
      const capture = typeof opts === "boolean" ? opts : Boolean(opts?.capture);
      if (activeEntries.some(e => e.type === type && e.fn === fn && e.capture === capture)) {
        return origAdd(type, fn, opts);
      }

      let active = true;
      const entry = { type, fn, capture, wrapped: fn, dec: null };
      const dec = () => {
        if (!active) return;
        active = false;
        counts.set(type, Math.max(0, (counts.get(type) ?? 1) - 1));
        const idx = activeEntries.indexOf(entry);
        if (idx >= 0) activeEntries.splice(idx, 1);
      };
      entry.dec = dec;

      if (isObj && opts.once) {
        entry.wrapped = function onceWrapped(...args) {
          dec();
          return typeof fn === "function" ? fn.apply(this, args) : fn.handleEvent?.apply(fn, args);
        };
      }
      counts.set(type, (counts.get(type) ?? 0) + 1);
      activeEntries.push(entry);

      if (isObj && opts.signal) {
        opts.signal.addEventListener("abort", dec, { once: true });
      }
      return origAdd(type, entry.wrapped, opts);
    };

    target.removeEventListener = (type, fn, opts) => {
      const capture = typeof opts === "boolean" ? opts : Boolean(opts?.capture);
      const entry = activeEntries.find(e => e.type === type && e.fn === fn && e.capture === capture);
      if (entry) {
        entry.dec();
        return origRem(type, entry.wrapped, opts);
      }
      return origRem(type, fn, opts);
    };

    target.listenerCount = type => {
      if (type) return counts.get(type) ?? 0;
      let total = 0;
      for (const v of counts.values()) total += v;
      return total;
    };
  }

  class FakeElement extends EventTarget {
    constructor(tagName) {
      super();
      this.tagName = tagName.toUpperCase();
      this.nodeName = this.tagName;
      this.id = "";
      this.name = "";
      this.type = "";
      this.value = "";
      this.htmlFor = "";
      this.placeholder = "";
      this.title = "";
      this.hidden = false;
      this.disabled = false;
      this.checked = false;
      this.noValidate = false;
      this.selected = false;
      this.tabIndex = -1;
      this._text = "";
      this.innerHTML = "";
      this.width = 0;
      this.height = 0;
      this.clientWidth = 360;
      this.clientHeight = 240;
      this.midwayFigures = [];
      this.files = [];
      this.parentNode = null;
      this.children = [];
      this._attrs = new Map();
      this._classes = new Set();
      this._captures = new Set();
      this._rect = { left: 0, top: 0, width: 120, height: 120, right: 120, bottom: 120 };
      this._ctxRec = tagName.toLowerCase() === "canvas" ? makeFullCanvasCtx(this) : null;
      this._throwOnCapture = false;
      this.ownerDocument = null;

      const styleProps = new Map();
      this.style = new Proxy(styleProps, {
        get(t, k) {
          if (k === "setProperty") return (p, v) => { t.set(p, String(v)); };
          if (k === "getPropertyValue") return p => t.get(p) ?? "";
          if (k === "removeProperty") return p => { t.delete(p); };
          return t.get(k) ?? "";
        },
        set(t, k, v) { t.set(k, String(v)); return true; },
      });

      const toDataAttr = prop => "data-" + String(prop).replace(/[A-Z]/g, m => "-" + m.toLowerCase());
      const fromDataAttr = attr => attr.slice(5).replace(/-([a-z])/g, (_, c) => c.toUpperCase());
      this.dataset = new Proxy({}, {
        get: (_, prop) => {
          if (typeof prop === "symbol") return undefined;
          const attr = toDataAttr(prop);
          return this._attrs.has(attr) ? this._attrs.get(attr) : undefined;
        },
        set: (_, prop, val) => {
          if (typeof prop === "symbol") return false;
          this._attrs.set(toDataAttr(prop), String(val));
          return true;
        },
        deleteProperty: (_, prop) => {
          if (typeof prop === "symbol") return true;
          this._attrs.delete(toDataAttr(prop));
          return true;
        },
        has: (_, prop) => {
          if (typeof prop === "symbol") return false;
          return this._attrs.has(toDataAttr(prop));
        },
        ownKeys: () => {
          const keys = [];
          const seen = new Set();
          for (const attr of this._attrs.keys()) {
            if (!attr.startsWith("data-")) continue;
            const k = fromDataAttr(attr);
            if (!seen.has(k)) {
              seen.add(k);
              keys.push(k);
            }
          }
          return keys;
        },
        getOwnPropertyDescriptor: (_, prop) => {
          if (typeof prop === "symbol") return undefined;
          const attr = toDataAttr(prop);
          if (!this._attrs.has(attr)) return undefined;
          return { enumerable: true, configurable: true, writable: true, value: this._attrs.get(attr) };
        },
      });

      this.classList = {
        add: (...xs) => { for (const x of xs) if (x) this._classes.add(x); },
        remove: (...xs) => { for (const x of xs) this._classes.delete(x); },
        contains: x => this._classes.has(x),
        toggle: (x, force) => {
          const on = force === undefined ? !this._classes.has(x) : Boolean(force);
          if (on) this._classes.add(x);
          else this._classes.delete(x);
          return on;
        },
      };
    }

    get isConnected() {
      let cur = this;
      while (cur) {
        if (cur === body || (doc.documentElement && cur === doc.documentElement)) return true;
        cur = cur.parentNode;
      }
      return false;
    }

    get className() { return [...this._classes].join(" "); }
    set className(v) {
      this._classes.clear();
      for (const token of String(v ?? "").split(/\s+/)) {
        if (token) this._classes.add(token);
      }
    }
    get textContent() {
      let out = this._text;
      for (const c of this.children) {
        if (c instanceof FakeElement) out += c.textContent;
        else if (typeof c === "string" || typeof c === "number") out += String(c);
        else if (c && typeof c.textContent === "string") out += c.textContent;
      }
      return out;
    }
    set textContent(v) {
      for (const c of this.children) {
        if (c && typeof c === "object") c.parentNode = null;
      }
      this.children = [];
      this._text = v == null ? "" : String(v);
    }
    get childNodes() { return this.children; }
    get firstChild() { return this.children[0] ?? null; }
    get lastChild() { return this.children[this.children.length - 1] ?? null; }
    get firstElementChild() { return this.children.find(c => c instanceof FakeElement) ?? null; }
    get lastElementChild() {
      for (let i = this.children.length - 1; i >= 0; i--) {
        if (this.children[i] instanceof FakeElement) return this.children[i];
      }
      return null;
    }

    setAttribute(k, v) {
      const key = String(k);
      const val = String(v);
      this._attrs.set(key, val);
      if (key === "id") this.id = val;
      if (key === "class") this.className = val;
      if (key === "name") this.name = val;
      if (key === "type") this.type = val;
      if (key === "role") this.role = val;
      if (key === "disabled") this.disabled = true;
      if (key === "hidden") this.hidden = true;
    }
    getAttribute(k) {
      const key = String(k);
      if (key === "id" && this.id) return this.id;
      if (key === "class" && this.className) return this.className;
      if (key === "name" && this.name) return this.name;
      if (key === "type" && this.type) return this.type;
      return this._attrs.has(key) ? this._attrs.get(key) : null;
    }
    hasAttribute(k) { return this.getAttribute(k) !== null; }
    removeAttribute(k) {
      const key = String(k);
      this._attrs.delete(key);
      if (key === "disabled") this.disabled = false;
      if (key === "hidden") this.hidden = false;
    }

    append(...nodes) {
      for (const n of nodes) {
        if (n == null) continue;
        if (typeof n === "string" || typeof n === "number") {
          this._text += String(n);
          continue;
        }
        if (n.parentNode) n.remove();
        n.parentNode = this;
        this.children.push(n);
      }
    }
    appendChild(node) { this.append(node); return node; }
    prepend(...nodes) {
      const items = [];
      for (const n of nodes) {
        if (n instanceof FakeElement) {
          if (n.parentNode) n.remove();
          n.parentNode = this;
          items.push(n);
        }
      }
      this.children.unshift(...items);
    }
    after(...nodes) {
      if (!this.parentNode) return;
      const idx = this.parentNode.children.indexOf(this);
      if (idx < 0) return;
      const valid = nodes.filter(n => n instanceof FakeElement);
      for (const n of valid) {
        if (n.parentNode) n.remove();
        n.parentNode = this.parentNode;
      }
      this.parentNode.children.splice(idx + 1, 0, ...valid);
    }
    replaceChildren(...nodes) {
      for (const c of this.children) c.parentNode = null;
      this.children = [];
      this._text = "";
      this.append(...nodes);
    }
    replaceWith(...nodes) {
      if (!this.parentNode) return;
      const idx = this.parentNode.children.indexOf(this);
      if (idx < 0) return;
      const valid = nodes.filter(n => n instanceof FakeElement);
      for (const n of valid) n.parentNode = this.parentNode;
      this.parentNode.children.splice(idx, 1, ...valid);
      this.parentNode = null;
    }
    remove() {
      if (!this.parentNode) return;
      const idx = this.parentNode.children.indexOf(this);
      if (idx >= 0) this.parentNode.children.splice(idx, 1);
      this.parentNode = null;
    }
    contains(other) {
      let cur = other;
      while (cur) {
        if (cur === this) return true;
        cur = cur.parentNode;
      }
      return false;
    }
    matches(sel) { return matchesSelectorList(this, sel); }
    closest(sel) {
      const branches = splitSelectorList(String(sel ?? "")).map(tokenizeSelectorBranch).filter(b => b.length > 0);
      let cur = this;
      while (cur) {
        if (cur instanceof FakeElement && branches.some(b => matchesBranch(cur, b))) return cur;
        cur = cur.parentNode;
      }
      return null;
    }
    querySelectorAll(sel) {
      const branches = splitSelectorList(String(sel ?? "")).map(tokenizeSelectorBranch).filter(b => b.length > 0);
      if (branches.length === 0) return [];
      const out = [];
      const walk = node => {
        for (const child of node.children) {
          if (child instanceof FakeElement) {
            if (branches.some(b => matchesBranch(child, b))) {
              out.push(child);
            }
            walk(child);
          }
        }
      };
      walk(this);
      return out;
    }
    querySelector(sel) { return this.querySelectorAll(sel)[0] ?? null; }

    add(opt) { this.append(opt); }
    focus() { if (this.ownerDocument) this.ownerDocument.activeElement = this; }
    blur() { if (this.ownerDocument?.activeElement === this) this.ownerDocument.activeElement = null; }
    click() {
      const evt = new Event("click", { bubbles: true, cancelable: true });
      this.dispatchEvent(evt);
    }

    getContext(type) {
      if (type === "2d" && this._ctxRec) return this._ctxRec.c;
      return null;
    }
    setBoundingClientRect(rect) {
      this._rect = {
        left: rect.left ?? 0,
        top: rect.top ?? 0,
        width: rect.width ?? 120,
        height: rect.height ?? 120,
        right: (rect.left ?? 0) + (rect.width ?? 120),
        bottom: (rect.top ?? 0) + (rect.height ?? 120),
      };
    }
    getBoundingClientRect() { return { ...this._rect }; }
    setPointerCapture(id) {
      if (this._throwOnCapture) throw new DOMException("Invalid pointer id", "InvalidStateError");
      this._captures.add(id);
    }
    hasPointerCapture(id) { return this._captures.has(id); }
    releasePointerCapture(id) { this._captures.delete(id); }

    dispatchEvent(event) {
      Object.defineProperty(event, "target", { value: this, configurable: true });
      const inline = this["on" + event.type];
      if (typeof inline === "function") inline.call(this, event);
      const res = super.dispatchEvent(event);
      if (event.bubbles && !event.cancelBubble) {
        let cur = this.parentNode;
        let reachedBody = this === body;
        while (cur && !event.cancelBubble) {
          if (cur === body) reachedBody = true;
          const parentInline = cur["on" + event.type];
          if (typeof parentInline === "function") parentInline.call(cur, event);
          EventTarget.prototype.dispatchEvent.call(cur, event);
          cur = cur.parentNode;
        }
        if (reachedBody && !event.cancelBubble) {
          const docInline = doc["on" + event.type];
          if (typeof docInline === "function") docInline.call(doc, event);
          EventTarget.prototype.dispatchEvent.call(doc, event);
          if (!event.cancelBubble) {
            const winInline = win["on" + event.type];
            if (typeof winInline === "function") winInline.call(win, event);
            EventTarget.prototype.dispatchEvent.call(win, event);
          }
        }
      }
      return res && !event.defaultPrevented;
    }
  }

  class FakeOption extends FakeElement {
    constructor(text = "", value = text) {
      super("option");
      this.textContent = String(text);
      this.value = String(value);
      this.label = String(text);
    }
  }

  const storageMap = new Map();
  let storageThrows = false;
  const storage = {
    get length() { return storageMap.size; },
    getItem(k) {
      if (storageThrows) throw new DOMException("SecurityError");
      return storageMap.has(String(k)) ? storageMap.get(String(k)) : null;
    },
    setItem(k, v) {
      if (storageThrows) throw new DOMException("QuotaExceededError");
      storageMap.set(String(k), String(v));
    },
    removeItem(k) {
      if (storageThrows) throw new DOMException("SecurityError");
      storageMap.delete(String(k));
    },
    clear() { storageMap.clear(); },
    setThrows(v) { storageThrows = Boolean(v); },
  };

  const win = new EventTarget();
  Object.assign(win, {
    devicePixelRatio: 1,
    innerWidth: viewportWidth,
    innerHeight: viewportHeight,
    visualViewport: { width: viewportWidth, height: viewportHeight },
    localStorage: storage,
    setTimeout: activeClock.setTimeout,
    clearTimeout: activeClock.clearTimeout,
    setInterval: activeClock.setInterval,
    clearInterval: activeClock.clearInterval,
    matchMedia: () => ({ matches: false, addEventListener() {}, removeEventListener() {} }),
    requestAnimationFrame: cb => activeClock.setTimeout(() => cb(activeClock.now), 16),
    cancelAnimationFrame: id => activeClock.clearTimeout(id),
  });
  wrapListenerTracking(win, winListenerCounts);

  const doc = new EventTarget();
  const body = new FakeElement("body");
  Object.assign(doc, {
    defaultView: win,
    body,
    hidden: false,
    visibilityState: "visible",
    activeElement: null,
    createElement(tag) {
      const el = new FakeElement(tag);
      el.ownerDocument = doc;
      return el;
    },
    getElementById(id) {
      return body.querySelector("#" + id);
    },
    querySelector(sel) { return body.querySelector(sel); },
    querySelectorAll(sel) { return body.querySelectorAll(sel); },
  });
  body.ownerDocument = doc;
  const origDocDispatch = doc.dispatchEvent.bind(doc);
  doc.dispatchEvent = event => {
    if (!event.target) Object.defineProperty(event, "target", { value: doc, configurable: true });
    const inline = doc["on" + event.type];
    if (typeof inline === "function") inline.call(doc, event);
    const res = origDocDispatch(event);
    if (event.bubbles && !event.cancelBubble) {
      const winInline = win["on" + event.type];
      if (typeof winInline === "function") winInline.call(win, event);
      EventTarget.prototype.dispatchEvent.call(win, event);
    }
    return res && !event.defaultPrevented;
  };
  wrapListenerTracking(doc, docListenerCounts);
  win.document = doc;

  function installGlobals(t = null) {
    const keys = [
      "window", "document", "localStorage", "Option", "matchMedia",
      "setTimeout", "clearTimeout", "setInterval", "clearInterval",
      "requestAnimationFrame", "cancelAnimationFrame",
    ];
    const saved = new Map();
    for (const k of keys) {
      saved.set(k, Object.getOwnPropertyDescriptor(globalThis, k));
    }
    const entries = {
      window: win,
      document: doc,
      localStorage: storage,
      Option: FakeOption,
      matchMedia: win.matchMedia,
      setTimeout: activeClock.setTimeout,
      clearTimeout: activeClock.clearTimeout,
      setInterval: activeClock.setInterval,
      clearInterval: activeClock.clearInterval,
      requestAnimationFrame: win.requestAnimationFrame,
      cancelAnimationFrame: win.cancelAnimationFrame,
    };
    for (const [k, v] of Object.entries(entries)) {
      Object.defineProperty(globalThis, k, { value: v, configurable: true, writable: true });
    }
    const restore = function restore() {
      activeClock.clearAll();
      for (const [k, desc] of saved) {
        if (desc) Object.defineProperty(globalThis, k, desc);
        else delete globalThis[k];
      }
    };
    registerCleanup(t, restore);
    return restore;
  }

  return {
    window: win,
    document: doc,
    body,
    localStorage: storage,
    clock: activeClock,
    FakeElement,
    FakeOption,
    installGlobals,
  };
}

// In-memory IndexedDB boundary double supporting concurrent-tab ConstraintError injection.
export function makeFakeIndexedDb({ initialRows = [], failAddOnceNames = [] } = {}) {
  const stores = new Map();
  const pendingFailOnce = new Set(failAddOnceNames);

  function ensureDb(name) {
    if (!stores.has(name)) {
      const map = new Map();
      for (const row of initialRows) map.set(row.name, structuredClone(row));
      stores.set(name, map);
    }
    return stores.get(name);
  }

  return {
    stores,
    open(name) {
      const req = { result: null, error: null, onupgradeneeded: null, onsuccess: null, onerror: null, onblocked: null };
      const map = ensureDb(name);
      const db = {
        name,
        onversionchange: null,
        onclose: null,
        createObjectStore() { return {}; },
        close() { this.onclose?.(); },
        transaction(_storeName, _mode) {
          const tx = {
            error: null,
            oncomplete: null,
            onabort: null,
            objectStore() {
              return {
                getAll() {
                  const r = { result: [...map.values()].map(v => structuredClone(v)) };
                  queueMicrotask(() => tx.oncomplete?.());
                  return r;
                },
                get(key) {
                  const r = { result: map.has(key) ? structuredClone(map.get(key)) : undefined };
                  queueMicrotask(() => tx.oncomplete?.());
                  return r;
                },
                add(row) {
                  const r = { result: row.name };
                  queueMicrotask(() => {
                    if (pendingFailOnce.has(row.name) || map.has(row.name)) {
                      pendingFailOnce.delete(row.name);
                      const err = new DOMException("Key already exists in object store", "ConstraintError");
                      tx.error = err;
                      tx.onabort?.();
                      return;
                    }
                    map.set(row.name, structuredClone(row));
                    tx.oncomplete?.();
                  });
                  return r;
                },
                put(row) {
                  const r = { result: row.name };
                  queueMicrotask(() => {
                    map.set(row.name, structuredClone(row));
                    tx.oncomplete?.();
                  });
                  return r;
                },
                delete(key) {
                  const r = { result: undefined };
                  queueMicrotask(() => {
                    map.delete(key);
                    tx.oncomplete?.();
                  });
                  return r;
                },
              };
            },
          };
          return tx;
        },
      };
      queueMicrotask(() => {
        req.result = db;
        req.onupgradeneeded?.();
        req.onsuccess?.();
      });
      return req;
    },
  };
}
