import { withTarget } from "../community/target.mjs";
import { allProfiles as profiles } from "./profiles.mjs";

const COMMIT_SHA_RE = /^[0-9a-f]{40}$/;
const FORBIDDEN_REF_RE = /\/(?:tree|blob)\/(?:main|master)(?:\/|$)|\/refs\/(?:heads|tags)\//i;
const GITHUB_PATH_RE = /^\/[^/]+\/[^/]+\/(?:tree|blob|commit)\/([0-9a-f]{40})(?:\/.*)?$/;
const RAW_GITHUB_PATH_RE = /^\/[^/]+\/[^/]+\/([0-9a-f]{40})\/.+$/;
const FORBIDDEN_URL_CHARS_RE = /[\u0000-\u001f\u007f\\\s"'<>]/;

export const DEFAULT_SOURCE_COMMIT = "cf1e57b238dff7da2bb4ef33a8fcd92c9882cfd2";

function hasSafePathSegments(pathname) {
  for (const seg of pathname.split("/")) {
    if (seg === "." || seg === "..") return false;
    let decoded;
    try {
      decoded = decodeURIComponent(seg);
    } catch {
      return false;
    }
    let decodedTwice = decoded;
    try {
      decodedTwice = decodeURIComponent(decoded);
    } catch {
      // decoded contains a literal '%' (e.g. from '%25'), not a double-encoded sequence
    }
    for (const candidate of [decoded, decodedTwice]) {
      if (
        candidate === "." ||
        candidate === ".." ||
        candidate.includes("/") ||
        candidate.includes("\\") ||
        /[\u0000-\u001f\u007f]/.test(candidate)
      ) {
        return false;
      }
    }
  }
  return true;
}

function sanitizeRelativeRepoPath(rawPath) {
  if (typeof rawPath !== "string") return "";
  const trimmed = rawPath.trim().replace(/^\/+|\/+$/g, "");
  if (!trimmed || FORBIDDEN_URL_CHARS_RE.test(trimmed) || /[?#]/.test(trimmed)) return "";
  for (const seg of trimmed.split("/")) {
    if (!seg || seg === "." || seg === "..") return "";
  }
  if (!hasSafePathSegments("/" + trimmed)) return "";
  return trimmed;
}

function safeCommitPinnedHttpsUrl(value) {
  if (typeof value !== "string") return null;
  const s = value.trim();
  if (!s || FORBIDDEN_URL_CHARS_RE.test(s)) return null;
  if (!/^https:\/\//i.test(s)) return null;
  const afterScheme = s.slice("https://".length);
  const rawAuthority = afterScheme.split(/[/?#]/, 1)[0];
  if (!rawAuthority || rawAuthority.includes("@")) return null;
  const slashIdx = afterScheme.indexOf("/");
  if (slashIdx !== -1) {
    const rawPath = afterScheme.slice(slashIdx).split(/[?#]/, 1)[0];
    if (!hasSafePathSegments(rawPath)) return null;
  }
  let parsed;
  try {
    parsed = new URL(s);
  } catch {
    return null;
  }
  if (parsed.protocol !== "https:") return null;
  if (!parsed.hostname) return null;
  if (parsed.username || parsed.password) return null;
  const host = parsed.hostname.toLowerCase();
  if (host.endsWith(".")) return null;
  const path = parsed.pathname;
  if (!hasSafePathSegments(path)) return null;
  if (FORBIDDEN_REF_RE.test(path)) return null;
  if (host === "github.com" || host === "www.github.com") {
    if (!GITHUB_PATH_RE.test(path)) return null;
  } else if (host === "raw.githubusercontent.com") {
    if (!RAW_GITHUB_PATH_RE.test(path)) return null;
  } else if (!path.split("/").some((seg) => COMMIT_SHA_RE.test(seg))) {
    return null;
  }
  return s;
}

export function buildPlatformSourceUrl(profile, commitSha = DEFAULT_SOURCE_COMMIT) {
  const explicit = safeCommitPinnedHttpsUrl(profile?.sourceUrl);
  if (explicit) return explicit;
  const sha = [profile?.sourceCommit, commitSha, DEFAULT_SOURCE_COMMIT].find(
    (candidate) => typeof candidate === "string" && COMMIT_SHA_RE.test(candidate),
  );
  const cleanPath = sanitizeRelativeRepoPath(profile?.path);
  if (!cleanPath) {
    return `https://github.com/developing-today/code/tree/${sha}/pkgs/id-explorer/platforms`;
  }
  return `https://github.com/developing-today/code/tree/${sha}/pkgs/id/${cleanPath}`;
}

const $ = selector => document.querySelector(selector);
let screen = null;
let profile = null;
function button(label, action) {
  const b = document.createElement("button");
  b.type = "button";
  b.textContent = label;
  b.addEventListener("click", action);
  $("#actions").append(b);
  return b;
}
function line(prompt, send) {
  const input = document.createElement("input");
  input.maxLength = 512;
  input.placeholder = prompt;
  input.setAttribute("aria-label",prompt);
  $("#actions").append(input);
  const submit = () => {
    send(input.value.trim());
    input.value = "";
    input.focus();
  };
  input.onkeydown = event => {
    if (event.key === "Enter" && !event.isComposing) submit();
  };
  button("Send",submit);
}
function output(message, records) {
  screen.textContent = message;
  $("#records pre").textContent = JSON.stringify(records,null,2);
}
async function get(file) {
  const response = await fetch(new URL(file, import.meta.url));
  if (!response.ok) throw new Error("Runtime asset missing ("+response.status+").");
  return response;
}

// The bundled counters and native protocol examples use Plaza's ABI.
// Copy each result before another call can invalidate its output slot.
async function plaza(p) {
  const {instance} = await WebAssembly.instantiate(await (await get(p.file)).arrayBuffer(),{});
  const ex = instance.exports;
  if (ex.plaza_abi_version && ex.plaza_abi_version() !== 1) throw new Error("Expected Plaza ABI v1.");
  if (p.id === "roc-world-pure" && ex.plaza_wants) throw new Error("Unexpected capability interface.");
  let model = ex.plaza_init(0n);
  const decoder = new TextDecoder("utf-8",{fatal:true});
  const read = fn => {
    const offset = fn(model) >>> 0;
    const len = ex.plaza_out_len() >>> 0;
    if (len > 65536) throw new Error("Guest projection exceeds the counter limit.");
    return decoder.decode(new Uint8Array(ex.memory.buffer,offset,len));
  };
  const write = (value,fn) => {
    const bytes = new TextEncoder().encode(value);
    const n = Math.max(1,bytes.length);
    const ptr = ex.plaza_alloc(n) >>> 0;
    try {
      new Uint8Array(ex.memory.buffer,ptr,bytes.length).set(bytes);
      model = fn(ptr,bytes.length);
    } finally { ex.plaza_free(ptr,n); }
  };
  function draw() {
    const data = JSON.parse(read(ex.plaza_records));
    const view = read(ex.plaza_view);
    if (p.type === "protocol" && data.platform !== p.id) throw new Error("Unexpected demo platform.");
    const count = "Count: "+data.count;
    let text = count;
    if (p.type === "world") {
      screen.className = "terminal";
      const rows = view.startsWith("{") && JSON.parse(view).rows;
      if (Array.isArray(rows)) {
        text = rows.join("\n");
      }
    } else if (p.id === "roc-html") {
      const page = JSON.parse(view);
      const heading = typeof page.title === "string" && page.title.startsWith("roc-html") ? p.title : page.title;
      text = heading+"\n"+count;
    } else {
      screen.className = "terminal";
      if (p.id === "roc-gopher") text = "i"+count+"\t\tlocalhost\t70\r\n1Next\t/next\tlocalhost\t70\r\n.";
      else if (p.id === "roc-gemini") text = "20 text/gemini\r\n# "+p.title+"\n"+count+"\n=> /next Increment";
      else text = p.target+"  /  Local session\n"+count+"\n> inc";
    }
    output(text,data);
  }
  const send = event => {
    write(event,(ptr,n)=>ex.plaza_update(model,1,ptr,n));
    draw();
  };
  button("Increment",()=>send("inc"));
  if (p.type === "world") {
    let checkpoint = read(ex.plaza_snapshot);
    const restore = () => { write(checkpoint,ex.plaza_restore); draw(); };
    const save = button("Save checkpoint",()=>{
      checkpoint = read(ex.plaza_snapshot);
      save.textContent = "Saved · "+checkpoint;
    });
    button("Rewind",restore);
  } else if (["roc-ssh","roc-telnet"].includes(p.id)) {
    line("Type inc",send);
  }
  draw();
}

async function webGuest(p) {
  const { WebWasmApp } = await import("../runtime.mjs");
  let app = await WebWasmApp.load(new URL(p.file, import.meta.url).href);
  const update = value=>app.update(1,value);
  let draw;
  const send = value=>{ update(value); draw(); };
  if (p.type === "stdio") {
    screen.className = "terminal";
    draw = () => {
      const r = app.records();
      output(r.text+"\n— "+r.author+"\n\n"+r.last_msg,r);
    };
    button("Next quote",()=>send("next"));
    button("Previous",()=>send("prev"));
    line("Enter a quote command",send);
  } else if (p.type === "study") {
    const storageKey = "id-explorer.study-preview.v1."+p.id;
    let storageBlocked = false;
    let storageMessage = "";
    const seed = async () => {
      const deck = await (await get("si-prefixes.json")).json();
      update("import "+JSON.stringify(deck));
      update("next");
    };
    try {
      const saved = localStorage.getItem(storageKey);
      if (saved) {
        app.restore(saved);
        if (app.records()?.last_msg !== "RESUMED study") throw new Error("Study snapshot was not accepted.");
      } else await seed();
    } catch {
      storageBlocked = true;
      storageMessage = "Saved preview could not be restored; existing saved data was left untouched.";
      app = await WebWasmApp.load(new URL(p.file, import.meta.url).href);
      await seed();
    }
    const persist = command => {
      const previous = JSON.stringify(app.records());
      update(command);
      const current = app.records();
      if (!storageBlocked && current && !/^(?:ERR|ERROR)\b/i.test(current.last_msg || "") &&
          JSON.stringify(current) !== previous) {
        try { localStorage.setItem(storageKey,app.snapshot()); }
        catch { storageBlocked = true; storageMessage = "Browser storage unavailable; this session will not be saved."; }
      }
      draw();
    };
    draw = () => {
      const r = app.records();
      if (!r) { output("Study module did not start.",{}); return; }
      output("Day "+r.day+" · "+r.due_today+" due\n"+(r.front || "No cards due today.")+"\n"+r.answer+(storageMessage ? "\n\n"+storageMessage : ""),r);
    };
    const commands = {r:"show",k:"remember",m:"miss",n:"next"};
    button("Reveal / hide",()=>persist("show"));
    button("Remembered",()=>persist("remember"));
    button("Missed",()=>persist("miss"));
    button("Next due",()=>persist("next"));
    const advance = ()=>persist("day "+(app.records().day+1));
    button("Advance day",advance);
    if (p.id === "roc-egui") line("add question | answer",value=>persist(value));
    else document.addEventListener("keydown",event=>{
      if (event.repeat || event.ctrlKey || event.metaKey || event.altKey) return;
      const key = event.key.toLowerCase();
      if (key === "d") advance();
      else if (Object.hasOwn(commands,key)) persist(commands[key]);
    });
  } else {
    const sample = "load 600170011202";
    update(sample);
    screen.className = "terminal";
    draw = () => {
      const r = app.records();
      output("Cycles: "+r.cycles+"    PC: 0x"+r.pc.toString(16)+"\nV0: "+r.v[0]+"\n"+(r.error || "6001   7001   1202"),r);
    };
    button("Step",()=>send("step"));
    button("Reset",()=>send(sample));
    const a = document.createElement("a");
    a.href = withTarget("/try/player/?app=chip8");
    a.textContent = "Full debugger →";
    $("#actions").append(a);
    if (p.consoleRoute) {
      const consoleLink = document.createElement("a");
      consoleLink.href = withTarget(p.consoleRoute);
      consoleLink.textContent = "Full CHIP-8 console →";
      $("#actions").append(consoleLink);
    }
  }
  draw();
}

async function trail(p) {
  const memory = new WebAssembly.Memory({initial:1,maximum:1});
  const {instance} = await WebAssembly.instantiate(await (await get(p.file)).arrayBuffer(),{env:{memory}});
  const bytes = new Uint8Array(memory.buffer);
  const canvas = $("#canvas");
  const ctx = canvas.getContext("2d");
  const frame = ctx.createImageData(160,160);
  canvas.hidden = false;
  const palette = [[7,17,28],[124,247,214],[255,173,105],[236,245,255]];
  let ink = 0, steps = 0;
  const step = key => {
    if (key === 1) ink ^= 1;
    // Button X toggles the latched ink. Passing X through as well would
    // force the pixel back to Apricot on the press that selected Mint.
    bytes[22] = (key & ~1) | ink;
    instance.exports.update();
    for (let i=0; i<160*160; i++) {
      const color = (bytes[160+(i>>2)] >> (2*(i & 3))) & 3;
      const rgb = palette[color];
      frame.data[4*i] = rgb[0];
      frame.data[4*i+1] = rgb[1];
      frame.data[4*i+2] = rgb[2];
      frame.data[4*i+3] = 255;
    }
    ctx.putImageData(frame,0,0);
    output("Ink · "+(ink ? "Apricot" : "Mint"),{steps:steps++,gamepad:bytes[22],memory:bytes.length});
  };
  const keys = {arrowleft:16,arrowup:64,arrowdown:128,arrowright:32,x:1,z:2};
  for (const [key,value] of Object.entries(keys)) {
    const label = key === "x" ? "Change ink" : key === "z" ? "Clear" : key.slice(5);
    button(label,()=>step(value));
  }
  document.addEventListener("keydown",event=>{
    if (event.ctrlKey || event.metaKey || event.altKey) return;
    const key = event.key.toLowerCase();
    if (!Object.hasOwn(keys,key)) return;
    event.preventDefault();
    step(keys[key]);
  });
  if (p.consoleRoute) {
    const consoleLink = document.createElement("a");
    consoleLink.href = withTarget(p.consoleRoute);
    consoleLink.textContent = "Full WASM-4 console →";
    $("#actions").append(consoleLink);
  }
  instance.exports.start();
  step(0);
}

async function renderDirectory() {
  document.title = "ID Platforms & Runtimes";
  if ($("#title")) $("#title").textContent = "ID Platforms & Runtimes";
  if ($("#target")) $("#target").textContent = "Directory · " + profiles.length + " runtimes";
  if ($("#instructions")) {
    $("#instructions").textContent =
      "Browse every ID app platform, native presenter, and cartridge machine preview, along with verified capabilities and per-app limitations.";
  }
  if ($("#stage")) $("#stage").hidden = true;
  if ($("#records")) $("#records").hidden = true;

  const dirSection = $("#directory");
  const cardsEl = $("#platform-cards");
  if (dirSection && cardsEl) {
    cardsEl.replaceChildren(
      ...profiles.map((p) => {
        const card = document.createElement("article");
        card.className = "platform-card";
        const heading = document.createElement("h3");
        const a = document.createElement("a");
        a.href = "?id=" + encodeURIComponent(p.id);
        a.textContent = p.title;
        heading.append(a);
        const meta = document.createElement("p");
        meta.textContent =
          (p.rocAppPlatform ? "App platform" : p.kind === "cartridge-machine" ? "Cartridge machine" : "Preview / SDK") +
          " · " +
          p.target;
        const desc = document.createElement("p");
        desc.textContent = p.description || "";
        card.append(heading, meta, desc);
        if (Array.isArray(p.limitations) && p.limitations.length) {
          const ul = document.createElement("ul");
          for (const lim of p.limitations) {
            const li = document.createElement("li");
            li.textContent = `${lim.area} (${lim.level}): ${lim.summary}`;
            ul.append(li);
          }
          card.append(ul);
        }
        return card;
      }),
    );
    dirSection.hidden = false;
  }

  const matrixSection = $("#app-matrix");
  const matrixBody = $("#app-matrix-body");
  const matrixStatus = $("#app-matrix-status");
  if (matrixSection && matrixBody) {
    matrixSection.hidden = false;
    if (matrixStatus) matrixStatus.textContent = "Loading catalog compatibility matrix…";
    try {
      const res = await fetch("/try/store/api", { credentials: "same-origin", cache: "no-store" });
      if (!res.ok) throw new Error(`HTTP ${res.status}`);
      const catalog = await res.json();
      const apps = Array.isArray(catalog?.listings)
        ? catalog.listings.filter((l) => l && !l.hidden && l.namespace === "id")
        : [];
      matrixBody.replaceChildren(
        ...apps.map((app) => {
          const tr = document.createElement("tr");
          const plats = new Set(
            (Array.isArray(app.platforms) ? app.platforms : [])
              .filter((p) => typeof p === "string")
              .map((p) => p.toLowerCase()),
          );
          const hasWeb = plats.size === 0 || plats.has("roc-web-wasm") || plats.has("web-wasm") || Boolean(app.launch);
          const hasTerm = plats.has("roc-stdio") || plats.has("roc-ssh") || plats.has("roc-telnet");
          const hasProto = plats.has("roc-gemini") || plats.has("roc-gopher");
          const hasDeskOrAndroid =
            plats.has("bevy") ||
            plats.has("id-native-shell") ||
            plats.has("android") ||
            plats.has("android-launchpad") ||
            hasWeb;
          const notes = [];
          if (!hasTerm) notes.push("No terminal/SSH binary");
          if (!hasProto) notes.push("No Gemini/Gopher projection");
          if (app.degraded) notes.push(String(app.degraded));
          const cells = [
            app.title || app.name || app.id,
            hasWeb ? "Full" : "—",
            hasTerm ? "Text / ANSI" : "—",
            hasProto ? "Static menu" : "—",
            hasDeskOrAndroid ? "Android / Native" : "—",
            notes.join("; ") || "Standard web & hosted support",
          ];
          for (const text of cells) {
            const td = document.createElement("td");
            td.textContent = text;
            tr.append(td);
          }
          return tr;
        }),
      );
      if (matrixStatus) matrixStatus.textContent = `${apps.length} catalog apps indexed.`;
      import("../tables/table-enhance.mjs")
        .then((m) => m.enhanceAllTables?.(matrixSection))
        .catch(() => {});
    } catch {
      if (matrixStatus) matrixStatus.textContent = "Catalog matrix is unavailable on this host.";
    }
  }
  document.body.dataset.ready = "directory";
}

export function stripDuplicateNonPlatformClause(scope) {
  const rawScope = String(scope || "").trim();
  if (!rawScope) return "";
  const trailingNoticeSuffixRe =
    /not an ID(?:\/Roc)? app(?: execution)? platform(?:\s{0,32}\([^()]{0,256}#21467[^()]{0,256}\))?$/i;
  let end = rawScope.length;
  const trimTrailingSep = () => {
    while (
      end > 0 &&
      (rawScope[end - 1] === "." || rawScope[end - 1] === ";" || /\s/u.test(rawScope[end - 1]))
    ) {
      end -= 1;
    }
  };
  trimTrailingSep();
  while (end > 0) {
    const windowStart = Math.max(0, end - 640);
    const tail = rawScope.slice(windowStart, end);
    const match = trailingNoticeSuffixRe.exec(tail);
    if (!match) break;
    const matchStart = windowStart + match.index;
    if (matchStart > 0 && !/[\s.;]/u.test(rawScope[matchStart - 1])) break;
    end = matchStart;
    trimTrailingSep();
  }
  const cleaned = rawScope.slice(0, end);
  return cleaned ? (/[.!?]$/.test(cleaned) ? cleaned : cleaned + ".") : "";
}

async function main() {
  const requestedId = new URL(location.href).searchParams.get("id");
  if (!requestedId) {
    await renderDirectory();
    return;
  }
  if (!profile) throw new Error("Choose an available platform or runtime in Launchpad.");
  if (profile.launch) return location.replace(withTarget(new URL(profile.launch, import.meta.url).href));
  document.title = $("#title").textContent = profile.title;
  const isAppPlatform = profile.kind === "platform" && profile.rocAppPlatform === true;
  const isCartridgeMachine = profile.kind === "cartridge-machine";
  const isGuestSdk = profile.previewRole === "guest-sdk";
  const isDesktopPreview = profile.previewRole === "desktop-preview";
  $("#target").textContent = isCartridgeMachine
    ? profile.target+" · Cartridge machine preview"
    : isGuestSdk
      ? profile.target+" · Guest SDK preview"
      : isDesktopPreview
        ? profile.target+" · Desktop preview"
        : !isAppPlatform
          ? profile.target+" · Fixture preview"
          : profile.target+" · Local session";
  const clsEl = $("#classification");
  if (clsEl) {
    clsEl.dataset.runtimeKind = profile.runtimeKind || profile.kind || "platform";
    clsEl.dataset.rocAppPlatform = String(Boolean(isAppPlatform));
    if (isCartridgeMachine) {
      const cleanScope = stripDuplicateNonPlatformClause(profile.compatibilityScope);
      clsEl.textContent =
        "Cartridge machine ("+(profile.compatibilityTier || "cartridge-runtime")+
        ") · Not an ID app platform (promotion requires #21467 conformance)."+
        (cleanScope ? " "+cleanScope : "");
    } else if (!isAppPlatform) {
      const cleanScope = stripDuplicateNonPlatformClause(profile.compatibilityScope);
      clsEl.textContent =
        (isGuestSdk ? "Plaza ABI v1 guest SDK" : isDesktopPreview ? "Desktop presenter preview" : "Fixture preview")+
        " · Not an ID app platform (promotion requires #21467 conformance)."+
        (cleanScope ? " "+cleanScope : "");
    } else {
      clsEl.textContent = "ID app platform · "+(profile.compatibilityScope || "");
    }
    clsEl.hidden = false;
  }
  $("#instructions").textContent = profile.instructions;
  const rawQueryCommit = new URL(location.href).searchParams.get("commit");
  const queryCommit = rawQueryCommit && COMMIT_SHA_RE.test(rawQueryCommit) ? rawQueryCommit : undefined;
  const sourceLink = $("#source");
  if (sourceLink) {
    sourceLink.href = buildPlatformSourceUrl(profile, queryCommit);
    sourceLink.hidden = false;
    const vendorUrl = safeCommitPinnedHttpsUrl(profile.vendorUrl);
    if (vendorUrl && sourceLink.parentNode) {
      let vendorLink = $("#vendor-source");
      if (!vendorLink) {
        vendorLink = document.createElement("a");
        vendorLink.id = "vendor-source";
        vendorLink.target = "_blank";
        vendorLink.rel = "noopener noreferrer";
        vendorLink.textContent = "Vendor Mirror ↗";
        sourceLink.parentNode.insertBefore(vendorLink, sourceLink.nextSibling);
      }
      vendorLink.href = vendorUrl;
    }
    if (!queryCommit && typeof fetch === "function") {
      // A stale cache hit can pin the wrong release and start a separate
      // Chromium revalidation that outlives this document (#36683).
      fetch("/version", { cache: "no-store" })
        .then((res) => (res.ok ? res.json() : null))
        .then((info) => {
          const sha = info && typeof info.version === "string" ? info.version.trim() : "";
          if (COMMIT_SHA_RE.test(sha)) {
            sourceLink.href = buildPlatformSourceUrl(profile, sha);
          }
        })
        .catch(() => {});
    }
  }
  if (profile.command) {
    $("#native").hidden = false;
    $("#native pre").textContent = profile.command;
  }
  const limSection = $("#limitations");
  const limBody = $("#limitations-body");
  if (limSection && limBody && Array.isArray(profile.limitations) && profile.limitations.length) {
    limBody.replaceChildren(...profile.limitations.map((item) => {
      const tr = document.createElement("tr");
      for (const text of [item.area, item.level, item.summary]) {
        const td = document.createElement("td");
        td.textContent = String(text ?? "");
        tr.append(td);
      }
      return tr;
    }));
    limSection.hidden = false;
    import("../tables/table-enhance.mjs")
      .then((m) => m.enhanceAllTables?.(limSection))
      .catch(() => {});
  }
  if (profile.type === "info" || !profile.file) {
    if ($("#stage")) $("#stage").hidden = true;
    if ($("#records")) $("#records").hidden = true;
  } else if (["world","protocol"].includes(profile.type)) {
    await plaza(profile);
  } else if (profile.type === "trail") {
    await trail(profile);
  } else {
    await webGuest(profile);
  }
  document.body.dataset.ready = profile.id;
}
if (typeof document !== "undefined" && typeof location !== "undefined") {
  screen = $("#screen");
  profile = profiles.find(p => p.id === new URL(location.href).searchParams.get("id"));
  main().catch(error=>{
    const titleEl = $("#title");
    const errEl = $("#error");
    if (titleEl) titleEl.textContent = "Unable to load preview";
    if (errEl) errEl.textContent = error.message;
  });
}
