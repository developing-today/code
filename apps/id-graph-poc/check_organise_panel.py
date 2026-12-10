#!/usr/bin/env python3
"""Done checks for the core app page's organising panel (#14037).

Exit 0 when every check passes. Needs `node` on PATH. The shared renderer
and the panel (d5_graph_renderer.js and d5_graph_organise.js in id-web) are
mounted on a small fake DOM over a scripted core-graph API, and the checks
read what the panel asked the API and what it showed:

- the panel follows the renderer's selection for "what links here" and
  the composed view;
- the composed view draws a readable embed in (an embedded collection
  with its members) and says nothing about one the viewer may not read;
- each control posts as the page's viewer, about the selected object;
- "start collection" never replaces an existing collection;
- a refusal is said in words and changes nothing on the page;
- export puts the selection's bundle in the box, and import posts the
  box as the viewer, then redraws;
- text from the API reaches the page only as text.

  python3 -I apps/id-graph-poc/check_organise_panel.py
"""

import json
import shutil
import subprocess
import sys
import tempfile
from pathlib import Path

REPO = Path(__file__).resolve().parents[2]
ROUTES = REPO / "pkgs/id/crates/id-web/src/default_home_routes"
RENDERER = ROUTES / "d5_graph_renderer.js"
ORGANISE = ROUTES / "d5_graph_organise.js"

FAILURES = []
HOSTILE = "<img src=x onerror=alert(1)>"

