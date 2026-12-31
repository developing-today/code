import assert from "node:assert/strict";
import crypto from "node:crypto";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { spawnSync } from "node:child_process";
import { fileURLToPath, pathToFileURL } from "node:url";

const HERE = path.dirname(fileURLToPath(import.meta.url));
export const REPO_ROOT = path.resolve(HERE, "../../../..");

export const SHA40_RE = /^[0-9a-f]{40}$/;
export const SHA256_RE = /^[0-9a-f]{64}$/;
export const GITHUB_COMMIT_TREE_RE =
  /^https:\/\/github\.com\/[A-Za-z0-9_.-]+\/[A-Za-z0-9_.-]+\/(?:tree|blob)\/([0-9a-f]{40})(?:\/.*)?$/;
export const VENDOR_MIRROR_URL_RE =
  /^https:\/\/github\.com\/developing-today-vendored\/[A-Za-z0-9_.-]+\/(?:tree|blob)\/([0-9a-f]{40})(?:\/.*)?$/;
export const FORBIDDEN_BRANCH_OR_TAG_REF_RE =
  /^https:\/\/github\.com\/[^/]+\/[^/]+\/(?:tree|blob)\/(?![0-9a-f]{40}(?:\/|$))/;

export const NEW_RETRO_SYSTEMS = Object.freeze([
  "dos",
  "snes",
  "genesis",
  "psx",
  "n64",
]);

export const ALLOWED_LICENSE_STATES = Object.freeze([
  "declared",
  "detected",
  "disagreement",
  "unknown",
]);

export const CHILD_EPIC_GAMES = Object.freeze([
  "copper-current",
  "echo-bats",
  "sundial-sprint",
  "canopy-courier",
]);

export function repoPath(...parts) {
  return path.join(REPO_ROOT, ...parts);
}

export function fileExists(absPath) {
  try {
    fs.accessSync(absPath, fs.constants.R_OK);
    return true;
  } catch {
    return false;
  }
}

export function readText(absPath) {
  return fs.readFileSync(absPath, "utf8");
}

export function readJson(absPath) {
  return JSON.parse(readText(absPath));
}

export function sha256Bytes(bytes) {
  return crypto.createHash("sha256").update(bytes).digest("hex");
}

export function sha256File(absPath) {
  return sha256Bytes(fs.readFileSync(absPath));
}

export function isCommitPinnedGitHubUrl(url) {
  if (typeof url !== "string") return false;
  return GITHUB_COMMIT_TREE_RE.test(url);
}

export function isVendorMirrorUrl(url) {
  if (typeof url !== "string") return false;
  return VENDOR_MIRROR_URL_RE.test(url);
}

export async function dynamicImportRepo(relPath) {
  const abs = repoPath(relPath);
  assert.ok(
    fileExists(abs),
    `Expected module to exist at ${relPath} (resolved: ${abs})`,
  );
  return import(pathToFileURL(abs).href);
}

export function runPython(scriptRelPath, args = [], opts = {}) {
  const abs = repoPath(scriptRelPath);
  assert.ok(
    fileExists(abs),
    `Expected Python script to exist at ${scriptRelPath}`,
  );
  const res = spawnSync("python3", [abs, ...args], {
    cwd: opts.cwd ?? REPO_ROOT,
    env: { ...process.env, ...(opts.env ?? {}) },
    encoding: "utf8",
    timeout: opts.timeout ?? 30_000,
  });
  return {
    status: res.status,
    signal: res.signal,
    stdout: res.stdout ?? "",
    stderr: res.stderr ?? "",
    combined: `${res.stdout ?? ""}\n${res.stderr ?? ""}`,
    error: res.error ?? null,
  };
}

export function runGit(cwd, args, { allowFail = false } = {}) {
  const res = spawnSync("git", args, {
    cwd,
    env: {
      ...process.env,
      GIT_AUTHOR_NAME: "E2E Test",
      GIT_AUTHOR_EMAIL: "e2e@example.test",
      GIT_COMMITTER_NAME: "E2E Test",
      GIT_COMMITTER_EMAIL: "e2e@example.test",
    },
    encoding: "utf8",
    timeout: 15_000,
  });
  if (!allowFail && res.status !== 0) {
    throw new Error(
      `git ${args.join(" ")} failed (${res.status}): ${res.stderr || res.stdout}`,
    );
  }
  return res;
}

