import { inspectPackageFile } from "./wasm-preview.mjs";
import { ALLOWED_SPDX_TOKENS, checkSpdxPolicy, defaultRegistry } from "../platforms/system-registry.mjs";

export const CARTRIDGE_LICENSE_STATES = Object.freeze(["declared", "detected", "disagreement", "unknown"]);
const HEX_40_RE = /^[0-9a-f]{40}$/;
const HEX_64_RE = /^[0-9a-f]{64}$/;
const GITHUB_COMMIT_PIN_RE = /^\/[^/]+\/[^/]+\/(?:tree|blob|commit)\/([0-9a-f]{40})(?:\/.*)?$/;
const RAW_GITHUB_COMMIT_PIN_RE = /^\/[^/]+\/[^/]+\/([0-9a-f]{40})\/.+$/;

// All markup here is static. Catalog and user strings only enter text nodes or
// input values, including when filling in a new version of a group publication.
function makeField(label, control, hint = "") {
  return `<label>${label}${control}${hint ? "<small>" + hint + "</small>" : ""}</label>`;
}

function text(name, label, length, attributes = "", hint = "") {
  return makeField(label, `<input name="${name}" maxlength="${length}" ${attributes}>`, hint);
}

function area(name, label, length, rows, attributes = "") {
  return makeField(label, `<textarea name="${name}" maxlength="${length}" rows="${rows}" ${attributes}></textarea>`);
}

function metric(name, label, max = 1000) {
  return makeField(label, `<input name="${name}" type="number" inputmode="numeric" min="1" max="${max}">`);
}

const pageTemplate = `
  ${text("pageTitle", "Page title", 60, 'required placeholder="Getting started"')}
  ${area("markdown", "Markdown", 5000, 5, 'required placeholder="## First steps"')}
  <button type="button">Remove page</button>
`;

// Single canonical source of truth for GENRE_CATALOG (shared with ../src/store.mjs
// and ./store.mjs without duplicating the list). Keep sorted and excluding "default".
export const GENRE_CATALOG = Object.freeze([
  "action", "action-roguelike", "adventure", "arcade", "automation",
  "bbs-door", "beat-em-up", "board", "bot-wars", "bullet-heaven",
  "calculator", "card", "collaboration", "cybersecurity", "deckbuilder",
  "dev-tool", "dice", "dungeon-crawler", "economy", "everyday-tool",
  "falling-sand", "fighting", "indie", "logic", "maze",
  "mmorpg", "music", "platform", "precision-platformer", "productivity",
  "programming", "push-your-luck", "puzzle", "replay-overlay", "roguelike",
  "rpg", "sandbox", "simulation", "social", "strategy",
  "survivors-like", "tabletop", "tactics", "utility",
]);
const GENRE_SLUG_RE = /^[a-z0-9]+(?:-[a-z0-9]+)*$/;
const RESERVED_PROTO = new Set(["__proto__", "constructor", "prototype", "tostring", "valueof", "hasownproperty"]);

function isValidGenreSlug(value) {
  return typeof value === "string" && value.length >= 1 && value.length <= 32 &&
    GENRE_SLUG_RE.test(value) && !RESERVED_PROTO.has(value);
}

function genreLabel(slug) {
  const special = {
    "bbs-door": "BBS door",
    "beat-em-up": "Beat 'em up",
    "dev-tool": "Dev tool",
    "mmorpg": "MMORPG",
    "rpg": "RPG",
  };
  if (Object.hasOwn(special, slug)) return special[slug];
  return slug.charAt(0).toUpperCase() + slug.slice(1).replaceAll("-", " ");
}

