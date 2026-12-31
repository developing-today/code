import test from "node:test";
import assert from "node:assert/strict";
import crypto from "node:crypto";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { execFileSync } from "node:child_process";
import { fileURLToPath, pathToFileURL } from "node:url";

const __dirname = path.dirname(fileURLToPath(import.meta.url));
const EXPLORER_DIR = path.resolve(__dirname, "../..");
const REPO_ROOT = path.resolve(EXPLORER_DIR, "../..");
const ESBUILD_BIN = path.join(EXPLORER_DIR, "node_modules/.bin/esbuild");

import { fetchCartridgeBytes, sanitizeCartridgeRomUrl } from "../../system/system.mjs";
import { pokeAdapterMemory } from "../../system/debugger-panel.mjs";
import { createControllerPad } from "../../system/controller-pad.mjs";
import { createVmAudioController } from "../../system/vm-audio.mjs";
import { directory, warehouse } from "../../super/tube.mjs";

// ---------------------------------------------------------------------------
// Minimal synthetic DOM for controller-pad adversarial tests
// ---------------------------------------------------------------------------
function createFakeDom() {
  class FakeEl {
    constructor(tag) {
      this.tagName = String(tag).toUpperCase();
      this.className = "";
      this.type = "";
      this.textContent = "";
      this.children = [];
      this.attrs = new Map();
      this.listeners = new Map();
    }
    setAttribute(k, v) {
      this.attrs.set(k, String(v));
    }
    getAttribute(k) {
      return this.attrs.has(k) ? this.attrs.get(k) : null;
    }
    appendChild(child) {
      this.children.push(child);
      return child;
    }
    replaceChildren(...nodes) {
      this.children = [...nodes];
    }
    addEventListener(type, fn) {
      if (!this.listeners.has(type)) this.listeners.set(type, []);
      this.listeners.get(type).push(fn);
    }
    dispatch(type, ev = {}) {
      const fns = this.listeners.get(type) || [];
      for (const fn of fns) fn(ev);
    }
    findAll(pred, out = []) {
      if (pred(this)) out.push(this);
      for (const c of this.children) c.findAll(pred, out);
      return out;
    }
  }
  const doc = {
    createElement(tag) {
      return new FakeEl(tag);
    },
  };
  const mount = new FakeEl("div");
  mount.ownerDocument = doc;
  return { doc, mount };
}

// ---------------------------------------------------------------------------
// Minimal synthetic WebAudio context for vm-audio adversarial tests
// ---------------------------------------------------------------------------
function createFakeAudioContextClass({ throwOnCreateBuffer = false, throwOnCreateOscillator = false, throwOnStart = false } = {}) {
  const createdBuffers = [];
  class FakeAudioContext {
    constructor() {
      this.sampleRate = 44100;
      this.currentTime = 1.0;
      this.state = "running";
      this.destination = { kind: "destination" };
    }
    createGain() {
      return {
        gain: {
          value: 1,
          setValueAtTime() {},
          linearRampToValueAtTime() {},
        },
        connect() {},
        disconnect() {},
      };
    }
    createBuffer(channels, frameCount, sampleRate) {
      if (throwOnCreateBuffer) {
        throw new RangeError(`NotSupportedError: sampleRate ${sampleRate} out of range`);
      }
      const data = Array.from({ length: channels }, () => new Float32Array(frameCount));
      const buf = {
        numberOfChannels: channels,
        length: frameCount,
        sampleRate,
        getChannelData(i) {
          return data[i];
        },
      };
      createdBuffers.push(buf);
      return buf;
    }
    createBufferSource() {
      return {
        buffer: null,
        loop: false,
        playbackRate: { value: 1 },
        onended: null,
        connect() {},
        disconnect() {},
        start() {
          if (throwOnStart) throw new Error("InvalidStateError: source.start failed");
        },
        stop() {},
      };
    }
    createOscillator() {
      if (throwOnCreateOscillator) {
        throw new Error("InvalidStateError: createOscillator failed");
      }
      return {
        type: "square",
        frequency: {
          value: 440,
          setValueAtTime() {},
          linearRampToValueAtTime() {},
        },
        onended: null,
        connect() {},
        disconnect() {},
        start() {},
        stop() {},
      };
    }
    resume() {
      this.state = "running";
      return Promise.resolve();
    }
    suspend() {
      this.state = "suspended";
      return Promise.resolve();
    }
    close() {
      this.state = "closed";
      return Promise.resolve();
    }
  }
  return { FakeAudioContext, createdBuffers };
}

