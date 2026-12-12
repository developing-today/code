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

const formTemplate = `
  <h2 id="publish-heading">Publish a release</h2>
  <p>Fields marked * are required. Anyone with access to this store can download the release.</p>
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
  ${area("description", "Description *", 2000, 3, 'required placeholder="What can someone do with this release?"')}
  <label class="pub-file">Release file *
    <input type="file" name="release" required>
    <small>One file, up to 1 MiB. Include everything needed to run it. The store offers it as a download.</small>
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

// The server rechecks publisher rights and every field when saving. Namespace
// choices and locks here keep updates targeted to the intended listing.
export function publishForm(container, data, submit, existing) {
  const form = document.createElement("form");
  form.className = "pub-form";
  form.setAttribute("aria-labelledby", "publish-heading");
  form.innerHTML = formTemplate;
  const field = name => form.elements.namedItem(name);
  const send = form.querySelector('[type="submit"]');
  const error = form.querySelector(".pub-error");
  const pages = form.querySelector(".pub-pages");
  const add = form.querySelector(".pub-add");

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
    field("namespace").add(new Option(id === data.actor.id ? "My ID · " + id : id, id));
  }
  if (existing) {
    form.querySelector("h2").textContent = "Publish a new version";
    send.textContent = "Publish new version";
    for (const input of form.elements) {
      const value = existing[input.name];
      if (value == null || !input.name || input.type === "file") continue;
      input.value = Array.isArray(value) ? value.join(", ") : value;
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
    try {
      const file = field("release").files[0];
      if (!file || !file.size || file.size > 1048576) {
        invalid(field("release"), "Choose a nonempty release file no larger than 1 MiB.");
      }
      const listing = {};
      for (const key of ["namespace", "kind", "name", "title", "version", "description",
        "degraded", "audience", "topology", "image", "video", "launch"]) {
        listing[key] = field(key).value;
      }
      for (const key of ["image", "video", "launch"]) {
        if (listing[key] && new URL(listing[key]).protocol !== "https:") {
          invalid(field(key), "Use an HTTPS address for hosted apps and media.");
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
      await submit({ op: "publish", listing, base64: await encode(file), filename: file.name });
    } catch (cause) {
      error.textContent = cause.message || "Could not publish. Please try again.";
      (cause.field ?? error).focus();
    } finally {
      form.removeAttribute("aria-busy");
      send.disabled = false;
    }
  };
  container.replaceChildren(form);
}