const formTemplate = `
  <h2 id="publish-heading">Publish a release</h2>
  <p>Fields marked * are required. Anyone with access to this store can download the release. Public store uploads are visible to everyone.</p>
  <div class="pub-grid">
    <label>Publish as *<select name="namespace" required></select></label>
    <label>Listing type *<select name="kind">
      <option value="app">App</option><option value="platform">Platform</option><option value="cartridge">Cartridge (VM / Retro ROM)</option>
    </select></label>
  </div>
  <p class="pub-role"></p>
  <div class="pub-grid">
    ${text("name", "Name *", 128, 'required dir="auto" placeholder="Weather / 天気"', "Unique inside this namespace. Case matters.")}
    ${text("version", "Version *", 40, 'required placeholder="1.0.0"')}
  </div>
  ${text("title", "Display title", 100, 'dir="auto" placeholder="Defaults to the listing name"')}
  <div class="pub-grid">
    <label>Primary genre *<select name="primaryGenre" required>
      <option value="">Choose a genre…</option>
    </select></label>
    ${text("genres", "Additional genres", 260, 'placeholder="logic, sandbox"', "Optional comma-separated slugs (up to 7 extra, 8 total).")}
  </div>
  ${area("description", "Description *", 2000, 3, 'required placeholder="What can someone do with this release?"')}
  <label class="pub-file">Release file *
    <input type="file" name="release" required>
    <small class="pub-limit"></small>
    <small class="pub-preview" role="status"></small>
  </label>
  ${text("launch", "Hosted app URL", 1024, 'type="url" placeholder="https://example.org/app"', "Optional external link for launching in a browser.")}
  <fieldset class="pub-cartridge" hidden>
    <legend>Cartridge metadata</legend>
    <div class="pub-grid">
      <label>System *<select name="systemId" disabled>
        <option value="">Choose a system…</option>
      </select></label>
      ${text("profileId", "Profile ID", 64, 'disabled placeholder="Auto-filled from system"')}
    </div>
    <div class="pub-grid">
      <label>SPDX license *<input name="spdx" maxlength="128" list="pub-spdx-list" disabled placeholder="MIT, CC0-1.0, Apache-2.0"></label>
      <datalist id="pub-spdx-list"></datalist>
      <label>License state *<select name="licenseState" disabled>
        <option value="declared">Declared</option>
        <option value="detected">Detected</option>
        <option value="disagreement">Disagreement</option>
        <option value="unknown">Unknown</option>
      </select></label>
    </div>
    ${text("upstreamUrl", "Upstream source URL", 1024, 'type="url" disabled placeholder="https://github.com/org/repo/tree/<40-char-sha>"', "Optional. GitHub URLs must use a 40-char commit SHA, not a branch or tag.")}
    ${text("upstreamRevision", "Upstream commit SHA", 40, 'disabled placeholder="40-character lowercase hex SHA"')}
    ${text("vendorUrl", "Vendor mirror URL", 1024, 'type="url" disabled placeholder="https://github.com/developing-today-vendored/repo/tree/<40-char-sha>"', "Optional commit-SHA pinned mirror URL.")}
    ${text("vendorRevision", "Vendor commit SHA", 40, 'disabled placeholder="Optional 40-character lowercase hex SHA"')}
    ${text("cartridgeSha256", "Cartridge SHA-256 *", 64, 'disabled placeholder="Auto-filled when you choose a cartridge file"')}
  </fieldset>
  <details class="pub-provenance">
    <summary>Compile from source, license files &amp; repository provenance</summary>
    <div class="pub-stack">
      <label>Source files (compile in live runtime)
        <input type="file" name="sourceFiles" multiple>
        <small>Upload cartridge source (.8o, .tal, .p8, .nx, .lua, .py, .asm, etc.) or Roc source (.roc).</small>
      </label>
      <div class="pub-grid">
        ${text("sourceEntry", "Source entry path", 256, 'placeholder="main.8o or apps/my-app/web/main.roc"')}
        <button type="button" class="pub-compile-btn">Compile from source</button>
      </div>
      <small class="pub-compile-status" role="status"></small>
      <label>Exact license file(s) (hashed &amp; linked in provenance graph)
        <input type="file" name="licenseFiles" class="pub-license-files" multiple>
        <small>Upload exact LICENSE / NOTICE files (e.g., LICENSE-MIT, LICENSE-APACHE-2.0). Identical files deduplicate to one graph object.</small>
      </label>
      ${text("provenanceSpdx", "SPDX license identifier(s)", 128, 'list="pub-spdx-list" placeholder="MIT OR Apache-2.0"', "Links uploaded license files and this release to canonical SPDX graph nodes.")}
      <div class="pub-grid">
        ${text("repoFullName", "Repository (org/repo)", 128, 'placeholder="developing-today/code"')}
        ${text("commitSha", "Git commit SHA", 40, 'placeholder="40-character lowercase hex SHA"')}
      </div>
      <div class="pub-grid">
        ${text("repoUrl", "GitHub repository URL", 1024, 'type="url" placeholder="https://github.com/org/repo"')}
        ${text("dtRepoUrl", "DT / Cloudflare repo URL (optional)", 1024, 'type="url" placeholder="https://git.security.cab/org/repo.git"')}
      </div>
      <details class="pub-provenance-advanced">
        <summary>Advanced provenance: previous license files &amp; isolated build proof</summary>
        <div class="pub-stack">
          <label>Previous license file(s) (historical SPDX lineage)
            <input type="file" name="previousLicenseFiles" class="pub-previous-license-files" multiple>
            <small>Optional prior LICENSE / NOTICE files retained in the provenance graph when license text updates.</small>
          </label>
          <label>Isolated build proof JSON (optional)
            <textarea name="buildProof" maxlength="65536" rows="4" placeholder='{"planKey":"...","artifactSha256":"...","signature":"..."}'></textarea>
            <small>Paste a signed isolated-builder proof JSON object (or load one from a .json file below) for isolated targets such as WASM-4, GBA, or Roc.</small>
          </label>
          <label>Load build proof JSON file (optional)
            <input type="file" name="buildProofFile" class="pub-build-proof-file" accept=".json,application/json">
          </label>
        </div>
      </details>
    </div>
  </details>
  <fieldset>
    <legend>Compatibility</legend>
    ${text("platforms", "Supported platforms *", 700, 'required placeholder="Web, Terminal, Native, Android"')}
    <div class="pub-grid">
      ${text("required", "Required capabilities", 700, 'placeholder="WebAssembly, keyboard"')}
      ${text("optional", "Optional capabilities", 700, 'placeholder="WebGPU, audio"')}
    </div>
    <small>Separate each list with commas. Use up to 16 items per list and 40 characters per item.</small>
    ${area("degraded", "Fallback on less capable devices", 500, 2, 'placeholder="Without WebGPU the map switches to a two-dimensional view."')}
  </fieldset>
  <details>
    <summary>Audience, shards &amp; performance</summary>
    <div class="pub-stack">
      ${text("audience", "Who is it for?", 200, 'placeholder="Small teams working across time zones"')}
      <div class="pub-grid">
        <label>Session model<select name="topology">
          <option value="local">Local</option><option value="global">Global</option>
          <option value="sharded">Sharded</option>
        </select></label>
        <label hidden>Number of shards *<input name="shards" type="number" inputmode="numeric" min="2" max="4096" value="2" required disabled></label>
        ${metric("capacity", "Intended users in total", 1000000000)}
      </div>
      <small>Enter targets for this release. Leave unknown values blank. The store tracks activity separately.</small>
      <div class="pub-grid">
        ${metric("tickRate", "Server ticks per second")}
        ${metric("serverFps", "Server FPS target")}
        ${metric("minFps", "Minimum client FPS")}
        ${metric("recommendedFps", "Recommended client FPS")}
      </div>
    </div>
  </details>
  <details>
    <summary>Cover, video &amp; extra pages</summary>
    <div class="pub-stack">
      ${text("image", "Cover image URL", 1024, 'type="url" placeholder="https://example.org/cover.webp"')}
      ${text("video", "Video link", 1024, 'type="url" placeholder="https://example.org/demo"')}
      <small>Add up to five Markdown pages for guides, changes or credits. HTML is unsupported.</small>
      <div class="pub-pages"></div>
      <button type="button" class="pub-add">+ Add page</button>
    </div>
  </details>
  <p class="pub-error" role="alert" tabindex="-1"></p>
  <button class="primary" type="submit">Publish release</button>
`;

function invalid(field, message) {
  field?.closest?.("details")?.setAttribute("open", "");
  throw Object.assign(new Error(message), { field });
}

export function parseBuildProofJson(raw) {
  if (raw === null || raw === undefined) return null;
  const trimmed = typeof raw === "string" ? raw.trim() : "";
  if (!trimmed) return null;
  let parsed;
  try {
    parsed = JSON.parse(trimmed);
  } catch {
    throw new Error("Build proof must be valid JSON.");
  }
  if (!parsed || typeof parsed !== "object" || Array.isArray(parsed)) {
    throw new Error("Build proof must be a JSON object.");
  }
  return parsed;
}

export const PUBLISH_MEDIA_TIERS = Object.freeze([32, 64, 128]);
const PUBLISH_TIER_KEYS = Object.freeze({ 32: "thumb32", 64: "mid64", 128: "hi128" });
const SAFE_PUBLISH_ID_RE = /^[a-z0-9][a-z0-9_-]{0,63}$/;