// ---------------------------------------------------------------------------
// Helper to bundle & import starter.ts into a temp directory cleaned up in finally
// ---------------------------------------------------------------------------
async function withStarterModule(fn) {
  const tmpDir = fs.mkdtempSync(path.join(os.tmpdir(), "r6-tier5-starter-"));
  const outFile = path.join(tmpDir, "starter.mjs");
  try {
    execFileSync(
      ESBUILD_BIN,
      [
        path.join(EXPLORER_DIR, "src/starter.ts"),
        "--bundle",
        "--format=esm",
        "--platform=neutral",
        `--outfile=${outFile}`,
      ],
      { cwd: REPO_ROOT, stdio: "pipe" },
    );
    const mod = await import(`${pathToFileURL(outFile).href}?t=${Date.now()}`);
    return await fn(mod);
  } finally {
    fs.rmSync(tmpDir, { recursive: true, force: true });
  }
}

// ===========================================================================
// A1: /try/system/rom proxy bounded reads & SHA-256 fallback to upstreamUrl
// ===========================================================================
test("T5.A1.1: handleSystemRomProxy rejects oversized Content-Length and oversized streams without exhausting memory (oracle: A1 32 MiB bounded ROM proxy read)", async () => {
  const index = JSON.parse(
    fs.readFileSync(path.join(EXPLORER_DIR, "src/vendored-cartridges.json"), "utf8"),
  );
  const mirroredEntry = index.cartridges.find(
    (c) => c.mirrored === true && c.vendorUrl && c.upstreamUrl && c.vendorUrl !== c.upstreamUrl,
  );
  assert.ok(mirroredEntry, "expected a mirrored cartridge in vendored-cartridges.json");

  await withStarterModule(async ({ handleSystemRomProxy, MAX_ROM_PROXY_BYTES }) => {
    assert.equal(MAX_ROM_PROXY_BYTES, 32 * 1024 * 1024);

    // 1. Oversized Content-Length header must be rejected before calling arrayBuffer()
    let arrayBufferCalled = 0;
    const resHeader = await handleSystemRomProxy(
      new Request(`https://example.test/try/system/rom?id=${encodeURIComponent(mirroredEntry.cartridgeId)}`),
      async () => ({
        ok: true,
        status: 200,
        headers: new Headers({ "content-length": String(64 * 1024 * 1024) }),
        body: null,
        async arrayBuffer() {
          arrayBufferCalled += 1;
          return new ArrayBuffer(0);
        },
      }),
    );
    assert.equal(resHeader.status, 502);
    assert.equal(arrayBufferCalled, 0, "oversized Content-Length must not invoke arrayBuffer()");

    // 2. Streaming body without Content-Length that exceeds 32 MiB must cancel the reader
    let cancelled = false;
    let chunksRead = 0;
    const resStream = await handleSystemRomProxy(
      new Request(`https://example.test/try/system/rom?id=${encodeURIComponent(mirroredEntry.cartridgeId)}`),
      async () => {
        const bigChunk = new Uint8Array(8 * 1024 * 1024);
        const stream = new ReadableStream({
          pull(controller) {
            chunksRead += 1;
            controller.enqueue(bigChunk);
          },
          cancel() {
            cancelled = true;
          },
        });
        return new Response(stream, { status: 200 });
      },
    );
    assert.equal(resStream.status, 502);
    assert.equal(cancelled, true, "oversized stream reader must be cancelled");
    assert.ok(chunksRead <= 12, `expected bounded chunk reads across 2 candidates, got ${chunksRead}`);
  });
});

