const search = document.querySelector("#search");
const query = document.querySelector("#query");
const reader = document.querySelector("#reader");
const publish = document.querySelector("#publish");
const author = document.querySelector("#author");
const editor = document.querySelector("#editor");
const draft = document.querySelector("#draft");
const grant = document.querySelector("#grant");
const revoke = document.querySelector("#revoke");
const status = document.querySelector("#status");
const results = document.querySelector("#results");
const list = results.querySelector("ol");
const opened = document.querySelector("#opened");

const cite = document.querySelector("#cite");
const citation = document.querySelector("#citation");
const passage = document.querySelector("#passage");
const info = document.querySelector("#passage-info");
let selected;
let quoteRequest;
let sessionAttempt;
let currentRequest;
let activeToken;
let session;
grant.disabled = true;
revoke.disabled = true;

async function openSession(account) {
  const attempt = {};
  sessionAttempt = attempt;
  session = undefined;
  activeToken = undefined;
  list.replaceChildren();
  results.hidden = true;
  draft.value = "";
  clearOpened();
  const result = await post("session", { account });
  if (attempt !== sessionAttempt) throw new Error("session changed");

  session = result.session;
  const local = result.local_notebook === true;
  publish.hidden = local;
  author.hidden = !local;
  editor.hidden = account !== "reader-a";
  draft.value = "";
  if (local) {
    grant.textContent = "Grant current Note A to Reader B";
    revoke.textContent = "Revoke Reader B grant";
  }
  publish.disabled = account !== "reader-a";
  grant.disabled = account !== "reader-a";
  revoke.disabled = account !== "reader-a";
}

reader.addEventListener("change", async () => {
  currentRequest?.abort();
  status.textContent = "Opening ID session…";
  try {
    await openSession(reader.value);
    status.textContent = reader.value === "reader-a"
      ? "Reader A session active."
      : "Reader B session active; only granted revisions are searchable.";
  } catch {
    status.textContent = "Could not open the ID session.";
  }
});

editor.addEventListener("submit", async (event) => {
  event.preventDefault();
  if (!session || reader.value !== "reader-a") return;
  const current = session;
  const text = draft.value;
  if (!text.trim() || new TextEncoder().encode(text).length > 1024) {
    status.textContent = "Enter note text of at most 1,024 UTF-8 bytes.";
    return;
  }
  const source = document.querySelector("#source").value;
  try {
    const result = await post("publish", { session, source, text });
    if (session !== current) return;
    if (draft.value === text) draft.value = "";
    activeToken = undefined;
    list.replaceChildren();
    results.hidden = true;
    clearOpened();
    status.textContent = "Published " + result.published[0] + ". Search again.";
  } catch {
    status.textContent = "Could not publish. Check the note length and current account.";
  }
});

grant.addEventListener("click", async () => {
  if (!session || reader.value !== "reader-a") return;
  status.textContent = "Granting Reader B access…";
  try {
    const result = await post("grant", { session });
    status.textContent = result.already_active
      ? "Reader B already has the " + result.granted + " grant."
      : "Granted Reader B access to " + result.granted + ".";
  } catch {
    status.textContent = "Reader A's current ID session could not grant access.";
  }
});

revoke.addEventListener("click", async () => {
  if (!session || reader.value !== "reader-a") return;
  status.textContent = "Revoking Reader B access…";
  try {
    const result = await post("revoke", { session });
    status.textContent = result.revoked
      ? "Revoked Reader B's " + result.scope + " grant."
      : "Reader B has no active " + result.scope + " grant.";
  } catch {
    status.textContent = "Reader A's current ID session could not revoke access.";
  }
});

publish.addEventListener("click", async () => {
  if (!session || reader.value !== "reader-a") return;
  status.textContent = "Publishing two notes through Reader A's ID session…";
  try {
    const result = await post("publish", { session });
    status.textContent = "Created " + result.published.join(" and ") + ". Search as Reader A or switch to Reader B.";
  } catch {
    status.textContent = "Reader A's current ID session could not publish the sample notes.";
  }
});

function clearQuote() {
  quoteRequest?.abort();
  passage.textContent = "";
  info.textContent = "";
}

function clearOpened() {
  clearQuote();
  citation.value = "";
  cite.reset();
  selected = undefined;
  opened.hidden = true;
  for (const id of ["identity", "provenance", "text"]) {
    document.getElementById(id).textContent = "";
  }
}

function startRequest() {
  currentRequest?.abort();
  currentRequest = new AbortController();
  clearOpened();
  return currentRequest.signal;
}

async function post(action, body, signal) {
  const response = await fetch("/api/atlas-notes/" + action, {
    method: "POST",
    headers: { "Content-Type": "application/json" },
    cache: "no-store",
    body: JSON.stringify(body),
    signal,
  });
  if (!response.ok) throw new Error("request failed");
  return action === "export" ? response.blob() : response.json();
}

function addText(parent, tag, text) {
  const element = document.createElement(tag);
  element.textContent = text;
  parent.append(element);
  return element;
}

function revisionLabel(source) {
  return source.source_id + " · " + source.revision_id;
}

