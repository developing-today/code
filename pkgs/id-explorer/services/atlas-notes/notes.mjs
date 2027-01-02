// Browser-local equivalent of the synthetic-reader scenario in
// pkgs/id/apps/atlas-notes. Demo readers are a UI model, never ID credentials.
import { createBm25Index, searchBm25 } from "./bm25.mjs";
import { tokenizeWikilinks } from "./wikilinks.mjs";
import { ATLAS_NOTES_BRIDGE } from "../../player/non-roc-bridge.mjs";
import { attachAutoHints } from "../../player/auto-hints.mjs";
import { attachLinkPreviews } from "../../player/link-preview.mjs";
import { recordAppGraphSnapshot } from "../../player/graph-sync.mjs";

const $ = id => document.getElementById(id);
const notes = new Map();
let grant, epoch = 0;
const author = () => $("reader").value === "reader-a";
const readable = note => !!note && (author() || note === grant);
const label = note => note.source.source_id + "@" + note.source.revision_id;
const status = message => { $("status").textContent = message; };
const isOffline = () =>
  (typeof navigator !== "undefined" && navigator.onLine === false) ||
  (typeof location !== "undefined" && location.protocol === "file:");

function createWikilinkAnchor(tok) {
  const a = document.createElement("a");
  a.className = "wikilink wikilink-" + tok.kind;
  a.href = tok.href;
  a.dataset.wikilink = tok.target;
  a.dataset.linkRef = tok.target;
  if (tok.fallbackHref) {
    a.dataset.fallbackHref = tok.fallbackHref;
    a.title = tok.fallbackHref;
  }
  a.textContent = tok.label;
  return a;
}

function syncNotesToGraphCache() {
  try {
    const lines = [];
    for (const note of notes.values()) {
      const subj = `id.atlas-notes/v1:note:${note.source.source_id}`;
      lines.push(`${subj}\ttitle\t${JSON.stringify(label(note))}`);
      lines.push(`${subj}\tref\t${JSON.stringify(ATLAS_NOTES_BRIDGE.refPrefix + note.source.source_id)}`);
      const links = tokenizeWikilinks(note.text, { offline: isOffline() }).filter(t => t.type === "wikilink");
      for (const link of links) {
        lines.push(`${subj}\tlinks_to\t${JSON.stringify(link.target)}`);
      }
    }
    if (lines.length) {
      recordAppGraphSnapshot("atlas-notes", "local", lines.join("\n"));
    }
  } catch {}
}

function renderTextWithWikilinks(container, text) {
  container.replaceChildren();
  const tokens = tokenizeWikilinks(text, { offline: isOffline() });
  for (const tok of tokens) {
    if (tok.type === "wikilink") {
      container.append(createWikilinkAnchor(tok));
    } else {
      container.append(document.createTextNode(tok.text));
    }
  }
}

function record(id, revision, text, provenance = "pub-local-" + id + "-r" + revision) {
  return {
    format: "id.atlas-note.v1",
    source: { source_id: id, revision_id: "r" + revision },
    provenance_id: provenance, text,
  };
}

function clearResults() {
  epoch++;
  $("hits").replaceChildren();
  $("results").hidden = $("opened").hidden = true;
  for (const id of ["identity", "provenance"]) $(id).textContent = "";
  $("text").replaceChildren();
}

function refresh(message) {
  clearResults();
  $("author").hidden = !author();
  $("publish").hidden = !author() || notes.size > 0;
  $("grant").hidden = !author() || !notes.has("note-a") || !!grant;
  $("revoke").hidden = !author() || !grant;
  $("scope").textContent = grant
    ? "Reader B can open " + label(grant) + ". Existing downloads stay with their recipients."
    : "Reader B has no shared revisions.";
  status(message);
}

$("reader").onchange = () => {
  $("draft").value = "";
  $("query").value = "";
  refresh("Search again as the selected reader.");
};
$("publish").onclick = () => {
  if (!author() || notes.size) return;
  // The two current and permitted revisions from the bundled orchard fixture.
  notes.set("note-a", record("note-a", 2, "The orchard ledger records spring grafts.", "pub-a2"));
  notes.set("note-b", record("note-b", 1, "The orchard ledger records winter pruning.", "pub-b1"));
  syncNotesToGraphCache();
  $("query").value = "orchard";
  refresh("Created note-a@r2 and note-b@r1. Search for orchard.");
};
$("editor").onsubmit = event => {
  event.preventDefault();
  if (!author()) return;
  const text = $("draft").value;
  if (!text.trim() || new TextEncoder().encode(text).length > 1024) {
    status("Enter nonblank text of at most 1,024 UTF-8 bytes.");
    return;
  }
  const id = $("source").value;
  const previous = notes.get(id);
  const next = previous ? Number(previous.source.revision_id.slice(1)) + 1 : 1;
  const note = record(id, next, text);
  notes.set(id, note);
  syncNotesToGraphCache();
  if (id === "note-a") grant = undefined;
  $("draft").value = "";
  refresh("Published " + label(note) + ". Search for a word from your note.");
};
$("grant").onclick = () => {
  if (!author() || !notes.has("note-a")) return;
  grant = notes.get("note-a");
  refresh("Shared " + label(grant) + " with Reader B.");
};
$("revoke").onclick = () => {
  if (!author()) return;
  grant = undefined;
  refresh("Revoked the grant.");
};