test("T5.A1.2: handleSystemRomProxy falls back to upstreamUrl when vendorUrl returns 200 OK with corrupted bytes (oracle: A1 per-candidate SHA-256 fallback)", async () => {
  const realRomBytes = fs.readFileSync(
    path.join(REPO_ROOT, "pkgs/id/apps/chip8/cartridges/roms/1dcell.ch8"),
  );
  const expectedSha = crypto.createHash("sha256").update(realRomBytes).digest("hex");

  await withStarterModule(async ({ handleSystemRomProxy }) => {
    // 1. Candidate #1 (vendorUrl) returns 200 OK with corrupted bytes; candidate #2 (upstreamUrl) returns valid bytes -> 200 OK
    const calledSuccess = [];
    const resOk = await handleSystemRomProxy(
      new Request("https://example.test/try/system/rom?id=chip8%2F1dcell"),
      async (url) => {
        calledSuccess.push(String(url));
        if (calledSuccess.length === 1) {
          return new Response(new Uint8Array([1, 2, 3, 4]), { status: 200 });
        }
        return new Response(realRomBytes, { status: 200 });
      },
    );
    assert.equal(resOk.status, 200, "healthy upstreamUrl fallback must succeed with 200 OK");
    assert.equal(calledSuccess.length, 2, "both vendorUrl and upstreamUrl must be attempted");
    assert.notEqual(calledSuccess[0], calledSuccess[1]);
    assert.equal(resOk.headers.get("X-Rom-Sha256"), expectedSha);
    assert.deepEqual(new Uint8Array(await resOk.arrayBuffer()), new Uint8Array(realRomBytes));

    // 2. Both candidates return corrupted bytes -> tries both and returns 502 SHA-256 mismatch
    const calledFail = [];
    const resFail = await handleSystemRomProxy(
      new Request("https://example.test/try/system/rom?id=chip8%2F1dcell"),
      async (url) => {
        calledFail.push(String(url));
        return new Response(new Uint8Array([9, 8, 7, 6]), { status: 200 });
      },
    );
    assert.equal(resFail.status, 502);
    assert.equal(calledFail.length, 2);
    assert.match(await resFail.text(), /SHA-256/i);
  });
});

// ===========================================================================
// A2: fetchCartridgeBytes sanitizes entry.url
// ===========================================================================
test("T5.A2: sanitizeCartridgeRomUrl and fetchCartridgeBytes reject unsafe entry.url schemes, SSRF HTTP, credentials, control chars, and backslash/path traversal without calling fetchImpl (oracle: A2 URL sanitization boundary)", async () => {
  const badUrls = [
    "javascript:alert(1)",
    "http://169.254.169.254/latest/meta-data/",
    "data:application/octet-stream;base64,AAAA",
    "/try/../etc/passwd",
    "/try/%2e%2e/etc/passwd",
    "https://user:pass@example.com/rom.ch8",
    "https://example.com/a/../secret.ch8",
    "https://example.com/rom.ch8\r\nX-Injected: 1",
    "//evil.example/rom.ch8",
    "https://raw.githubusercontent.com\\..\\secret",
    "https://example.com\\foo\\..\\bar",
    "https:example.com/a/../secret",
    "https:/example.com/a/../secret",
  ];
  const fetched = [];
  const spyFetch = async (url) => {
    fetched.push(String(url));
    return new Response(new Uint8Array([0]), { status: 200 });
  };

  for (const badUrl of badUrls) {
    assert.equal(
      sanitizeCartridgeRomUrl(badUrl),
      null,
      `expected sanitizeCartridgeRomUrl to return null for unsafe URL: ${JSON.stringify(badUrl)}`,
    );
    await assert.rejects(
      () => fetchCartridgeBytes({ cartridgeId: "chip8/evil", url: badUrl }, spyFetch),
      /no ROM path configured/i,
      `expected fetchCartridgeBytes to reject unsafe URL: ${JSON.stringify(badUrl)}`,
    );
  }
  assert.deepEqual(fetched, [], "fetchImpl must never be called for unsafe entry.url values");
});