async function openHit(token, index) {
  if (token !== activeToken) return;
  const signal = startRequest();
  status.textContent = "Opening the permitted revision…";
  try {
    const revision = await post("open", { token, index, session }, signal);
    if (signal.aborted) return;
    document.querySelector("#identity").textContent = revisionLabel(revision.source);
    document.querySelector("#provenance").textContent = "Provenance: " + revision.provenance_id;
    document.querySelector("#text").textContent = revision.text;
    selected = { token, index };
    opened.hidden = false;
    document.querySelector("#opened-title").focus();
    status.textContent = "Revision opened.";
  } catch {
    if (signal.aborted) return;
    activeToken = undefined;
    list.replaceChildren();
    results.hidden = true;
    status.textContent = "This revision could not be opened. Search again to check current access.";
    query.focus();
  }
}

async function requestQuote(action, data) {
  clearQuote();
  if (!session) return;
  quoteRequest = new AbortController();
  const { signal } = quoteRequest;
  try {
    const result = await post(action, { session, ...data }, signal);
    if (signal.aborted) return;
    if (result.kind !== "matched") {
      status.textContent = {
        ambiguous: "Ambiguous passage. Add text immediately before or after it.",
        missing: "Passage missing. Check the exact text and context.",
        unavailable: "Cited revision unavailable for this reader.",
      }[result.kind];
      return;
    }
    citation.value = JSON.stringify(result.citation);
    info.textContent = revisionLabel(result.citation.source) + " · " + result.citation.provenance_id
      + " · Unicode code points [" + result.start + ", " + result.end + ")";
    passage.textContent = result.text;
    status.textContent = "Passage opened. Citation ready to copy.";
    info.focus();
  } catch {
    if (!signal.aborted) status.textContent = "Check the citation and current revision access.";
  }
}

cite.addEventListener("input", () => {
  clearQuote();
  citation.value = "";
});
cite.addEventListener("submit", (event) => {
  event.preventDefault();
  if (!selected) return;
  const selector = { type: "TextQuoteSelector" };
  for (const [key, value] of new FormData(cite)) {
    if (value) selector[key] = value;
  }
  requestQuote("cite", { ...selected, selector });
});

citation.addEventListener("input", clearQuote);
document.querySelector("#resolve").addEventListener("submit", (event) => {
  event.preventDefault();
  clearQuote();
  try {
    requestQuote("resolve", { citation: JSON.parse(citation.value) });
  } catch {
    status.textContent = "Paste a complete citation JSON object.";
  }
});
document.querySelector("#copy").addEventListener("click", async () => {
  if (!citation.value) {
    status.textContent = "Create or paste a citation first.";
    return;
  }
  citation.select();
  try {
    await navigator.clipboard.writeText(citation.value);
    status.textContent = "Citation copied.";
  } catch {
    status.textContent = "Copy the selected citation using your device controls.";
  }
});

function showHit(hit, index, token) {
  const item = document.createElement("li");
  const details = document.createElement("details");
  item.append(details);
  addText(details, "summary", revisionLabel(hit.source));
  addText(details, "p", "Matched terms: " + hit.matched_terms.join(", "));
  addText(details, "p", "Provenance: " + hit.provenance_id);
  if (hit.permitted_links.length > 0) {
    addText(details, "h3", "Permitted one-hop links");
    const links = document.createElement("ul");
    details.append(links);
    for (const link of hit.permitted_links) {
      addText(links, "li", revisionLabel(link.target) + " · " + link.edge_id + " · " + link.provenance_id);
    }
  }
  const open = addText(details, "button", "Open exact revision");
  open.addEventListener("click", () => openHit(token, index));
  const download = addText(details, "button", "Export revision as JSON");
  download.addEventListener("click", async () => {
    if (token !== activeToken) return;
    const signal = startRequest();
    const requestingSession = session;
    try {
      const data = await post("export", { token, index, session }, signal);
      if (signal.aborted || token !== activeToken || session !== requestingSession) return;
      const url = URL.createObjectURL(data);
      const link = document.createElement("a");
      link.href = url;
      link.download = "atlas-note.json";
      link.click();
      setTimeout(() => URL.revokeObjectURL(url), 1000);
      status.textContent = "Revision exported.";
    } catch {
      if (!signal.aborted) status.textContent = "Export refused. Search again to check current access.";
    }
  });
  list.append(item);
}

search.addEventListener("submit", async (event) => {
  event.preventDefault();
  const signal = startRequest();
  activeToken = undefined;
  results.hidden = true;
  list.replaceChildren();
  status.textContent = "Searching…";
  try {
    if (!session) await openSession(reader.value);
    const { response, token } = await post("search", { query: query.value, session }, signal);
    if (signal.aborted) return;
    if (response.status.kind === "unavailable") {
      status.textContent = "Search unavailable: " + response.status.reason;
      return;
    }
    if (response.status.kind !== "ready") throw new Error("unknown search status");
    if (response.hits.length === 0) {
      status.textContent = "No matching notes.";
      return;
    }
    activeToken = token;
    response.hits.forEach((hit, index) => showHit(hit, index, token));
    results.hidden = false;
    status.textContent = response.hits.length + (response.hits.length === 1 ? " result." : " results.");
    list.querySelector("summary").focus();
  } catch {
    if (signal.aborted) return;
    list.replaceChildren();
    activeToken = undefined;
    status.textContent = "Search unavailable. Try again when the provider is online.";
  }
});

openSession(reader.value).then(() => {
  status.textContent = author.hidden
    ? "Reader A ID session active. Create the sample notes to begin."
    : "Reader A ID session active. Write a note or search this local notebook.";
}).catch(() => {
  status.textContent = "Could not open the ID session.";
});