function displayHit(note, terms, score) {
  const row = document.createElement("article");
  const generation = epoch;
  function add(tag, text) {
    const el = document.createElement(tag);
    el.textContent = text;
    row.append(el);
    return el;
  }
  add("strong", label(note));
  add("small", "Matched " + terms.join(", ") + " · score " + score.toFixed(2) + " · " + note.provenance_id);
  const other = notes.get("note-b");
  if (note.provenance_id === "pub-a2" && other?.provenance_id === "pub-b1" && readable(other)) {
    add("small", "Linked revision · " + label(other));
  }
  const links = tokenizeWikilinks(note.text, { offline: isOffline() }).filter(tok => tok.type === "wikilink");
  if (links.length) {
    const refs = document.createElement("small");
    refs.append(document.createTextNode("Links · "));
    links.forEach((tok, idx) => {
      if (idx > 0) refs.append(document.createTextNode(", "));
      refs.append(createWikilinkAnchor(tok));
    });
    row.append(refs);
  }
  const actions = add("div", "");
  actions.className = "row";
  function action(title, callback) {
    const button = document.createElement("button");
    button.type = "button";
    button.textContent = title;
    button.onclick = () => {
      if (generation !== epoch || notes.get(note.source.source_id) !== note || !readable(note)) {
        refresh("Access changed. Search again.");
        return;
      }
      callback();
    };
    actions.append(button);
  }
  action("Open exact revision", () => {
    $("identity").textContent = label(note);
    $("provenance").textContent = note.provenance_id;
    renderTextWithWikilinks($("text"), note.text);
    $("opened").hidden = false;
    $("identity").focus();
  });
  action("Export revision as JSON", () => {
    const link = document.createElement("a");
    link.download = "atlas-note.json";
    link.href = URL.createObjectURL(new Blob([JSON.stringify(note)], { type: "application/json" }));
    link.click();
    setTimeout(() => URL.revokeObjectURL(link.href), 10000);
  });
  $("hits").append(row);
}

$("query").oninput = clearResults;
$("search").onsubmit = event => {
  event.preventDefault();
  clearResults();
  const noteById = new Map();
  const docs = [];
  for (const note of notes.values()) {
    if (!readable(note)) continue;
    const id = label(note);
    noteById.set(id, note);
    docs.push({
      id,
      kind: "note",
      slug: note.source.source_id,
      title: note.source.source_id,
      tags: [note.provenance_id],
      body: note.text,
      provenance_id: note.provenance_id,
    });
  }
  // Build index strictly over readable notes so IDF/avgdl never leak hidden notes.
  const index = createBm25Index(docs, { k1: 1.2, b: 0.75 });
  const hits = searchBm25(index, $("query").value);
  for (const hit of hits) displayHit(noteById.get(hit.id), hit.terms, hit.score);
  $("results").hidden = hits.length === 0;
  status(hits.length ? hits.length + (hits.length === 1 ? " result." : " results.") : "No matching notes.");
};
refresh("Create the sample notes or write your own.");

// Wire shared platform auto-hints, link previews, and ?note= deep-link handoff.
const localAtlasHints = () =>
  Array.from(notes.values()).map((n) =>
    ATLAS_NOTES_BRIDGE.toHint({
      id: n.source.source_id,
      title: label(n),
      snippet: n.text.slice(0, 80),
    }),
  );
if ($("draft")) {
  attachAutoHints($("draft"), { fetchHints: localAtlasHints, useGraphClient: true });
}
if ($("query")) {
  attachAutoHints($("query"), { fetchHints: localAtlasHints, useGraphClient: true });
}
const previewOpts = {
  onOpen(data) {
    const rawRef = String(data?.ref || "");
    const cleanId = rawRef.startsWith(ATLAS_NOTES_BRIDGE.refPrefix)
      ? rawRef.slice(ATLAS_NOTES_BRIDGE.refPrefix.length)
      : rawRef;
    const hit = notes.get(cleanId);
    if (hit && readable(hit)) {
      $("identity").textContent = label(hit);
      $("provenance").textContent = hit.provenance_id;
      renderTextWithWikilinks($("text"), hit.text);
      $("opened").hidden = false;
      $("identity").focus();
    }
  },
};
if ($("text")) attachLinkPreviews($("text"), previewOpts);
if ($("hits")) attachLinkPreviews($("hits"), previewOpts);

const initialNote = new URLSearchParams(location.search).get("note");
if (initialNote) {
  const cleanId = initialNote.startsWith(ATLAS_NOTES_BRIDGE.refPrefix)
    ? initialNote.slice(ATLAS_NOTES_BRIDGE.refPrefix.length)
    : initialNote;
  if (!notes.size && author()) {
    notes.set("note-a", record("note-a", 2, "The orchard ledger records spring grafts.", "pub-a2"));
    notes.set("note-b", record("note-b", 1, "The orchard ledger records winter pruning.", "pub-b1"));
    syncNotesToGraphCache();
  }
  const found = notes.get(cleanId);
  if (found && readable(found)) {
    $("identity").textContent = label(found);
    $("provenance").textContent = found.provenance_id;
    renderTextWithWikilinks($("text"), found.text);
    $("opened").hidden = false;
    status("Opened " + label(found) + " via deep link.");
  }
}