// ===========================================================================
// A3: pokeAdapterMemory rejects clamped out-of-bounds addresses
// ===========================================================================
test("T5.A3: pokeAdapterMemory rejects out-of-bounds address instead of silently clamping and corrupting last RAM byte (oracle: A3 no out-of-bounds memory write)", () => {
  const ram = new Uint8Array(4096);
  ram[4095] = 0xaa;
  let writeCalled = 0;
  const adapter = {
    writeMemory(addr, val) {
      writeCalled += 1;
      ram[addr] = val;
      return { ok: true };
    },
  };

  const oob = pokeAdapterMemory(adapter, "0x999999", "0x42", 4096);
  assert.equal(oob.ok, false);
  assert.equal(oob.readOnly, false);
  assert.match(oob.reason, /out of bounds/i);
  assert.equal(writeCalled, 0, "adapter.writeMemory must not be called for out-of-bounds address");
  assert.equal(ram[4095], 0xaa, "last byte of RAM must remain untouched");

  // Valid in-bounds boundary write at maxOff (0x0FFF) still succeeds
  const valid = pokeAdapterMemory(adapter, "0x0FFF", "0x42", 4096);
  assert.equal(valid.ok, true);
  assert.equal(valid.address, 4095);
  assert.equal(valid.byte, 0x42);
  assert.equal(ram[4095], 0x42);
});

// ===========================================================================
// A4: Built-in controller-pad stuck/clobbered key fixes & releaseAll()
// ===========================================================================
test("T5.A4: controller-pad releases previous key on same-pointerId switch, preserves external keyboard holds on pointerup, ignores cross-button pointerleave, and exposes releaseAll() (oracle: A4 controller input state machine)", () => {
  const { doc, mount } = createFakeDom();
  const downs = [];
  const ups = [];
  const pad = createControllerPad({
    mount,
    doc,
    systemDescriptor: { systemId: "nes", name: "NES" },
    onKeyDown: (k) => downs.push(k),
    onKeyUp: (k) => ups.push(k),
  });

  const allBtns = mount.findAll((el) => el.tagName === "BUTTON" && el.getAttribute("data-cpad-key"));
  const btnByKey = new Map(allBtns.map((b) => [b.getAttribute("data-cpad-key"), b]));
  const btnA = btnByKey.get("x");
  const btnB = btnByKey.get("z");
  assert.ok(btnA && btnB, "expected NES A ('x') and B ('z') buttons");

  // (4a) Same pointerId pressing A then B without intermediate pointerup releases A first
  btnA.dispatch("pointerdown", { pointerId: 1 });
  btnB.dispatch("pointerdown", { pointerId: 1 });
  btnB.dispatch("pointerup", { pointerId: 1 });
  assert.deepEqual(downs, ["x", "z"]);
  assert.deepEqual(ups, ["x", "z"]);

  downs.length = 0;
  ups.length = 0;

  // (4c) handleUp must NOT release a key still held externally by keyboard
  pad.setPressedKeys(new Set(["x"]));
  btnA.dispatch("pointerdown", { pointerId: 2 });
  btnA.dispatch("pointerup", { pointerId: 2 });
  assert.deepEqual(ups, [], "pointerup must not clobber externally held keyboard key");
  pad.setPressedKeys(new Set());

  downs.length = 0;
  ups.length = 0;

  // (4d) pointerleave on Button B must NOT release Button A held by same pointerId
  btnA.dispatch("pointerdown", { pointerId: 3 });
  btnB.dispatch("pointerleave", { pointerId: 3 });
  assert.deepEqual(ups, [], "pointerleave on Button B must not release Button A");
  assert.equal(btnA.getAttribute("data-pressed"), "true");

  // (4b) releaseAll() clears active pointers & data-pressed, and subsequent pointerdown fires onKeyDown
  assert.equal(typeof pad.releaseAll, "function", "createControllerPad must expose releaseAll()");
  pad.releaseAll();
  assert.deepEqual(ups, ["x"]);
  assert.equal(btnA.getAttribute("data-pressed"), "false");

  downs.length = 0;
  btnA.dispatch("pointerdown", { pointerId: 4 });
  assert.deepEqual(downs, ["x"], "pointerdown after releaseAll() must fire onKeyDown");
  pad.destroy();
});