export function createTempDir(t, prefix = "id-e2e-r2-") {
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), prefix));
  if (t && typeof t.after === "function") {
    t.after(() => {
      fs.rmSync(dir, { recursive: true, force: true });
    });
  }
  return dir;
}

export function createSyntheticCartridgeRepo(
  t,
  {
    name = "synthetic-carts",
    licenseText = "MIT License\n\nPermission is hereby granted, free of charge, to any person obtaining a copy...",
    cartridges = [
      { filename: "alpha.ch8", bytes: Uint8Array.from([0x00, 0xe0, 0x60, 0x01, 0x12, 0x00]) },
      { filename: "beta.ch8", bytes: Uint8Array.from([0x00, 0xe0, 0x61, 0x02, 0x12, 0x00]) },
    ],
  } = {},
) {
  const root = createTempDir(t, `id-e2e-${name}-`);
  const repoDir = path.join(root, name);
  fs.mkdirSync(path.join(repoDir, "roms"), { recursive: true });
  fs.writeFileSync(path.join(repoDir, "LICENSE"), licenseText, "utf8");
  for (const cart of cartridges) {
    fs.writeFileSync(path.join(repoDir, "roms", cart.filename), cart.bytes);
  }
  runGit(repoDir, ["init", "-b", "main"]);
  runGit(repoDir, ["add", "."]);
  runGit(repoDir, ["commit", "-m", "Initial synthetic cartridges"]);
  const headSha = () => runGit(repoDir, ["rev-parse", "HEAD"]).stdout.trim();
  return {
    root,
    repoDir,
    get commitSha() {
      return headSha();
    },
    commitChange(mutator, message = "Update synthetic cartridges") {
      mutator(repoDir);
      runGit(repoDir, ["add", "-A"]);
      runGit(repoDir, ["commit", "-m", message]);
      return headSha();
    },
  };
}

export function createMemoryStorage(initial = {}) {
  const map = new Map(Object.entries(initial).map(([k, v]) => [String(k), String(v)]));
  return {
    get length() {
      return map.size;
    },
    key(index) {
      return [...map.keys()][index] ?? null;
    },
    getItem(key) {
      const k = String(key);
      return map.has(k) ? map.get(k) : null;
    },
    setItem(key, value) {
      map.set(String(key), String(value));
    },
    removeItem(key) {
      map.delete(String(key));
    },
    clear() {
      map.clear();
    },
    _dump() {
      return Object.fromEntries(map.entries());
    },
  };
}

class FakeClassList {
  constructor(el) {
    this._el = el;
  }
  _set() {
    const raw = this._el._attrs.get("class") ?? "";
    return new Set(raw.split(/\s+/).filter(Boolean));
  }
  _write(set) {
    const val = [...set].join(" ");
    if (val) this._el._attrs.set("class", val);
    else this._el._attrs.delete("class");
  }
  add(...tokens) {
    const s = this._set();
    for (const tok of tokens) if (tok) s.add(tok);
    this._write(s);
  }
  remove(...tokens) {
    const s = this._set();
    for (const tok of tokens) s.delete(tok);
    this._write(s);
  }
  contains(token) {
    return this._set().has(token);
  }
  toggle(token, force) {
    const s = this._set();
    const shouldHave = force === undefined ? !s.has(token) : Boolean(force);
    if (shouldHave) s.add(token);
    else s.delete(token);
    this._write(s);
    return shouldHave;
  }
}