DRIVER = r"""
const R = require(process.argv[2]);
const O = require(process.argv[3]);

class El {
  constructor(tag) { this.tag = tag; this.children = []; this.listeners = {}; this._text = ""; this.value = ""; }
  appendChild(c) { this.children.push(c); return c; }
  removeChild(c) { this.children = this.children.filter((x) => x !== c); return c; }
  get firstChild() { return this.children[0] || null; }
  setAttribute() {}
  addEventListener(t, f) { (this.listeners[t] ||= []).push(f); }
  set textContent(v) { this._text = String(v); this.children = []; }
  get textContent() { return this._text + this.children.map((c) => c.textContent).join(""); }
  set innerHTML(_) { throw new Error("innerHTML used"); }
  insertAdjacentHTML() { throw new Error("insertAdjacentHTML used"); }
  getBoundingClientRect() { return { left: 0, top: 0, width: 640, height: 480 }; }
  fire(type, ev) { return Promise.all((this.listeners[type] || []).map((f) => f(Object.assign({ preventDefault() {} }, ev)))); }
  lines() { return this.children.map((c) => c.textContent); }
}
const ids = ["graph", "floor", "status", "selected", "backlinks", "collection-id", "collect",
  "new-collection", "link-verb", "link-target", "link", "organise-status", "changes-more", "changes", "composed", "export", "import", "bundle"];
const els = Object.fromEntries(ids.map((id) => [id, new El(id)]));
els["link-verb"].value = "reply";
const doc = {
  getElementById: (id) => els[id],
  createElementNS: (_ns, tag) => new El(tag),
  createElement: (tag) => new El(tag),
};

function frame(focus, extra) {
  const nodes = [
    { id: focus, label: focus, kind: "note", badges: [], more: 0, ring: 0, angle: 0, parent: null, via: null, role: "focus" },
    { id: "n-reply", label: "n-reply", kind: "note", badges: [], more: 0, ring: 1, angle: 0, parent: focus,
      via: { direction: "in", verb: "reply", link: "l1" }, role: "node" },
  ];
  if (extra) nodes.push({ id: extra, label: extra, kind: "collection", badges: [], more: 0, ring: 1, angle: 32768,
    parent: focus, via: { direction: "out", verb: "nest", link: "l2" }, role: "node" });
  const edges = [{ id: "l1", verb: "reply", source: "n-reply", target: focus, style: "solid" }];
  if (extra) edges.push({ id: "l2", verb: "nest", source: focus, target: extra, style: "solid" });
  return { focus, nodes, edges, cuts: { budget: false } };
}

// The scripted API: what each request answers, and a log of every request.
const calls = [];
const server = { collections: { "col-taken": true }, frameExtra: null };
globalThis.fetch = (url, init) => {
  const body = init && init.body ? JSON.parse(init.body) : null;
  calls.push({ url, body });
  let answer;
  if (url === "/api/d5/frame") answer = { ok: true, frame: frame(body.focus, server.frameExtra) };
  else if (url.startsWith("/api/core-graph/backlinks?")) {
    const q = new URLSearchParams(url.split("?")[1]);
    answer = q.get("id") === "n-reply"
      ? { ok: true, links: [{ id: "x", verb: "quote", source: process.argv[4] }] }
      : { ok: true, links: [{ id: "l1", verb: "reply", source: "n-reply" }] };
  } else if (url.startsWith("/api/core-graph/compose?")) {
    const id = new URLSearchParams(url.split("?")[1]).get("id");
    answer = id === "n-reply"
      ? { ok: true, kind: "object", id, title: "A reply", body: "Reply words.", version: "v1", embeds: [
          { link_id: "e1", status: "shown", kind: "live", id: "n-quoted", title: "Quoted", body: process.argv[4] },
          { link_id: "e2", status: "unavailable" },
          { link_id: "e3", status: "shown", kind: "live", id: "col-thread", collection: true,
            members: [{ id: "m-chat", title: "Chat message", body: "Me too." }] },
          { link_id: "e4", status: "shown", kind: "live", id: "col-empty", collection: true, members: [] }] }
      : id === "n-focus"
        ? { ok: true, kind: "object", id, title: "Focus", body: "Focus words.", version: "v1", embeds: [] }
        : { ok: false, status: "unavailable" };
  } else if (url.startsWith("/api/core-graph/changes?")) {
    const since = Number(new URLSearchParams(url.split("?")[1]).get("since"));
    answer = since === 0
      ? { ok: true, changes: [{ seq: 1, id: "n-focus", what: "created" }], next: 1, truncated: false }
      : { ok: true, changes: [], next: since, truncated: false };
  } else if (url === "/api/core-graph/collection/add") {
    answer = body.id === "col-bob" ? { ok: false, error: "write_forbidden" } : { ok: true, id: body.id, members: [body.member_id] };
    if (answer.ok) server.frameExtra = body.id;
  } else if (url === "/api/core-graph/collection") {
    answer = server.collections[body.id] && body.create_only ? { ok: false, error: "id_taken" } : { ok: true, id: body.id };
  } else if (url === "/api/d5/export") {
    answer = { ok: true, bundle_b64: "QlVORExF", bundle_uri: "id://bundle/abc", object_count: 3, object_ids: [] };
  } else if (url === "/api/d5/import") {
    answer = body.bundle_b64 === "QlVORExF"
      ? { ok: true, imported: ["n-a", "n-b"], kept_existing: ["n-focus"], links_kept: [], links_not_kept: [{ id: "l9", verb: "nest" }] }
      : { ok: false, error: "invalid_base64" };
  } else if (url === "/api/core-graph/link") {
    answer = { ok: true, id: body.id, verb: body.verb };
  } else answer = { ok: false, error: "unexpected" };
  return Promise.resolve({ status: 200, json: () => Promise.resolve(answer) });
};
const settle = async () => { for (let i = 0; i < 20; i++) await new Promise((r) => setTimeout(r, 0)); };
const load = (id) => fetch("/api/d5/frame", { method: "POST", body: JSON.stringify({ focus: id }) })
  .then((r) => r.json()).then((b) => (b.ok ? b.frame : null));

(async () => {
  const data = { focus: "n-focus", viewer: "ana", width: 640, height: 480, frames: {} };
  data.frames["n-focus"] = await load("n-focus");
  const handle = R.mount(doc, data, load);
  O.mount(doc, data, handle, load);
  await settle();
  const log = [];
  const snap = (step) => log.push({
    step,
    calls: calls.splice(0),
    selected: els.selected.textContent,
    backlinks: els.backlinks.lines(),
    changes: els.changes.lines(),
    composed: els.composed.lines(),
    bundle: els.bundle.value,
    status: els["organise-status"].textContent,
    nodes: handle.state.frame.nodes.map((n) => n.id),
    selection: handle.state.selected,
  });
  snap("mount");
  handle.identify("n-reply");
  await settle(); snap("select n-reply");
  await els.collect.fire("click"); await settle(); snap("collect with no id");
  els["collection-id"].value = "  col-bob  ";
  await els.collect.fire("click"); await settle(); snap("collect into col-bob");
  els["collection-id"].value = "col-taken";
  await els["new-collection"].fire("click"); await settle(); snap("start col-taken");
  els["collection-id"].value = "col-ana";
  await els.collect.fire("click"); await settle(); snap("collect into col-ana");
  els["link-target"].value = "n-elsewhere";
  els["link-verb"].value = "quote";
  await els.link.fire("click"); await settle(); snap("link");
  await els["changes-more"].fire("click"); await settle(); snap("more changes");
  await els.export.fire("click"); await settle(); snap("export");
  els.bundle.value = "   ";
  await els.import.fire("click"); await settle(); snap("import nothing");
  els.bundle.value = "not a bundle";
  await els.import.fire("click"); await settle(); snap("import refused");
  els.bundle.value = " QlVORExF\n";
  await els.import.fire("click"); await settle(); snap("import");
  process.stdout.write(JSON.stringify(log));
})().catch((e) => { process.stderr.write(String(e.stack || e)); process.exit(1); });
"""


