// DOM-only view. The caller supplies the shared browser verifier and independently
// pinned public keys. No object from the listing is trusted until opened by ID.
const base = "/try/replay-objects/v1/";
const idPattern = /^[a-f0-9]{64}$/;
const maxBytes = 4 * 1024 * 1024;
const warning = "UNTRUSTED EVIDENCE. Do not execute this data or use it for scoring.";
const decode = (bytes) => new TextDecoder("utf-8", { fatal: true }).decode(bytes);
const sha = async (bytes) =>
  Array.from(new Uint8Array(await crypto.subtle.digest("SHA-256", bytes)), (b) =>
    b.toString(16).padStart(2, "0"),
  ).join("");

async function bounded(response, limit) {
  if (!response.ok || !response.body) throw Error("Request failed (" + response.status + ").");
  const reader = response.body.getReader();
  const bytes = new Uint8Array(limit);
  let n = 0;
  for (;;) {
    const { done, value } = await reader.read();
    if (done) return bytes.subarray(0, n);
    if (n + value.length > limit) {
      await reader.cancel();
      throw Error("Response exceeds the size limit.");
    }
    bytes.set(value, n);
    n += value.length;
  }
}

export async function inspectReplay(bytes, { inspect, pins }, expected) {
  if (!bytes.length || bytes.length > maxBytes) throw Error("Select an envelope up to 4 MiB.");
  const id = await sha(bytes);
  if (expected !== undefined && expected !== id) throw Error("Object ID mismatch.");
  const doc = JSON.parse(decode(bytes));
  const pinned = typeof doc?.issuer === "string" && idPattern.test(doc.issuer) && pins.includes(doc.issuer);
  const verdict = await inspect(bytes, { publicKey: pinned ? doc.issuer : "" });
  if (!["official", "foreign", "unsigned", "invalid"].includes(verdict))
    throw Error("Expected a canonical public replay envelope.");
  const trust = pinned && verdict === "official" ? "pinned" : verdict === "official" ? "foreign" : verdict;
  return { id, bytes, doc, trust };
}