class FakeNode {
  constructor(nodeType, ownerDocument) {
    this.nodeType = nodeType;
    this.ownerDocument = ownerDocument;
    this.parentNode = null;
    this.childNodes = [];
    this._listeners = new Map();
  }
  get children() {
    return this.childNodes.filter((n) => n.nodeType === 1);
  }
  get firstChild() {
    return this.childNodes[0] ?? null;
  }
  get lastChild() {
    return this.childNodes[this.childNodes.length - 1] ?? null;
  }
  get isConnected() {
    let cur = this;
    while (cur) {
      if (cur === this.ownerDocument) return true;
      cur = cur.parentNode;
    }
    return false;
  }
  appendChild(child) {
    if (child.parentNode) {
      child.parentNode.removeChild(child);
    }
    child.parentNode = this;
    this.childNodes.push(child);
    return child;
  }
  insertBefore(newNode, refNode) {
    if (!refNode) return this.appendChild(newNode);
    if (newNode.parentNode) newNode.parentNode.removeChild(newNode);
    const idx = this.childNodes.indexOf(refNode);
    if (idx < 0) return this.appendChild(newNode);
    newNode.parentNode = this;
    this.childNodes.splice(idx, 0, newNode);
    return newNode;
  }
  removeChild(child) {
    const idx = this.childNodes.indexOf(child);
    if (idx >= 0) {
      this.childNodes.splice(idx, 1);
      child.parentNode = null;
    }
    return child;
  }
  replaceChildren(...nodes) {
    for (const c of [...this.childNodes]) this.removeChild(c);
    for (const n of nodes) {
      if (typeof n === "string") {
        this.appendChild(this.ownerDocument.createTextNode(n));
      } else if (n) {
        this.appendChild(n);
      }
    }
  }
  remove() {
    if (this.parentNode) this.parentNode.removeChild(this);
  }
  addEventListener(type, listener, options = undefined) {
    if (typeof listener !== "function") return;
    let map = this._listeners.get(type);
    if (!map) {
      map = new Map();
      this._listeners.set(type, map);
    }
    const once = Boolean(options && typeof options === "object" && options.once);
    map.set(listener, { once });
  }
  removeEventListener(type, listener) {
    const map = this._listeners.get(type);
    if (map) map.delete(listener);
  }
  dispatchEvent(event) {
    const ev =
      typeof event === "string"
        ? { type: event, bubbles: true, cancelable: true }
        : { bubbles: true, cancelable: true, ...event };
    ev.target = ev.target ?? this;
    ev.defaultPrevented = false;
    ev.preventDefault = ev.preventDefault ?? (() => { ev.defaultPrevented = true; });
    ev.stopPropagation = ev.stopPropagation ?? (() => { ev._stopped = true; });
    const connectedAtDispatch = this.isConnected;
    let cur = this;
    while (cur) {
      ev.currentTarget = cur;
      const map = cur._listeners.get(ev.type);
      if (map) {
        for (const [fn, meta] of [...map.entries()]) {
          if (meta.once) map.delete(fn);
          fn.call(cur, ev);
        }
      }
      if (!ev.bubbles || ev._stopped) break;
      cur = cur.parentNode;
    }
    if (
      connectedAtDispatch &&
      ev.bubbles &&
      !ev._stopped &&
      this.ownerDocument?.defaultView &&
      cur !== this.ownerDocument.defaultView
    ) {
      const winMap = this.ownerDocument.defaultView._listeners.get(ev.type);
      if (winMap) {
        ev.currentTarget = this.ownerDocument.defaultView;
        for (const [fn, meta] of [...winMap.entries()]) {
          if (meta.once) winMap.delete(fn);
          fn.call(this.ownerDocument.defaultView, ev);
        }
      }
    }
    return !ev.defaultPrevented;
  }
}

class FakeTextNode extends FakeNode {
  constructor(text, ownerDocument) {
    super(3, ownerDocument);
    this._text = String(text ?? "");
  }
  get textContent() {
    return this._text;
  }
  set textContent(v) {
    this._text = String(v ?? "");
  }
}