export function renderMediaTierSpecs(sourceUrl, { tiers = PUBLISH_MEDIA_TIERS, id = "" } = {}) {
  const cleanSource = typeof sourceUrl === "string" ? sourceUrl.trim() : "";
  const cleanId = typeof id === "string" && SAFE_PUBLISH_ID_RE.test(id.trim()) ? id.trim() : "";
  const validTiers = (Array.isArray(tiers) && tiers.length ? tiers : PUBLISH_MEDIA_TIERS)
    .map(Number)
    .filter(n => Number.isFinite(n) && n > 0 && n <= 1024);
  const specList = [];
  const mediaTiers = { source: cleanSource || null };
  for (const size of validTiers) {
    const key = PUBLISH_TIER_KEYS[size] || `w${size}`;
    let url = null;
    if (cleanId) {
      url = `/try/store/cabinet-icons/${cleanId}-${size}.png`;
    } else if (cleanSource.startsWith("/try/store/")) {
      url = `/try/media/resize?src=${encodeURIComponent(cleanSource)}&w=${size}`;
    }
    specList.push({ size, width: size, height: size, key, format: "image/png", url });
    if (url) mediaTiers[key] = url;
  }
  return {
    source: cleanSource || null,
    id: cleanId || null,
    tiers: specList,
    mediaTiers,
  };
}

export async function generatePublishMediaTiers(source, { tiers = PUBLISH_MEDIA_TIERS, id = "", createCanvas } = {}) {
  const validTiers = (Array.isArray(tiers) && tiers.length ? tiers : PUBLISH_MEDIA_TIERS)
    .map(Number)
    .filter(n => Number.isFinite(n) && n > 0 && n <= 1024);

  if (typeof source === "string") {
    return {
      ...renderMediaTierSpecs(source, { tiers: validTiers, id }),
      renderedSizes: [],
      thumbnails: {},
    };
  }

  let drawable = source;
  let createdBitmap = false;
  if (source && typeof Blob !== "undefined" && source instanceof Blob && typeof globalThis.createImageBitmap === "function") {
    try {
      drawable = await globalThis.createImageBitmap(source);
      createdBitmap = true;
    } catch {
      return {
        ...renderMediaTierSpecs("", { tiers: validTiers, id }),
        renderedSizes: [],
        thumbnails: {},
      };
    }
  }
  try {
    const srcW = Number(drawable?.naturalWidth ?? drawable?.width ?? 0);
    const srcH = Number(drawable?.naturalHeight ?? drawable?.height ?? 0);
    if (!drawable || !Number.isFinite(srcW) || srcW <= 0 || !Number.isFinite(srcH) || srcH <= 0) {
      return {
        ...renderMediaTierSpecs("", { tiers: validTiers, id }),
        renderedSizes: [],
        thumbnails: {},
      };
    }

    const makeCanvas = typeof createCanvas === "function"
      ? createCanvas
      : (size => {
        if (typeof globalThis.document?.createElement === "function") {
          const c = globalThis.document.createElement("canvas");
          c.width = size;
          c.height = size;
          return c;
        }
        if (typeof globalThis.OffscreenCanvas === "function") {
          return new globalThis.OffscreenCanvas(size, size);
        }
        return null;
      });

    const thumbnails = {};
    const mediaTiers = {};
    const renderedSizes = [];
    const cropSide = Math.min(srcW, srcH);
    const sx = (srcW - cropSide) / 2;
    const sy = (srcH - cropSide) / 2;

    for (const size of validTiers) {
      try {
        const canvas = makeCanvas(size);
        const ctx = canvas?.getContext?.("2d");
        if (!canvas || !ctx || typeof ctx.drawImage !== "function") continue;
        ctx.imageSmoothingEnabled = true;
        ctx.drawImage(drawable, sx, sy, cropSide, cropSide, 0, 0, size, size);
        let output = null;
        if (typeof canvas.toDataURL === "function") {
          output = canvas.toDataURL("image/png");
        } else if (typeof canvas.convertToBlob === "function") {
          output = await canvas.convertToBlob({ type: "image/png" });
        }
        if (output) {
          const key = PUBLISH_TIER_KEYS[size] || `w${size}`;
          thumbnails[size] = output;
          mediaTiers[key] = output;
          renderedSizes.push(size);
        }
      } catch {
        continue;
      }
    }

    return {
      source: null,
      id: typeof id === "string" && SAFE_PUBLISH_ID_RE.test(id.trim()) ? id.trim() : null,
      tiers: validTiers.map(size => ({
        size,
        width: size,
        height: size,
        key: PUBLISH_TIER_KEYS[size] || `w${size}`,
        format: "image/png",
        url: thumbnails[size] ?? null,
      })),
      mediaTiers,
      thumbnails,
      renderedSizes,
    };
  } finally {
    if (createdBitmap) {
      try { drawable?.close?.(); } catch {}
    }
  }
}

function extractGitHubCommitSha(href) {
  if (!href) return "";
  const parsed = new URL(href);
  if (parsed.hostname === "github.com" || parsed.hostname === "www.github.com") {
    const match = GITHUB_COMMIT_PIN_RE.exec(parsed.pathname);
    return match ? match[1] : "";
  }
  if (parsed.hostname === "raw.githubusercontent.com") {
    const match = RAW_GITHUB_COMMIT_PIN_RE.exec(parsed.pathname);
    return match ? match[1] : "";
  }
  return "";
}

const VENDORED_GITHUB_COMMIT_PIN_RE =
  /^https:\/\/github\.com\/developing-today-vendored\/[^/]+\/(?:tree|blob|commit)\/[0-9a-f]{40}(?:\/.*)?$/;

