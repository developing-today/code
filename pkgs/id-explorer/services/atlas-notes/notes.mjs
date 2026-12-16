// Browser-local equivalent of the synthetic-reader scenario in
// pkgs/id/apps/atlas-notes. Demo readers are a UI model, never ID credentials.
const $ = id => document.getElementById(id);
const notes = new Map();
let grant, epoch = 0;
const author = () => $("reader").value === "reader-a";
const readable = note => !!note && (author() || note === grant);
const label = note => note.source.source_id + "@" + note.source.revision_id;
const status = message => { $("status").textContent = message; };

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
  for (const id of ["identity", "provenance", "text"]) $(id).textContent = "";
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

function displayHit(note, terms) {
  const row = document.createElement("article");
  const generation = epoch;
  function add(tag, text) {
    const el = document.createElement(tag);
    el.textContent = text;
    row.append(el);
    return el;
  }
  add("strong", label(note));
  add("small", "Matched " + terms.join(", ") + " · " + note.provenance_id);
  const other = notes.get("note-b");
  if (note.provenance_id === "pub-a2" && other?.provenance_id === "pub-b1" && readable(other)) {
    add("small", "Linked revision · " + label(other));
  }
  const actions = add("div", "");
  actions.className = "row";
  function action(title, callback) {
    const button = document.createElement("button");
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
    $("text").textContent = note.text;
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

const words = text => new Set(text.normalize("NFC").toLowerCase().match(/[\p{L}\p{M}\p{N}]+/gu) ?? []);
$("query").oninput = clearResults;
$("search").onsubmit = event => {
  event.preventDefault();
  clearResults();
  const query = words($("query").value);
  const hits = [];
  for (const note of notes.values()) {
    if (!readable(note)) continue;
    const tokens = words(note.text);
    const terms = [...query].filter(word => tokens.has(word));
    if (terms.length) hits.push({note, terms});
  }
  hits.sort((a,b) => b.terms.length - a.terms.length || label(a.note).localeCompare(label(b.note)));
  for (const hit of hits) displayHit(hit.note, hit.terms);
  $("results").hidden = hits.length === 0;
  status(hits.length ? hits.length + (hits.length === 1 ? " result." : " results.") : "No matching notes.");
};
refresh("Create the sample notes or write your own.");