def expect(name, got, want):
    if got != want:
        FAILURES.append(f"{name}:\n  got  {got!r}\n  want {want!r}")


def run():
    node = shutil.which("node")
    if node is None:
        FAILURES.append("node is not on PATH; the panel cannot be checked")
        return None
    with tempfile.TemporaryDirectory() as tmp:
        driver = Path(tmp) / "driver.js"
        driver.write_text(DRIVER)
        done = subprocess.run(
            [node, str(driver), str(RENDERER), str(ORGANISE), HOSTILE],
            capture_output=True,
            text=True,
            check=False,
        )
    if done.returncode != 0:
        FAILURES.append(f"node driver failed:\n{done.stderr}")
        return None
    return {entry["step"]: entry for entry in json.loads(done.stdout)}


def urls(entry):
    return [call["url"].split("?")[0] for call in entry["calls"]]


def posted(entry, path):
    return [call["body"] for call in entry["calls"] if call["url"] == path]


def main():
    log = run()
    if log is None:
        for failure in FAILURES:
            print(failure)
        return 1

    mount = log["mount"]
    expect("mount: subject is the focus", mount["selected"], "n-focus")
    expect("mount: what links here", mount["backlinks"], ["reply from n-reply"])
    expect("mount: first changes", mount["changes"], ["#1 n-focus: created"])
    expect("mount: composed view", mount["composed"], ["Focus", "Focus words."])

    picked = log["select n-reply"]
    expect("selection: subject follows", picked["selected"], "n-reply")
    expect(
        "selection: asks about the selection",
        urls(picked),
        ["/api/core-graph/backlinks", "/api/core-graph/compose"],
    )
    expect(
        "selection: composed with embeds, the unreadable one bare",
        picked["composed"],
        [
            "A reply",
            "Reply words.",
            f"[live] Quoted: {HOSTILE}",
            "[embed not available to you]",
            "[live] collection col-thread",
            "  Chat message: Me too.",
            "[live] collection col-empty",
            "  Nothing in it that you can read.",
        ],
    )
    expect(
        "selection: hostile source stays text",
        picked["backlinks"],
        [f"quote from {HOSTILE}"],
    )

    empty = log["collect with no id"]
    expect("empty id: nothing posted", empty["calls"], [])
    expect("empty id: said in words", empty["status"], "Fill in the id first.")

    refused = log["collect into col-bob"]
    expect(
        "refused add: posts as the viewer, about the selection, id trimmed",
        posted(refused, "/api/core-graph/collection/add"),
        [{"id": "col-bob", "member_id": "n-reply", "actor": "ana"}],
    )
    expect("refused add: said in words", refused["status"], "You can't change that.")
    expect(
        "refused add: page not redrawn",
        urls(refused),
        ["/api/core-graph/collection/add"],
    )

    taken = log["start col-taken"]
    expect(
        "start: create-only, owned by the viewer",
        posted(taken, "/api/core-graph/collection"),
        [
            {
                "id": "col-taken",
                "owner": "ana",
                "members": ["n-reply"],
                "actor": "ana",
                "create_only": True,
            }
        ],
    )
    expect("start on a taken id: refused", taken["status"], "That id is already taken.")

    added = log["collect into col-ana"]
    expect("add: said", added["status"], "Added n-reply to col-ana.")
    expect(
        "add: redraws from a fresh frame, then discovery",
        urls(added),
        [
            "/api/core-graph/collection/add",
            "/api/d5/frame",
            "/api/core-graph/backlinks",
            "/api/core-graph/compose",
            "/api/core-graph/changes",
        ],
    )
    expect("add: the collection is drawn", "col-ana" in added["nodes"], True)
    expect("add: the selection is kept", added["selection"], "n-reply")

    linked = log["link"]
    link = posted(linked, "/api/core-graph/link")
    expect("link: one post", len(link), 1)
    if link:
        body = link[0]
        expect(
            "link: fields",
            {k: body[k] for k in ("verb", "source", "target", "actor")},
            {
                "verb": "quote",
                "source": "n-reply",
                "target": "n-elsewhere",
                "actor": "ana",
            },
        )
        expect("link: fresh id", body["id"].startswith("link:quote:"), True)
    expect("link: said", linked["status"], "Linked n-reply as quote to n-elsewhere.")

    more = log["more changes"]
    expect(
        "more changes: from the cursor, and the composed view again",
        urls(more),
        ["/api/core-graph/changes", "/api/core-graph/compose"],
    )
    expect(
        "more changes: since the last page", "since=1" in more["calls"][0]["url"], True
    )

    exported = log["export"]
    expect(
        "export: posts the viewer and the selection",
        posted(exported, "/api/d5/export"),
        [{"viewer": "ana", "focus": "n-reply"}],
    )
    expect("export: bundle in the box", exported["bundle"], "QlVORExF")
    expect(
        "export: said",
        exported["status"],
        "Bundle of 3 entries around n-reply: id://bundle/abc",
    )

    nothing = log["import nothing"]
    expect("import empty: nothing posted", nothing["calls"], [])
    expect("import empty: said", nothing["status"], "Paste a bundle first.")

    bad = log["import refused"]
    expect("import refused: said", bad["status"], "That isn't a bundle.")
    expect("import refused: not redrawn", urls(bad), ["/api/d5/import"])

    good = log["import"]
    expect(
        "import: posts the trimmed box as the viewer",
        posted(good, "/api/d5/import"),
        [{"bundle_b64": "QlVORExF", "actor": "ana"}],
    )
    expect(
        "import: said",
        good["status"],
        "Imported 2, left 1 already here as they were, 1 links not kept.",
    )
    expect(
        "import: redraws",
        urls(good),
        [
            "/api/d5/import",
            "/api/d5/frame",
            "/api/core-graph/backlinks",
            "/api/core-graph/compose",
            "/api/core-graph/changes",
        ],
    )

    for failure in FAILURES:
        print(failure)
    print("organise panel", "ok" if not FAILURES else f"{len(FAILURES)} failures")
    return 1 if FAILURES else 0


if __name__ == "__main__":
    sys.exit(main())