function matchesSimpleSelector(el, selector) {
  const s = selector.trim();
  if (!s || el.nodeType !== 1) return false;
  if (s === "*") return true;
  let rem = s;
  const tagMatch = rem.match(/^([a-zA-Z][a-zA-Z0-9-]*)/);
  if (tagMatch) {
    if (el.tagName.toLowerCase() !== tagMatch[1].toLowerCase()) return false;
    rem = rem.slice(tagMatch[0].length);
  }
  while (rem.length > 0) {
    if (rem.startsWith("#")) {
      const m = rem.match(/^#([A-Za-z0-9_-]+)/);
      if (!m || el.id !== m[1]) return false;
      rem = rem.slice(m[0].length);
    } else if (rem.startsWith(".")) {
      const m = rem.match(/^\.([A-Za-z0-9_-]+)/);
      if (!m || !el.classList.contains(m[1])) return false;
      rem = rem.slice(m[0].length);
    } else if (rem.startsWith("[")) {
      const m = rem.match(/^\[([A-Za-z0-9_-]+)(?:=(?:"([^"]*)"|'([^']*)'|([^\]]*)))?\]/);
      if (!m) return false;
      const attrName = m[1];
      const expected = m[2] ?? m[3] ?? m[4];
      if (!el.hasAttribute(attrName)) return false;
      if (expected !== undefined && el.getAttribute(attrName) !== expected) return false;
      rem = rem.slice(m[0].length);
    } else {
      return false;
    }
  }
  return true;
}

function matchesSelector(el, selector) {
  for (const part of selector.split(",")) {
    const tokens = part.trim().split(/\s+/).filter(Boolean);
    if (tokens.length === 0) continue;
    if (!matchesSimpleSelector(el, tokens[tokens.length - 1])) continue;
    let cur = el.parentNode;
    let idx = tokens.length - 2;
    while (idx >= 0 && cur && cur.nodeType === 1) {
      if (matchesSimpleSelector(cur, tokens[idx])) {
        idx -= 1;
      }
      cur = cur.parentNode;
    }
    if (idx < 0) return true;
  }
  return false;
}

class FakeElement extends FakeNode {
  constructor(tagName, ownerDocument) {
    super(1, ownerDocument);
    this.tagName = String(tagName).toUpperCase();
    this._attrs = new Map();
    this.style = {};
    this.classList = new FakeClassList(this);
    this.value = "";
    this.checked = false;
    this.disabled = false;
    this.hidden = false;
    this.tabIndex = -1;
    this.dataset = new Proxy(
      {},
      {
        get: (_, prop) => {
          if (typeof prop !== "string") return undefined;
          const attr = "data-" + prop.replace(/[A-Z]/g, (m) => `-${m.toLowerCase()}`);
          return this._attrs.get(attr);
        },
        set: (_, prop, val) => {
          if (typeof prop !== "string") return false;
          const attr = "data-" + prop.replace(/[A-Z]/g, (m) => `-${m.toLowerCase()}`);
          this._attrs.set(attr, String(val));
          return true;
        },
      },
    );
  }
  get id() {
    return this._attrs.get("id") ?? "";
  }
  set id(v) {
    this._attrs.set("id", String(v));
  }
  get className() {
    return this._attrs.get("class") ?? "";
  }
  set className(v) {
    this._attrs.set("class", String(v));
  }
  get href() {
    return this._attrs.get("href") ?? "";
  }
  set href(v) {
    this._attrs.set("href", String(v));
  }
  get type() {
    return this._attrs.get("type") ?? "";
  }
  set type(v) {
    this._attrs.set("type", String(v));
  }
  get textContent() {
    return this.childNodes.map((c) => c.textContent).join("");
  }
  set textContent(v) {
    this.childNodes.length = 0;
    const str = String(v ?? "");
    if (str.length > 0) {
      this.appendChild(this.ownerDocument.createTextNode(str));
    }
  }
  get innerText() {
    return this.textContent;
  }
  set innerText(v) {
    this.textContent = v;
  }
  get innerHTML() {
    return "";
  }
  set innerHTML(v) {
    this.ownerDocument.innerHTMLWrites += 1;
    this.textContent = String(v ?? "");
  }
  setAttribute(name, value) {
    this._attrs.set(String(name), String(value));
  }
  getAttribute(name) {
    const k = String(name);
    return this._attrs.has(k) ? this._attrs.get(k) : null;
  }
  hasAttribute(name) {
    return this._attrs.has(String(name));
  }
  removeAttribute(name) {
    this._attrs.delete(String(name));
  }
  focus() {
    this.ownerDocument.activeElement = this;
  }
  blur() {
    if (this.ownerDocument.activeElement === this) {
      this.ownerDocument.activeElement = this.ownerDocument.body;
    }
  }
  click() {
    this.dispatchEvent({ type: "click", bubbles: true, cancelable: true });
  }
  querySelectorAll(selector) {
    const out = [];
    const walk = (node) => {
      for (const child of node.children) {
        if (matchesSelector(child, selector)) out.push(child);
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

export function createFakeDocument() {
  const win = {
    _listeners: new Map(),
    addEventListener(type, fn, options = undefined) {
      if (typeof fn !== "function") return;
      let m = this._listeners.get(type);
      if (!m) {
        m = new Map();
        this._listeners.set(type, m);
      }
      const once = Boolean(options && typeof options === "object" && options.once);
      m.set(fn, { once });
    },
    removeEventListener(type, fn) {
      this._listeners.get(type)?.delete(fn);
    },
    dispatchEvent(ev) {
      const e = typeof ev === "string" ? { type: ev } : ev;
      const m = this._listeners.get(e.type);
      if (m) {
        for (const [fn, meta] of [...m.entries()]) {
          if (meta.once) m.delete(fn);
          fn.call(this, e);
        }
      }
      return true;
    },
  };
  const doc = new FakeNode(9, null);
  doc.ownerDocument = doc;
  doc.defaultView = win;
  doc.innerHTMLWrites = 0;
  doc.activeElement = null;
  doc.createElement = (tag) => new FakeElement(tag, doc);
  doc.createTextNode = (text) => new FakeTextNode(text, doc);
  doc.documentElement = doc.createElement("html");
  doc.head = doc.createElement("head");
  doc.body = doc.createElement("body");
  doc.documentElement.appendChild(doc.head);
  doc.documentElement.appendChild(doc.body);
  doc.appendChild(doc.documentElement);
  doc.querySelectorAll = (sel) => doc.documentElement.querySelectorAll(sel);
  doc.querySelector = (sel) => doc.documentElement.querySelector(sel);
  win.document = doc;
  return { document: doc, window: win };
}

export function inspectWasmImports(wasmBytes) {
  const mod = new WebAssembly.Module(wasmBytes);
  return WebAssembly.Module.imports(mod);
}

export function listFilesRecursive(dir, filterFn = () => true) {
  const out = [];
  if (!fileExists(dir)) return out;
  const walk = (cur) => {
    for (const entry of fs.readdirSync(cur, { withFileTypes: true })) {
      const full = path.join(cur, entry.name);
      if (entry.isDirectory()) walk(full);
      else if (filterFn(full)) out.push(full);
    }
  };
  walk(dir);
  return out.sort();
}

const CORE_WASM_ALIASES = Object.freeze({
  superchip: { dir: "chip8", file: "chip8_core.wasm" },
  xochip: { dir: "chip8", file: "chip8_core.wasm" },
  gbc: { dir: "gb", file: "gb_core.wasm" },
});

function resolveCoreWasmBytes(systemId) {
  const alias = CORE_WASM_ALIASES[systemId];
  const dir = alias ? alias.dir : systemId;
  const file = alias ? alias.file : `${systemId.replace(/-/g, "_")}_core.wasm`;
  const corePath = repoPath("pkgs/id-explorer/platforms/fixtures", dir, "core", file);
  return fileExists(corePath) ? new Uint8Array(fs.readFileSync(corePath)) : null;
}

export function instantiateAdapter(mod, systemId, options = undefined) {
  let effectiveOptions = options;
  if (!options || (options.coreWasmBytes === undefined && options.coreWasmModule === undefined)) {
    const coreWasmBytes = resolveCoreWasmBytes(systemId);
    if (coreWasmBytes) {
      effectiveOptions = options ? { ...options, coreWasmBytes } : { coreWasmBytes };
    }
  }
  if (typeof mod.createAdapter === "function") {
    return effectiveOptions === undefined ? mod.createAdapter() : mod.createAdapter(effectiveOptions);
  }
  const pascal = systemId
    .split("-")
    .map((s) => s.charAt(0).toUpperCase() + s.slice(1))
    .join("");
  const factoryName = `create${pascal}Adapter`;
  if (typeof mod[factoryName] === "function") {
    return effectiveOptions === undefined ? mod[factoryName]() : mod[factoryName](effectiveOptions);
  }
  throw new Error(
    `Adapter module for '${systemId}' exports neither createAdapter nor ${factoryName}`,
  );
}

export function sampleCartridgeManifest(overrides = {}) {
  return {
    schema: "id.cartridge-manifest/v1",
    cartridgeId: "chip8/demo-cart",
    systemId: "chip8",
    profileId: "chip8",
    title: "Demo Cart",
    creator: "Test Author",
    releaseDate: "2026-01-15",
    spdx: "CC0-1.0",
    upstreamUrl:
      "https://github.com/example-org/demo-carts/blob/0123456789abcdef0123456789abcdef01234567/demo.ch8",
    upstreamRevision: "0123456789abcdef0123456789abcdef01234567",
    sha256: "a".repeat(64),
    sizeBytes: 256,
    description: "Deterministic test cartridge.",
    licenseEvidence: "CC0-1.0 declared in upstream LICENSE",
    quirks: {},
    keyMap: {},
    deepLink: `/try/system/chip8/cart/demo-cart/?sha256=${"a".repeat(16)}`,
    ...overrides,
  };
}

export function runOfflineVendorDiscovery({
  repoDir,
  sourcesConfig,
  commitSha,
  prevLock = null,
}) {
  const script = `
import importlib.util, json, sys
from pathlib import Path

payload = json.loads(sys.stdin.read())
vs_path = Path(payload["vendorSyncPath"])
spec = importlib.util.spec_from_file_location("vendor_sync", vs_path)
vs = importlib.util.module_from_spec(spec)
spec.loader.exec_module(vs)

repo_dir = Path(payload["repoDir"])
sources_cfg = payload["sourcesConfig"]
commit_sha = payload["commitSha"]
prev_lock = payload["prevLock"]
vendor_org = sources_cfg["vendorOrg"]

cfg_errors = vs.validate_sources_config(sources_cfg)
if cfg_errors:
    print(json.dumps({"ok": False, "stage": "config", "errors": cfg_errors}))
    sys.exit(0)

tree_paths = sorted(
    p.relative_to(repo_dir).as_posix()
    for p in repo_dir.rglob("*")
    if p.is_file() and ".git" not in p.parts
)

next_sources = {}
for src in sources_cfg["sources"]:
    carts = vs.discover_cartridges(
        src,
        tree_paths,
        commit_sha,
        commit_sha,
        vendor_org,
        lambda rel_path: (repo_dir / rel_path).read_bytes(),
    )
    owner = src["upstreamOwner"]
    repo = src["upstreamRepo"]
    vrepo = src["vendorRepo"]
    next_sources[src["id"]] = {
        "id": src["id"],
        "kind": src["kind"],
        "systemId": src["systemId"],
        "upstreamUrl": f"https://github.com/{owner}/{repo}/tree/{commit_sha}",
        "upstreamRevision": commit_sha,
        "vendorUrl": f"https://github.com/{vendor_org}/{vrepo}/tree/{commit_sha}",
        "vendorRevision": commit_sha,
        "mirrored": False,
        "declaredSpdx": src["declaredSpdx"],
        "detectedSpdx": src["declaredSpdx"],
        "licenseState": "declared",
        "copyleftFamily": src["copyleftFamily"],
        "cartridgeCount": len(carts),
        "cartridges": carts,
    }

next_lock = {
    "schema": "id.vendor-lock/v1",
    "vendorOrg": vendor_org,
    "generatedBy": "pkgs/id/scripts/vendor_sync.py",
    "sources": next_sources,
}

ok_zl, zl_errors, added_counts = vs.check_zero_loss(prev_lock, next_lock)
val_errors = vs.validate_lock_file(sources_cfg, next_lock)
print(json.dumps({
    "ok": bool(ok_zl and not val_errors),
    "zeroLossOk": ok_zl,
    "zeroLossErrors": zl_errors,
    "validationErrors": val_errors,
    "addedCounts": added_counts,
    "lock": next_lock,
}))
`;
  const res = spawnSync("python3", ["-c", script], {
    cwd: REPO_ROOT,
    input: JSON.stringify({
      vendorSyncPath: repoPath("pkgs/id/scripts/vendor_sync.py"),
      repoDir,
      sourcesConfig,
      commitSha,
      prevLock,
    }),
    encoding: "utf8",
    timeout: 30_000,
  });
  if (res.status !== 0) {
    throw new Error(`offline vendor_sync helper failed (${res.status}): ${res.stderr || res.stdout}`);
  }
  return JSON.parse(res.stdout);
}