// ===========================================================================
// A5: Host WebAudio NaN/Inf normalization, invalid channel rejection & try/catch
// ===========================================================================
test("T5.A5: vm-audio normalizes NaN/Inf PCM samples without DC pop, rejects invalid channels, and catches WebAudio errors cleanly (oracle: A5 host WebAudio resilience)", () => {
  // (5a) NaN -> 0, +Infinity -> 1, -Infinity -> -1, 0 -> 0
  const { FakeAudioContext, createdBuffers } = createFakeAudioContextClass();
  const ctrl = createVmAudioController({ AudioContextClass: FakeAudioContext });
  ctrl.unlock();
  const ok = ctrl.pushPcm({
    sampleRate: 44100,
    channels: 1,
    samples: [Number.NaN, Number.POSITIVE_INFINITY, Number.NEGATIVE_INFINITY, 0],
  });
  assert.equal(ok, true);
  assert.equal(createdBuffers.length, 1);
  const ch0 = Array.from(createdBuffers[0].getChannelData(0));
  assert.deepEqual(ch0, [0, 1, -1, 0]);

  // (5c) Explicit invalid channels (0, -1, 3, NaN) must be rejected
  for (const badCh of [0, -1, 3, Number.NaN]) {
    assert.equal(
      ctrl.pushPcm({ sampleRate: 44100, channels: badCh, samples: new Int16Array(16) }),
      false,
      `expected pushPcm to reject channels=${String(badCh)}`,
    );
  }
  ctrl.destroy();

  // (5b) Throwing createBuffer / start / createOscillator must never crash the run loop
  const { FakeAudioContext: ThrowBufCtx } = createFakeAudioContextClass({ throwOnCreateBuffer: true });
  const cBuf = createVmAudioController({ AudioContextClass: ThrowBufCtx });
  cBuf.unlock();
  assert.equal(
    cBuf.pushPcm({ sampleRate: 1, channels: 2, samples: new Int16Array(16) }),
    false,
  );
  cBuf.destroy();

  const { FakeAudioContext: ThrowStartCtx } = createFakeAudioContextClass({ throwOnStart: true });
  const cStart = createVmAudioController({ AudioContextClass: ThrowStartCtx });
  cStart.unlock();
  assert.equal(
    cStart.pushPcm({ sampleRate: 44100, channels: 2, samples: new Int16Array(16) }),
    false,
  );
  cStart.destroy();

  const { FakeAudioContext: ThrowOscCtx } = createFakeAudioContextClass({ throwOnCreateOscillator: true });
  const cOsc = createVmAudioController({ AudioContextClass: ThrowOscCtx });
  cOsc.unlock();
  const scheduled = cOsc.pushEvents("wasm4", [
    { kind: "tone", freq1: 440, duration: 10, volume: 50, flags: 0 },
  ]);
  assert.equal(scheduled, 0);
  cOsc.destroy();
});

test("T5.A5.2: vm-audio pushPcm clamps Float32Array/Float64Array samples directly to [-1, 1] without i16 attenuation while preserving Int16Array scaling (oracle: R2-A2 float vs i16 PCM normalization)", () => {
  const { FakeAudioContext, createdBuffers } = createFakeAudioContextClass();
  const ctrl = createVmAudioController({ AudioContextClass: FakeAudioContext });
  ctrl.unlock();

  // Float32Array mono: [0.5, -0.5, 2.5, -2.5, NaN, Infinity, -Infinity] -> [0.5, -0.5, 1, -1, 0, 1, -1]
  const f32Ok = ctrl.pushPcm({
    sampleRate: 44100,
    channels: 1,
    samples: new Float32Array([
      0.5,
      -0.5,
      2.5,
      -2.5,
      Number.NaN,
      Number.POSITIVE_INFINITY,
      Number.NEGATIVE_INFINITY,
    ]),
  });
  assert.equal(f32Ok, true);
  assert.deepEqual(
    Array.from(createdBuffers[0].getChannelData(0)),
    [0.5, -0.5, 1, -1, 0, 1, -1],
  );

  // Float64Array stereo: preserves exact normalized range without -90.3 dB attenuation
  const f64Ok = ctrl.pushPcm({
    sampleRate: 44100,
    channels: 2,
    samples: new Float64Array([0.5, -0.5, Number.NaN, Number.POSITIVE_INFINITY]),
  });
  assert.equal(f64Ok, true);
  assert.deepEqual(Array.from(createdBuffers[1].getChannelData(0)), [0.5, 0]);
  assert.deepEqual(Array.from(createdBuffers[1].getChannelData(1)), [-0.5, 1]);

  // Int16Array still scales by 32767 / 32768
  const i16Ok = ctrl.pushPcm({
    sampleRate: 44100,
    channels: 1,
    samples: new Int16Array([16384, -16384, 32767, -32768]),
  });
  assert.equal(i16Ok, true);
  const i16Out = Array.from(createdBuffers[2].getChannelData(0));
  assert.ok(Math.abs(i16Out[0] - 0.5) < 1e-4, `expected ~0.5 for +16384, got ${i16Out[0]}`);
  assert.equal(i16Out[1], -0.5);
  assert.equal(i16Out[2], 1);
  assert.equal(i16Out[3], -1);

  ctrl.destroy();
});