function hasUnsafeUrlPathSegments(rawUrl, pathname) {
  const pathsToCheck = [pathname];
  if (typeof rawUrl === "string") {
    const schemeIdx = rawUrl.indexOf("://");
    if (schemeIdx >= 0) {
      const rest = rawUrl.slice(schemeIdx + 3);
      const pathStart = rest.search(/[/?#\\]/);
      if (pathStart >= 0 && rest[pathStart] !== "?" && rest[pathStart] !== "#") {
        const afterHost = rest.slice(pathStart);
        const endIdx = afterHost.search(/[?#]/);
        const rawPath = endIdx >= 0 ? afterHost.slice(0, endIdx) : afterHost;
        if (rawPath.includes("\\")) return true;
        pathsToCheck.push(rawPath);
      }
    }
  }
  for (const p of pathsToCheck) {
    for (const seg of p.split("/")) {
      let decoded = seg;
      try { decoded = decodeURIComponent(seg); } catch {}
      let decodedTwice = decoded;
      try { decodedTwice = decodeURIComponent(decoded); } catch {}
      for (const candidate of [seg, decoded, decodedTwice]) {
        if (
          candidate === "." ||
          candidate === ".." ||
          candidate.includes("/") ||
          candidate.includes("\\") ||
          /[\x00-\x1f\x7f]/.test(candidate)
        ) {
          return true;
        }
      }
    }
  }
  return false;
}

function validateCommitUrlField(field, label) {
  const raw = field?.value?.trim?.() ?? "";
  if (!raw) return "";
  if (/[\x00-\x1f\x7f]/.test(raw)) {
    invalid(field, "Use an HTTPS address without control characters for " + label + ".");
  }
  let parsed = null;
  try { parsed = new URL(raw); } catch {}
  if (!parsed || parsed.protocol !== "https:" || parsed.username || parsed.password || parsed.href.length > 1024) {
    invalid(field, "Use an HTTPS address for " + label + ".");
  }
  if (parsed.hostname.endsWith(".")) {
    invalid(field, "Hostname for " + label + " must not end with a trailing dot.");
  }
  if (hasUnsafeUrlPathSegments(raw, parsed.pathname)) {
    invalid(field, "URL path for " + label + " must not contain dot or encoded separator segments.");
  }
  if (label === "vendorUrl") {
    if (!VENDORED_GITHUB_COMMIT_PIN_RE.test(parsed.href)) {
      invalid(
        field,
        "vendorUrl must be pinned to a 40-character commit SHA under https://github.com/developing-today-vendored/<repo>/(tree|blob|commit)/<sha>.",
      );
    }
    return parsed.href;
  }
  if (parsed.hostname === "github.com" || parsed.hostname === "www.github.com") {
    if (!GITHUB_COMMIT_PIN_RE.test(parsed.pathname)) {
      invalid(field, "GitHub URL for " + label + " must be pinned to a 40-character commit SHA.");
    }
  } else if (parsed.hostname === "raw.githubusercontent.com") {
    if (!RAW_GITHUB_COMMIT_PIN_RE.test(parsed.pathname)) {
      invalid(field, "GitHub URL for " + label + " must be pinned to a 40-character commit SHA.");
    }
  }
  return parsed.href;
}

function listOf(field) {
  const values = field.value.split(",").map(item => item.trim()).filter(Boolean);
  if (values.length > 16 || values.some(value => value.length > 40)) {
    invalid(field, "Use up to 16 items per list, with at most 40 characters per item.");
  }
  return [...new Set(values)];
}

async function encode(file) {
  const bytes = new Uint8Array(await file.arrayBuffer());
  let raw = "";
  for (let start = 0; start < bytes.length; start += 8192) {
    raw += String.fromCharCode(...bytes.subarray(start, start + 8192));
  }
  return btoa(raw);
}

// Reserve a release with normal JSON before streaming the file to the
// same origin. The server chooses the object key and validates the hash.
export async function putRelease(command, api) {
  if (command.op !== "prepare") return api(command);
  const { file, ...metadata } = command;
  const { upload } = await api(metadata);
  const endpoint = new URL("./api",location.href);
  endpoint.searchParams.set("upload",upload);
  if (new URL(location.href).searchParams.get("community") === "1") endpoint.searchParams.set("community","1");
  const response = await fetch(endpoint, {
    method: "PUT", credentials: "same-origin", referrerPolicy: "same-origin",
    headers: { "content-type": "application/octet-stream" }, body: file,
  });
  if (!response.ok) {
    const detail = await response.json().catch(() => null);
    const msg = typeof detail?.error === "string" && detail.error.trim()
      ? detail.error.trim()
      : (response.status ? `Package upload failed (HTTP ${response.status}).` : "Package upload failed.");
    throw new Error(msg);
  }
  try {
    return await response.json();
  } catch {
    throw new Error("Package upload returned an invalid response.");
  }
}

export function bindReleasePreview(input, preview, inspect = inspectPackageFile, onInspect = null) {
  let inspectSeq = 0;
  const onChange = async () => {
    const seq = ++inspectSeq;
    const file = input.files?.[0];
    if (!file) { preview.textContent = ""; return; }
    preview.textContent = "Inspecting package…";
    try {
      const info = await inspect(file);
      if (seq !== inspectSeq) return;
      preview.textContent = info.summary + " · sha256 " + info.sha256.slice(0, 12) + "…";
      if (typeof onInspect === "function") onInspect(info);
    } catch {
      if (seq !== inspectSeq) return;
      preview.textContent = "Could not inspect package locally.";
    }
  };
  input.addEventListener("change", onChange);
  return onChange;
}

// The server rechecks publisher rights and every field when saving. Namespace
// choices and locks here keep updates targeted to the intended listing.
export function publicationUsage({ usage, limits }) {
  return [
    `${usage.apps} of ${limits.apps} listings`,
    `${usage.storageBytes} of ${limits.storageBytes} package bytes`,
    `${usage.uploadsPerMinute} of ${limits.uploadsPerMinute} uploads in the last minute`,
  ].join(" · ") + ". Includes pending reservations.";
}

export function publishForm(container, data, submit, existing, apiCall) {
  const form = document.createElement("form");
  form.className = "pub-form";
  form.setAttribute("aria-labelledby", "publish-heading");
  form.innerHTML = formTemplate;
  const maxBytes = data.maxPackageBytes ?? 1048576;
  const maxLabel = maxBytes / 1048576 + " MiB";
  form.querySelector(".pub-limit").textContent =
    "One file, up to " + maxLabel + ". Include everything needed to run it. The store offers it as a download.";
  const preview = form.querySelector(".pub-preview");
  const field = name => form.elements.namedItem(name);
  const send = form.querySelector('[type="submit"]');
  const error = form.querySelector(".pub-error");
  const pages = form.querySelector(".pub-pages");
  const add = form.querySelector(".pub-add");

  let compiledRelease = null;
  const compileBtn = form.querySelector(".pub-compile-btn");
  const compileStatus = form.querySelector(".pub-compile-status");

  async function readUploadedFiles(fileList) {
    const out = [];
    for (const f of Array.from(fileList || [])) {
      if (!f) continue;
      out.push({
        path: f.webkitRelativePath || f.name,
        filename: f.name,
        base64: await encode(f),
      });
    }
    return out;
  }

  async function readBuildProof() {
    const textField = field("buildProof");
    const fileField = field("buildProofFile");
    let rawText = textField?.value?.trim?.() ?? "";
    const proofFile = fileField?.files?.[0];
    if (!rawText && proofFile) {
      if (typeof proofFile.text === "function") {
        rawText = (await proofFile.text()).trim();
      } else if (typeof proofFile.arrayBuffer === "function") {
        rawText = new TextDecoder().decode(await proofFile.arrayBuffer()).trim();
      }
    }
    if (!rawText) return null;
    try {
      return parseBuildProofJson(rawText);
    } catch (e) {
      invalid(textField || fileField, e.message);
    }
  }

  function readProvenanceMetadata() {
    const isCartridge = field("kind")?.value === "cartridge";
    const spdxVal = isCartridge
      ? (field("spdx")?.value?.trim?.() ?? "")
      : (field("provenanceSpdx")?.value?.trim?.() ?? "");
    const repoFullName = field("repoFullName")?.value?.trim?.() ?? "";
    const repoUrl = field("repoUrl")?.value?.trim?.() ?? "";
    const dtRepoUrl = field("dtRepoUrl")?.value?.trim?.() ?? "";
    const commitSha = field("commitSha")?.value?.trim?.() ?? "";
    const sourceEntry = field("sourceEntry")?.value?.trim?.() ?? "";
    return { spdxVal, repoFullName, repoUrl, dtRepoUrl, commitSha, sourceEntry };
  }

  if (compileBtn && apiCall) {
    compileBtn.onclick = async () => {
      const srcInput = field("sourceFiles");
      const srcFiles = srcInput?.files;
      if (!srcFiles || !srcFiles.length) {
        if (compileStatus) compileStatus.textContent = "Choose at least one source file to compile.";
        return;
      }
      compileBtn.disabled = true;
      if (compileStatus) compileStatus.textContent = "Compiling from source…";
      try {
        const files = await readUploadedFiles(srcFiles);
        const licenseFiles = await readUploadedFiles(field("licenseFiles")?.files);
        const previousLicenseFiles = await readUploadedFiles(field("previousLicenseFiles")?.files);
        const buildProof = await readBuildProof();
        const meta = readProvenanceMetadata();
        const isCartridge = field("kind")?.value === "cartridge";
        const payload = {
          op: "compile_source",
          targetKind: isCartridge ? "cartridge" : "roc",
          ...(isCartridge && field("systemId")?.value ? { systemId: field("systemId").value } : {}),
          ...(meta.sourceEntry ? { entry: meta.sourceEntry } : {}),
          files,
          ...(meta.spdxVal ? { spdx: meta.spdxVal } : {}),
          ...(licenseFiles.length ? { licenseFiles } : {}),
          ...(previousLicenseFiles.length ? { previousLicenseFiles } : {}),
          ...(buildProof ? { buildProof } : {}),
          ...(meta.repoFullName || meta.repoUrl ? {
            repo: {
              ...(meta.repoFullName ? { fullName: meta.repoFullName } : {}),
              ...(meta.repoUrl ? { githubUrl: meta.repoUrl } : {}),
            },
          } : {}),
          ...(meta.dtRepoUrl ? { dtRepo: meta.dtRepoUrl } : {}),
          ...(meta.commitSha ? { commit: meta.commitSha } : {}),
        };
        const res = await apiCall(payload);
        if (res?.ok && res.artifactBase64) {
          compiledRelease = {
            base64: res.artifactBase64,
            sha256: res.artifactSha256,
            filename: res.artifactFilename || "release.bin",
            size: res.artifactSize || 0,
            graphIds: res.graphIds || null,
          };
          const shaField = field("cartridgeSha256");
          if (shaField && res.artifactSha256) shaField.value = res.artifactSha256;
          const relField = field("release");
          if (relField) relField.required = false;
          if (compileStatus) {
            compileStatus.textContent =
              `Compiled ${compiledRelease.filename} (${compiledRelease.size} B · sha256 ${(res.artifactSha256 || "").slice(0, 12)}…)`;
          }
        } else if (res?.status === "isolated-build-required") {
          compiledRelease = null;
          if (compileStatus) {
            const key = res.buildPlan?.planKey || res.buildPlan?.buildKey || "";
            compileStatus.textContent =
              `Isolated builder required for this target; source & license provenance graph recorded${key ? ` (plan ${key.slice(0, 12)}…)` : ""}.`;
          }
        } else {
          compiledRelease = null;
          if (compileStatus) compileStatus.textContent = res?.error || "Source compilation failed.";
        }
      } catch (e) {
        compiledRelease = null;
        if (compileStatus) compileStatus.textContent = e?.message || "Source compilation failed.";
      } finally {
        compileBtn.disabled = false;
      }
    };
  }

  bindReleasePreview(field("release"), preview, inspectPackageFile, info => {
    const shaField = field("cartridgeSha256");
    if (shaField && info?.sha256) shaField.value = info.sha256;
  });

  function appendPage(page) {
    if (pages.children.length >= 5) return;
    const section = document.createElement("fieldset");
    section.innerHTML = pageTemplate;
    const title = section.querySelector("input");
    title.value = page?.title ?? "";
    section.querySelector("textarea").value = page?.markdown ?? "";
    section.querySelector("button").onclick = () => {
      section.remove();
      add.disabled = false;
      add.focus();
    };
    pages.append(section);
    add.disabled = pages.children.length === 5;
    if (!page) title.focus();
  }
  add.onclick = () => appendPage();

  for (const id of data.namespaces) {
    field("namespace").add(new Option(id === data.actor.id ? "My ID" : id, id));
  }
  const genreSelect = field("primaryGenre");
  for (const slug of GENRE_CATALOG) {
    genreSelect.add(new Option(genreLabel(slug), slug));
  }
  const systemSelect = field("systemId");
  if (systemSelect && typeof systemSelect.add === "function") {
    for (const sys of defaultRegistry.list()) {
      systemSelect.add(new Option(`${sys.displayName} (${sys.systemId})`, sys.systemId));
    }
  }
  const spdxList = form.querySelector("#pub-spdx-list");
  if (spdxList && typeof spdxList.append === "function") {
    for (const token of ALLOWED_SPDX_TOKENS) {
      spdxList.append(new Option(token, token));
    }
  }
  if (existing) {
    form.querySelector("h2").textContent = "Publish a new version";
    send.textContent = "Publish new version";
    for (const input of form.elements) {
      if (input.name === "primaryGenre" || input.name === "genres") continue;
      const value = existing[input.name];
      if (value == null || !input.name || input.type === "file") continue;
      input.value = Array.isArray(value) ? value.join(", ") : value;
    }
    const existingPrimary = (typeof existing.primaryGenre === "string" && existing.primaryGenre.trim())
      ? existing.primaryGenre.trim()
      : (Array.isArray(existing.genres) && typeof existing.genres[0] === "string" ? existing.genres[0].trim() : "");
    if (existingPrimary) {
      if (!GENRE_CATALOG.includes(existingPrimary) && isValidGenreSlug(existingPrimary)) {
        genreSelect.add(new Option(genreLabel(existingPrimary), existingPrimary));
      }
      genreSelect.value = existingPrimary;
    }
    if (Array.isArray(existing.genres)) {
      field("genres").value = existing.genres
        .filter(g => typeof g === "string" && g.trim() && g.trim() !== existingPrimary)
        .join(", ");
    }
    field("namespace").disabled = true;
    field("name").readOnly = true;
    if (existing.topology !== "sharded") field("shards").value = "2";
    field("version").value = "";
    field("version").placeholder = "Current version · " + existing.version;
    for (const page of existing.pages ?? []) appendPage(page);
  } else {
    field("namespace").value = data.actor.id;
  }
  if ((data.privateAllowances || data.publicAllowances) && apiCall) {
    const usage = document.createElement("p");
    usage.setAttribute("role", "status");
    form.querySelector(".pub-limit").after(usage);
    let request = 0;
    async function loadUsage() {
      const current = ++request;
      const namespace = field("namespace").value;
      usage.textContent = "Checking publication limits…";
      try {
        const result = await apiCall({ op: "allowance", namespace });
        if (current === request) usage.textContent = publicationUsage(result);
      } catch {
        if (current === request) usage.textContent = "Publication limits unavailable.";
      }
    }
    field("namespace").addEventListener("change", loadUsage);
    void loadUsage();
  }
  const cartridgeBox = form.querySelector(".pub-cartridge");
  const CARTRIDGE_FIELD_NAMES = [
    "systemId", "profileId", "spdx", "licenseState",
    "upstreamUrl", "upstreamRevision", "vendorUrl", "vendorRevision", "cartridgeSha256",
  ];
  const REQUIRED_CARTRIDGE_FIELDS = new Set(["systemId", "spdx", "licenseState", "cartridgeSha256"]);
  function syncProfileFromSystem() {
    const sysField = field("systemId");
    const profField = field("profileId");
    if (!sysField || !profField) return;
    const desc = defaultRegistry.get(sysField.value);
    if (desc) profField.value = desc.profileId;
  }
  function updateKindFields() {
    const isCartridge = field("kind")?.value === "cartridge";
    if (cartridgeBox) cartridgeBox.hidden = !isCartridge;
    for (const name of CARTRIDGE_FIELD_NAMES) {
      const el = field(name);
      if (!el) continue;
      el.disabled = !isCartridge;
      if (REQUIRED_CARTRIDGE_FIELDS.has(name)) el.required = isCartridge;
    }
    if (isCartridge && !field("profileId")?.value) syncProfileFromSystem();
  }
  function updateHelp() {
    const group = field("namespace").value !== data.actor.id;
    const kindVal = field("kind").value;
    const kindHelp = kindVal === "platform"
      ? "For a platform, list its supported hosts, such as Linux and Android."
      : kindVal === "cartridge"
        ? "For a cartridge, select the target VM system and attach the ROM/cartridge file."
        : "For an app, list the platforms it runs on, such as Web and Terminal.";
    form.querySelector(".pub-role").textContent = (group
      ? "You’re publishing for a group. Other authorized members can update this listing."
      : "This release belongs to your personal ID.") + " " + kindHelp;
  }
  function updateShards() {
    const input = field("shards");
    input.disabled = field("topology").value !== "sharded";
    input.parentElement.hidden = input.disabled;
  }
  field("namespace").onchange = updateHelp;
  field("kind").onchange = () => {
    updateHelp();
    updateKindFields();
  };
  if (systemSelect) systemSelect.onchange = syncProfileFromSystem;
  field("topology").onchange = updateShards;
  updateShards();
  updateKindFields();
  updateHelp();

  form.addEventListener("invalid", event => {
    event.target.closest("details")?.setAttribute("open", "");
  }, true);
  form.onsubmit = async event => {
    event.preventDefault();
    if (send.disabled) return;
    error.textContent = "";
    const original = send.textContent;
    try {
      const file = field("release")?.files?.[0];
      if (!file && !compiledRelease) {
        invalid(field("release"), "Choose a nonempty release file no larger than " + maxLabel + ".");
      }
      if (file && (!file.size || file.size > maxBytes)) {
        invalid(field("release"), "Choose a nonempty release file no larger than " + maxLabel + ".");
      }
      if (!file && compiledRelease && compiledRelease.size > maxBytes) {
        invalid(field("release"), "Choose a nonempty release file no larger than " + maxLabel + ".");
      }
      const listing = {};
      for (const key of ["namespace", "kind", "name", "title", "version", "description",
        "degraded", "audience", "topology", "image", "video", "launch"]) {
        listing[key] = field(key).value;
      }
      const primaryGenre = field("primaryGenre").value.trim();
      if (!isValidGenreSlug(primaryGenre)) {
        invalid(field("primaryGenre"), "Choose a primary genre.");
      }
      const rawExtras = field("genres").value.split(",").map(item => item.trim()).filter(Boolean);
      const seenGenres = new Set([primaryGenre]);
      const extraGenres = [];
      for (const slug of rawExtras) {
        if (!isValidGenreSlug(slug)) {
          invalid(field("genres"), "Use lowercase genre slugs separated by commas (letters, digits, single hyphens).");
        }
        if (!seenGenres.has(slug)) {
          seenGenres.add(slug);
          extraGenres.push(slug);
        }
      }
      if (extraGenres.length > 7) {
        invalid(field("genres"), "Use up to 7 additional genres (8 total including primary genre).");
      }
      listing.primaryGenre = primaryGenre;
      listing.genres = [primaryGenre, ...extraGenres];
      for (const key of ["image", "video", "launch"]) {
        if (listing[key]) {
          let parsed = null;
          try { parsed = new URL(listing[key]); } catch {}
          if (!parsed || parsed.protocol !== "https:" || parsed.username || parsed.password) {
            invalid(field(key), "Use an HTTPS address for hosted apps and media.");
          }
        }
      }
      if (listing.kind === "cartridge") {
        const sysField = field("systemId");
        const systemId = sysField?.value?.trim?.() ?? "";
        const sysDesc = defaultRegistry.get(systemId);
        if (!sysDesc) invalid(sysField, "Choose a registered VM system for this cartridge.");
        const profField = field("profileId");
        const rawProfileId = profField?.value?.trim?.() ?? "";
        const profileId = rawProfileId || sysDesc.profileId;
        if (profileId !== sysDesc.profileId) {
          invalid(profField, "Profile ID must match the selected system profile (" + sysDesc.profileId + ").");
        }
        const spdxField = field("spdx");
        const spdx = spdxField?.value?.trim?.() ?? "";
        const spdxCheck = checkSpdxPolicy(spdx);
        if (!spdxCheck.ok) invalid(spdxField, spdxCheck.reason);
        const stateField = field("licenseState");
        const licenseState = stateField?.value?.trim?.() ?? "";
        if (!CARTRIDGE_LICENSE_STATES.includes(licenseState)) {
          invalid(stateField, "Choose a valid license state.");
        }
        const upUrlField = field("upstreamUrl");
        const upstreamUrl = validateCommitUrlField(upUrlField, "upstreamUrl");
        const upRevField = field("upstreamRevision");
        const upstreamRevision = upRevField?.value?.trim?.() ?? "";
        if (upstreamUrl || upstreamRevision) {
          if (!upstreamUrl) {
            invalid(upUrlField, "Upstream source URL is required when an upstream commit SHA is provided.");
          }
          if (!HEX_40_RE.test(upstreamRevision)) {
            invalid(upRevField, "Upstream commit SHA must be a 40-character lowercase hex SHA.");
          }
          const upstreamSha = extractGitHubCommitSha(upstreamUrl);
          if (upstreamSha && upstreamSha !== upstreamRevision) {
            invalid(upRevField, "Upstream commit SHA must match the commit SHA in the upstream GitHub URL.");
          }
        }
        const venUrlField = field("vendorUrl");
        const vendorUrl = validateCommitUrlField(venUrlField, "vendorUrl");
        const venRevField = field("vendorRevision");
        const vendorRevision = venRevField?.value?.trim?.() ?? "";
        if (vendorUrl || vendorRevision) {
          if (!vendorUrl) {
            invalid(venUrlField, "Vendor mirror URL is required when a vendor commit SHA is provided.");
          }
          if (!HEX_40_RE.test(vendorRevision)) {
            invalid(venRevField, "Vendor commit SHA must be a 40-character lowercase hex SHA.");
          }
          const vendorSha = extractGitHubCommitSha(vendorUrl);
          if (vendorSha && vendorSha !== vendorRevision) {
            invalid(venRevField, "Vendor commit SHA must match the commit SHA in the vendor GitHub URL.");
          }
        }
        const shaField = field("cartridgeSha256");
        const cartridgeSha256 = shaField?.value?.trim?.() ?? "";
        if (!HEX_64_RE.test(cartridgeSha256)) {
          invalid(shaField, "Cartridge SHA-256 must be a 64-character lowercase hex digest.");
        }
        listing.systemId = systemId;
        listing.profileId = profileId;
        listing.spdx = spdx;
        listing.licenseState = licenseState;
        if (upstreamUrl) listing.upstreamUrl = upstreamUrl;
        if (upstreamRevision) listing.upstreamRevision = upstreamRevision;
        if (vendorUrl) listing.vendorUrl = vendorUrl;
        if (vendorRevision) listing.vendorRevision = vendorRevision;
        listing.cartridgeSha256 = cartridgeSha256;
      }
      for (const key of ["platforms", "required", "optional"]) listing[key] = listOf(field(key));
      if (!listing.platforms.length) invalid(field("platforms"), "Enter at least one supported platform.");
      for (const key of ["capacity", "tickRate", "serverFps", "minFps", "recommendedFps"]) {
        listing[key] = field(key).value ? field(key).valueAsNumber : null;
      }
      if (listing.recommendedFps && listing.recommendedFps < listing.minFps) {
        invalid(field("recommendedFps"), "Recommended FPS must be at least the minimum FPS.");
      }
      listing.shards = listing.topology === "sharded" ? field("shards").valueAsNumber : 1;
      listing.pages = Array.from(pages.children, section => ({
        title: section.querySelector("input").value,
        markdown: section.querySelector("textarea").value,
      }));
      if (listing.image && !listing.mediaTiers) {
        const tierSpec = renderMediaTierSpecs(listing.image, { id: existing?.id || "" });
        if (tierSpec.mediaTiers.thumb32 || tierSpec.mediaTiers.mid64 || tierSpec.mediaTiers.hi128) {
          listing.mediaTiers = tierSpec.mediaTiers;
        }
      }
      if (!existing && data.listings.some(item => item.namespace === listing.namespace &&
        item.name === listing.name.normalize("NFC"))) {
        invalid(field("name"), "This name already exists here. Open the listing to publish a new version.");
      }
      const extraProvenance = {};
      const provMeta = readProvenanceMetadata();
      const srcFilesList = field("sourceFiles")?.files;
      if (srcFilesList && srcFilesList.length > 0) {
        extraProvenance.sourceFiles = await readUploadedFiles(srcFilesList);
        if (provMeta.sourceEntry) extraProvenance.sourceEntry = provMeta.sourceEntry;
      }
      const licFilesList = field("licenseFiles")?.files;
      if (licFilesList && licFilesList.length > 0) {
        extraProvenance.licenseFiles = await readUploadedFiles(licFilesList);
      }
      const prevLicFilesList = field("previousLicenseFiles")?.files;
      if (prevLicFilesList && prevLicFilesList.length > 0) {
        extraProvenance.previousLicenseFiles = await readUploadedFiles(prevLicFilesList);
      }
      const parsedBuildProof = await readBuildProof();
      if (parsedBuildProof) {
        extraProvenance.buildProof = parsedBuildProof;
      }
      if (listing.kind !== "cartridge" && provMeta.spdxVal) {
        const spdxCheck = checkSpdxPolicy(provMeta.spdxVal);
        if (!spdxCheck.ok) invalid(field("provenanceSpdx"), spdxCheck.reason);
        extraProvenance.spdx = provMeta.spdxVal;
      }
      if (provMeta.repoFullName || provMeta.repoUrl) {
        extraProvenance.repo = {
          ...(provMeta.repoFullName ? { fullName: provMeta.repoFullName } : {}),
          ...(provMeta.repoUrl ? { githubUrl: provMeta.repoUrl } : {}),
        };
      }
      if (provMeta.dtRepoUrl) {
        extraProvenance.dtRepo = provMeta.dtRepoUrl;
      }
      if (provMeta.commitSha) {
        if (!HEX_40_RE.test(provMeta.commitSha)) {
          invalid(field("commitSha"), "Git commit SHA must be a 40-character lowercase hex SHA.");
        }
        extraProvenance.commit = provMeta.commitSha;
      }
      send.disabled = true;
      form.setAttribute("aria-busy", "true");
      if (file && file.size > 1048576) {
        send.textContent = "Checking file…";
        const hash = await crypto.subtle.digest("SHA-256", await file.arrayBuffer());
        const sha256 = Array.from(new Uint8Array(hash), b => b.toString(16).padStart(2,"0")).join("");
        send.textContent = "Uploading package…";
        await submit({ op: "prepare", listing, filename: file.name, size: file.size, sha256, ...extraProvenance, file });
      } else if (file) {
        await submit({ op: "publish", listing, base64: await encode(file), filename: file.name, ...extraProvenance });
      } else {
        await submit({
          op: "publish",
          listing,
          base64: compiledRelease.base64,
          filename: compiledRelease.filename,
          ...extraProvenance,
        });
      }
    } catch (cause) {
      error.textContent = cause.message || "Could not publish. Please try again.";
      (cause.field ?? error).focus();
    } finally {
      form.removeAttribute("aria-busy");
      send.disabled = false;
      send.textContent = original;
    }
  };

  const nodes = [form];
  if (apiCall) {
    if (existing?.id) {
      const historyBox = document.createElement("details");
      historyBox.className = "pub-form";
      const summary = document.createElement("summary");
      summary.textContent = "Version history & rollback";
      const body = document.createElement("div");
      historyBox.append(summary, body);
      let historySeq = 0;
      historyBox.ontoggle = async () => {
        if (!historyBox.open || body.dataset.loaded) return;
        const seq = ++historySeq;
        body.textContent = "Loading history…";
        try {
          const { versions } = await apiCall({ op: "releases", id: existing.id });
          if (seq !== historySeq) return;
          body.dataset.loaded = "1";
          body.replaceChildren();
          if (!versions?.length) {
            body.textContent = "No previous versions recorded yet.";
            return;
          }
          for (const v of versions) {
            const row = document.createElement("div");
            row.className = "pub-grid";
            const label = document.createElement("span");
            label.textContent = `${v.version || "?"} · ${v.filename} (${v.sha256.slice(0, 8)})${v.current ? " · Current" : ""}`;
            row.append(label);
            if (!v.current) {
              const btn = document.createElement("button");
              btn.type = "button";
              btn.textContent = "Restore this version";
              btn.onclick = async () => {
                btn.disabled = true;
                try {
                  await apiCall({ op: "rollback", id: existing.id, seq: v.seq });
                  delete body.dataset.loaded;
                  historyBox.ontoggle();
                } catch (e) {
                  error.textContent = e.message || "Rollback failed.";
                } finally {
                  btn.disabled = false;
                }
              };
              row.append(btn);
            }
            body.append(row);
          }
        } catch (e) {
          if (seq !== historySeq) return;
          body.textContent = e.message || "Could not load history.";
        }
      };
      nodes.push(historyBox);
    }

    const tokenBox = document.createElement("details");
    tokenBox.className = "pub-form";
    const tSummary = document.createElement("summary");
    tSummary.textContent = "API tokens (CLI publishing)";
    const tBody = document.createElement("div");
    tokenBox.append(tSummary, tBody);
    let tokenSeq = 0;
    const loadTokens = async () => {
      const seq = ++tokenSeq;
      tBody.textContent = "Loading tokens…";
      try {
        const { tokens } = await apiCall({ op: "token_list" });
        if (seq !== tokenSeq) return;
        tBody.replaceChildren();
        const labelInput = document.createElement("input");
        labelInput.placeholder = "Token label (e.g. GitHub CI)";
        labelInput.maxLength = 64;
        const mintBtn = document.createElement("button");
        mintBtn.type = "button";
        mintBtn.textContent = "Create publish token";
        const out = document.createElement("p");
        mintBtn.onclick = async () => {
          const clean = labelInput.value.trim();
          if (!clean) { out.textContent = "Enter a token label first."; return; }
          mintBtn.disabled = true;
          try {
            const minted = await apiCall({ op: "token_create", label: clean, scopes: ["read", "publish", "rollback"] });
            labelInput.value = "";
            await loadTokens();
            tBody.prepend(Object.assign(document.createElement("p"), {
              textContent: "Copy token now (shown once): " + minted.token,
            }));
          } catch (e) {
            out.textContent = e.message || "Could not create token.";
          } finally {
            mintBtn.disabled = false;
          }
        };
        tBody.append(labelInput, mintBtn, out);
        for (const t of tokens || []) {
          const row = document.createElement("div");
          row.className = "pub-grid";
          row.append(Object.assign(document.createElement("span"), {
            textContent: `${t.label} · ${t.prefix}… (${t.scopes.join(",")})${t.revoked ? " · Revoked" : ""}`,
          }));
          if (!t.revoked) {
            const rev = document.createElement("button");
            rev.type = "button";
            rev.textContent = "Revoke";
            rev.onclick = async () => {
              rev.disabled = true;
              try {
                await apiCall({ op: "token_revoke", prefix: t.prefix });
                await loadTokens();
              } catch (e) {
                out.textContent = e.message || "Could not revoke token.";
              } finally { rev.disabled = false; }
            };
            row.append(rev);
          }
          tBody.append(row);
        }
      } catch (e) {
        if (seq !== tokenSeq) return;
        delete tokenBox.dataset.loaded;
        tBody.textContent = e.message || "Tokens unavailable.";
      }
    };
    tokenBox.ontoggle = () => {
      if (tokenBox.open && !tokenBox.dataset.loaded) {
        tokenBox.dataset.loaded = "1";
        loadTokens();
      }
    };
    nodes.push(tokenBox);
  }
  container.replaceChildren(...nodes);
}
