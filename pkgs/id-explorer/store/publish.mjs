import { inspectPackageFile } from "./wasm-preview.mjs";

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
      <option value="app">App</option><option value="platform">Platform</option>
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
  field.closest("details")?.setAttribute("open", "");
  throw Object.assign(new Error(message), { field });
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

export function bindReleasePreview(input, preview, inspect = inspectPackageFile) {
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

  bindReleasePreview(field("release"), preview);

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
  if (data.privateAllowances && apiCall) {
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
  function updateHelp() {
    const group = field("namespace").value !== data.actor.id;
    form.querySelector(".pub-role").textContent = (group
      ? "You’re publishing for a group. Other authorized members can update this listing."
      : "This release belongs to your personal ID.") + " " + (field("kind").value === "platform"
      ? "For a platform, list its supported hosts, such as Linux and Android."
      : "For an app, list the platforms it runs on, such as Web and Terminal.");
  }
  function updateShards() {
    const input = field("shards");
    input.disabled = field("topology").value !== "sharded";
    input.parentElement.hidden = input.disabled;
  }
  field("namespace").onchange = field("kind").onchange = updateHelp;
  field("topology").onchange = updateShards;
  updateShards();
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
      const file = field("release").files[0];
      if (!file || !file.size || file.size > maxBytes) {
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
      if (!existing && data.listings.some(item => item.namespace === listing.namespace &&
        item.name === listing.name.normalize("NFC"))) {
        invalid(field("name"), "This name already exists here. Open the listing to publish a new version.");
      }
      send.disabled = true;
      form.setAttribute("aria-busy", "true");
      if (file.size > 1048576) {
        send.textContent = "Checking file…";
        const hash = await crypto.subtle.digest("SHA-256", await file.arrayBuffer());
        const sha256 = Array.from(new Uint8Array(hash), b => b.toString(16).padStart(2,"0")).join("");
        send.textContent = "Uploading package…";
        await submit({ op: "prepare", listing, filename: file.name, size: file.size, sha256, file });
      } else {
        await submit({ op: "publish", listing, base64: await encode(file), filename: file.name });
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