// ===========================================================================
// B1 & B2: M5 replay-overlay metadata & token-boundary app classifications
// ===========================================================================
test("T5.B1: All 5 M5 Roc games have hasReplayOverlay=true and qualityTier='arcade' in app-metadata.json and packaged.json (oracle: B1 replay-overlay capability metadata)", () => {
  const meta = JSON.parse(
    fs.readFileSync(path.join(EXPLORER_DIR, "src/app-metadata.json"), "utf8"),
  );
  const packaged = JSON.parse(
    fs.readFileSync(path.join(EXPLORER_DIR, "src/packaged.json"), "utf8"),
  );
  const packagedById = new Map(packaged.map((a) => [a.id, a]));
  const m5Games = ["well-plunge", "hex-pulse", "gravity-flip", "signal-circuit", "mirror-vault"];

  for (const id of m5Games) {
    assert.equal(meta[id]?.hasReplayOverlay, true, `${id} app-metadata.json hasReplayOverlay`);
    assert.equal(meta[id]?.qualityTier, "arcade", `${id} app-metadata.json qualityTier`);
    assert.equal(packagedById.get(id)?.hasReplayOverlay, true, `${id} packaged.json hasReplayOverlay`);
    assert.equal(packagedById.get(id)?.qualityTier, "arcade", `${id} packaged.json qualityTier`);
  }
});

test("T5.B2: codenames, diff-patch-view, hashi-bridges, and signal-circuit are classified accurately without raw-substring collisions (oracle: B2 token-boundary app classification)", () => {
  const meta = JSON.parse(
    fs.readFileSync(path.join(EXPLORER_DIR, "src/app-metadata.json"), "utf8"),
  );

  assert.equal(meta["codenames"]?.category, "game");
  assert.equal(meta["codenames"]?.primaryGenre, "word");
  assert.notEqual(meta["codenames"]?.primaryGenre, "calculator");

  assert.equal(meta["diff-patch-view"]?.category, "tool");
  assert.equal(meta["diff-patch-view"]?.primaryGenre, "dev-tool");
  assert.notEqual(meta["diff-patch-view"]?.category, "simulation");

  assert.equal(meta["hashi-bridges"]?.category, "game");
  assert.equal(meta["hashi-bridges"]?.primaryGenre, "puzzle");
  assert.notEqual(meta["hashi-bridges"]?.primaryGenre, "card");

  assert.equal(meta["signal-circuit"]?.category, "game");
  assert.equal(meta["signal-circuit"]?.primaryGenre, "puzzle");
});

// ===========================================================================
// B3: vendor_sync.py anchored 429, RFC 9110 HTTP-date Retry-After, atomic write
// ===========================================================================
test("T5.B3: vendor_sync.py anchors HTTP 429 detection, parses RFC 9110 HTTP-date Retry-After, and writes lockfiles atomically (oracle: B3 vendor_sync rate-limit and atomic checkpoint)", () => {
  const pyCode = `
import json, sys, tempfile
from datetime import datetime, timedelta, timezone
from email.utils import format_datetime
from pathlib import Path
sys.path.insert(0, str(Path("pkgs/id/scripts").resolve()))
import vendor_sync

assert vendor_sync._is_rate_limit_error("gh: HTTP 500 (https://api.github.com/repos/org/game-429)") is False
assert vendor_sync._is_rate_limit_error("gh: HTTP 429 Too Many Requests") is True
assert vendor_sync._is_rate_limit_error("status=429") is True

fut = datetime.now(timezone.utc) + timedelta(seconds=20)
val = vendor_sync._parse_retry_after(f"Retry-After: {format_datetime(fut, usegmt=True)}")
assert val is not None and 0 < val <= vendor_sync.GH_API_MAX_BACKOFF_SECONDS
past = datetime.now(timezone.utc) - timedelta(seconds=20)
assert vendor_sync._parse_retry_after(f"Retry-After: {format_datetime(past, usegmt=True)}") is None

with tempfile.TemporaryDirectory() as td:
    p = Path(td) / "lock.json"
    vendor_sync._atomic_write_json(p, {"ok": True})
    assert json.loads(p.read_text(encoding="utf-8")) == {"ok": True}
    assert [x.name for x in Path(td).iterdir()] == ["lock.json"]

print("OK")
`;
  const out = execFileSync("python3", ["-I", "-c", pyCode], {
    cwd: REPO_ROOT,
    encoding: "utf8",
  });
  assert.equal(out.trim(), "OK");
});