export function mountReplayLibrary(
  root,
  { viewerId, pins = [], inspect, onSelect = null, initialId = null, app = null, appId = null, overlay = false },
) {
  const rawFilterApp =
    typeof appId === "string" && appId.trim()
      ? appId.trim()
      : typeof app === "string" && app.trim()
        ? app.trim()
        : null;
  const filterApp = rawFilterApp && /^[A-Za-z0-9._/-]{1,128}$/.test(rawFilterApp) ? rawFilterApp : null;
  const isOverlay = Boolean(overlay);
  const document = root.ownerDocument;
  const element = (parent, tag, text, className) => {
    const el = document.createElement(tag);
    if (text) el.textContent = text;
    if (className) el.className = className;
    parent.append(el);
    return el;
  };
  const button = (parent, text, click) => {
    const el = element(parent, "button", text);
    el.type = "button";
    el.onclick = click;
    return el;
  };
  const check = (parent, text) => {
    const label = element(parent, "label");
    const input = element(label, "input");
    input.type = "checkbox";
    label.append(" " + text);
    return input;
  };
  const section = element(
    root,
    "section",
    null,
    isOverlay ? "replay-library replay-library-overlay" : "replay-library",
  );
  if (isOverlay && section.dataset) section.dataset.replayOverlay = "1";
  if (filterApp && section.dataset) section.dataset.replayApp = filterApp;
  element(section, "h2", filterApp ? "Public replay evidence · " + filterApp : "Public replay evidence");
  element(
    section,
    "p",
    "Open an object to check its ID and signature. A signature alone cannot verify a score.",
  );
  const tools = element(section, "div", null, "replay-tools");
  const include = check(tools, "Show quarantined evidence");
  const caution = element(section, "p", warning, "replay-warning");
  caution.hidden = true;
  caution.setAttribute("role", "alert");
  const status = element(section, "p", null, "replay-status");
  status.setAttribute("role", "status");
  const list = element(section, "ol", null, "replay-list");
  const next = button(section, "Next page", () => refresh(cursor));
  next.hidden = true;
  const preview = element(section, "div", null, "replay-preview");
  let generation = 0,
    cursor = null,
    download,
    pending,
    closed = false;
  const settings = { inspect, pins: [...pins] };
  const reset = () => {
    generation++;
    pending?.abort();
    pending = new AbortController();
    if (download) URL.revokeObjectURL(download);
    download = null;
    preview.replaceChildren();
    status.textContent = "";
  };
  const perform = async (task) => {
    if (closed) return;
    reset();
    const current = generation;
    const active = () => current === generation && !closed;
    const request = async (path, options, limit) =>
      bounded(
        await fetch(base + path, {
          credentials: "same-origin",
          mode: "same-origin",
          redirect: "error",
          cache: "no-store",
          signal: pending.signal,
          ...options,
        }),
        limit,
      );
    try {
      await task(active, request);
    } catch (error) {
      if (active()) status.textContent = error instanceof SyntaxError ? "Invalid JSON." : error.message;
    }
  };
  function show(item, local = false) {
    const { id, bytes, doc, trust } = item;
    if (trust !== "pinned") {
      if (!local && !include.checked)
        throw Error("Hidden by local trust settings. Enable quarantined evidence to inspect.");
      element(preview, "strong", warning, "replay-warning");
    }
    element(preview, "h3", local ? "Local preview" : "Retrieved evidence");
    element(preview, "p", doc.kind + " · " + bytes.length + " bytes · " + trust);
    element(preview, "code", id);
    element(preview, "p", "Issuer " + (doc.issuer ?? "unsigned"));
    if (doc.previous) element(preview, "p", "Previous object " + doc.previous);
    const details = element(preview, "details");
    element(details, "summary", "View exact JSON envelope");
    element(details, "pre", decode(bytes));
    if (doc.kind !== "encrypted") {
      const payload = element(preview, "details");
      element(payload, "summary", "Inspect decoded payload as text");
      try {
        const data = Uint8Array.from(atob(doc.payload), (c) => c.charCodeAt(0));
        element(payload, "pre", decode(data));
      } catch {
        element(payload, "p", "Binary payload. Inspect the original bytes before sharing.");
      }
    }
    const link = element(preview, "a", "Download inert copy");
    download = URL.createObjectURL(new Blob([bytes], { type: "application/octet-stream" }));
    link.href = download;
    link.download = id + ".json";
    if (!local && trust === "pinned" && ["run", "receipt"].includes(doc.kind) && onSelect)
      button(preview, "Open replay", () => onSelect(item));
  }
  function open(id) {
    return perform(async (active, request) => {
      if (typeof id !== "string" || !idPattern.test(id))
        throw Error("Enter a 64-character lowercase SHA-256 ID.");
      status.textContent = "Checking object…";
      const bytes = await request(id + (include.checked ? "?includeUntrusted=1" : ""), {}, maxBytes);
      const item = await inspectReplay(bytes, settings, id);
      if (!active()) return;
      status.textContent = "";
      show(item);
    });
  }
  function refresh(after = null) {
    return perform(async (active, request) => {
      list.replaceChildren();
      next.hidden = true;
      const args = new URLSearchParams();
      if (include.checked) args.set("includeUntrusted", "1");
      if (after) args.set("cursor", after);
      status.textContent = "Loading public evidence…";
      const page = JSON.parse(decode(await request(args.size ? "?" + args : "", {}, 65536)));
      if (!active()) return;
      if (!Array.isArray(page?.objects) || page.objects.length > 100) throw Error("Invalid inventory.");
      for (const row of page.objects) {
        if (typeof row?.id !== "string" || !idPattern.test(row.id)) continue;
        if (filterApp && row.appId !== filterApp) continue;
        const hidden = row.trust !== "official" || row.warning !== false;
        if (hidden && !include.checked) continue;
        const entry = element(list, "li");
        if (hidden) element(entry, "strong", "Quarantined · ", "replay-warning");
        else {
          const parts = [];
          if (["receipt", "run", "artifact", "encrypted"].includes(row.kind)) parts.push(row.kind);
          if (typeof row.appId === "string" && /^[A-Za-z0-9._/-]{1,128}$/.test(row.appId))
            parts.push(row.appId);
          if (Number.isSafeInteger(row.score)) parts.push("Score " + row.score);
          if (typeof row.receivedAt === "string" || Number.isSafeInteger(row.receivedAt)) {
            const date = new Date(row.receivedAt);
            if (Number.isFinite(date.getTime())) parts.push("Received " + date.toISOString());
          }
          if (parts.length) element(entry, "span", parts.join(" · ") + " ");
        }
        button(entry, row.id, () => open(row.id));
      }
      cursor = page.cursor;
      next.hidden = !(
        typeof cursor === "string" &&
        cursor.length &&
        cursor.length <= 2048 &&
        cursor !== after
      );
      status.textContent = list.childElementCount
        ? "Provider listing. Select an ID for local verification."
        : "No matching objects on this page.";
    });
  }
  include.onchange = () => {
    caution.hidden = !include.checked;
    return refresh();
  };
  button(tools, "Refresh", () => refresh());
  const lookup = element(tools, "input");
  lookup.type = "text";
  lookup.maxLength = 64;
  lookup.placeholder = "Replay object ID";
  lookup.setAttribute("aria-label", "Replay object SHA-256");
  if (typeof initialId === "string" && idPattern.test(initialId)) lookup.value = initialId;
  button(tools, "Inspect", () => open(lookup.value.trim()));
  const deposit = element(section, "fieldset", null, "replay-deposit");
  if (isOverlay) deposit.hidden = true;
  element(deposit, "legend", "Publish a public envelope");
  if (typeof viewerId === "string" && /^u-[a-f0-9]{64}$/.test(viewerId)) {
    element(
      deposit,
      "p",
      "Choose a public replay envelope. Review its full contents before sharing. Never publish private data or credentials.",
    );
    const picker = element(deposit, "input");
    picker.type = "file";
    picker.accept = ".json,application/json";
    picker.setAttribute("aria-label", "Select public replay envelope");
    picker.onchange = () =>
      perform(async (active, request) => {
        const file = picker.files?.[0];
        picker.value = "";
        if (!file) return;
        if (file.size > maxBytes) throw Error("Envelope exceeds 4 MiB.");
        const bytes = new Uint8Array(await file.arrayBuffer());
        const item = await inspectReplay(bytes, settings);
        if (!active()) return;
        show(item, true);
        const consent = check(
          preview,
          "I reviewed this object and consent to making all of its bytes public.",
        );
        const publish = button(preview, "Publish publicly", async () => {
          if (!active() || !consent.checked || publish.disabled) return;
          consent.disabled = publish.disabled = true;
          status.textContent = "Publishing…";
          try {
            const body = await request(
              item.id,
              {
                method: "PUT",
                headers: {
                  "content-type": "application/json",
                  "x-id-viewer": viewerId,
                },
                body: bytes,
              },
              4096,
            );
            const ack = JSON.parse(decode(body));
            if (!active()) return;
            if (ack?.id !== item.id) throw Error("Deposit acknowledgement mismatch.");
            status.textContent = "Published " + item.id + (ack.trust === "official" ? "" : " · " + warning);
          } catch (error) {
            if (active()) {
              status.textContent = "Publication could not be confirmed. " + error.message;
              consent.checked = false;
              consent.disabled = false;
            }
          }
        });
        publish.disabled = true;
        consent.onchange = () => {
          publish.disabled = !consent.checked;
        };
      });
  } else element(deposit, "p", "Sign in to publish. Reading public objects is available without an account.");
  void refresh();
  return {
    refresh: () => refresh(),
    destroy() {
      closed = true;
      reset();
      section.remove();
    },
  };
}