// ===========================================================================
// B4: catalog.py validate_vendored_cartridges_index rejects self-ref/duplicate duplicateSources
// ===========================================================================
test("T5.B4: catalog.py validate_vendored_cartridges_index rejects self-referencing and duplicate duplicateSources entries (oracle: B4 duplicateSources invariant)", () => {
  const pyCode = `
import copy, json, sys
from pathlib import Path
sys.path.insert(0, str(Path("pkgs/id-explorer").resolve()))
import catalog

doc = json.loads(Path("pkgs/id-explorer/src/vendored-cartridges.json").read_text(encoding="utf-8"))
# Baseline must validate cleanly
catalog.validate_vendored_cartridges_index(doc)

# 1. Self-referencing duplicateSources must raise ValueError
t1 = copy.deepcopy(doc)
row = t1["cartridges"][0]
row["duplicateSources"] = [f"{row['sourceId']}:{row['cartridgeId']}"]
try:
    catalog.validate_vendored_cartridges_index(t1)
    raise SystemExit("FAIL: self-referencing duplicateSources accepted")
except ValueError as exc:
    assert "itself" in str(exc), f"unexpected error: {exc}"

# 2. Duplicate entries inside duplicateSources must raise ValueError
t2 = copy.deepcopy(doc)
row2 = t2["cartridges"][0]
row2["duplicateSources"] = ["other-src:other/id", "other-src:other/id"]
try:
    catalog.validate_vendored_cartridges_index(t2)
    raise SystemExit("FAIL: duplicate entries in duplicateSources accepted")
except ValueError as exc:
    assert "duplicate" in str(exc).lower(), f"unexpected error: {exc}"

print("OK")
`;
  const out = execFileSync("python3", ["-I", "-c", pyCode], {
    cwd: REPO_ROOT,
    encoding: "utf8",
  });
  assert.equal(out.trim(), "OK");
});

// ===========================================================================
// B5: super/tube.mjs buildPlacementIndex dedupes by id & directory() guards negative/NaN
// ===========================================================================
test("T5.B5: super/tube.mjs deduplicates duplicate placement ids and guards directory() against negative and non-finite indices (oracle: B5 warehouse placement and directory bounds)", () => {
  for (const badIdx of [-1, -24, -999999, Number.NaN, Number.NEGATIVE_INFINITY, Number.POSITIVE_INFINITY]) {
    const pos = directory(badIdx);
    assert.deepEqual(pos, { x: 0, y: 0 }, `directory(${String(badIdx)}) must return { x: 0, y: 0 }`);
    assert.ok(Number.isInteger(pos.x) && Number.isInteger(pos.y));
  }

  const catalog = [
    { id: "rally", title: "Comet Rally", launch: "/try/player/?app=comet-rally" },
  ];
  const wh = warehouse({
    player: { x: 0, y: 0 },
    catalog,
    people: () => [],
    online: () => true,
    local: (_k, f) => f,
    save: () => {},
    panel: () => null,
    onClose: () => {},
    close: () => {},
    say: () => {},
    sound: () => {},
    transit: () => {},
    launch: () => {},
  });
  wh.setPlacements([
    { id: "rally", title: "Rally 1", worldPos: { x: 100, y: -100 }, slot: { x: 0, y: 0, slotIndex: 0 } },
    { id: "rally", title: "Rally 2", worldPos: { x: 200, y: -100 }, slot: { x: 0, y: 0, slotIndex: 1 } },
  ]);
  const objs = wh.objects(0, 0).filter((o) => o.kind === "cabinet" && o.game?.id === "rally");
  assert.equal(objs.length, 1, "duplicate placement rows with same id must render at most 1 cabinet");
});
