#!/usr/bin/env python3
"""Done checks for the core app's interactive web page, slice 3c of #14037.

Exit 0 when every check passes. Needs `node` on PATH: the shared renderer
(d5_graph_renderer.js in id-web) is run under Node and held to D5's Python
references
(web_reference.py for projection, hit test and keyboard order;
view_reference.py for the list/tree floor), then mounted on a small fake
DOM to check that the gestures reach D5's intents.

  python3 -I apps/id-graph-poc/check_web_app.py
"""

import json
import math
import random
import re
import shutil
import subprocess
import sys
import tempfile
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))

import core_app  # noqa: E402
import terminal  # noqa: E402
import web_app  # noqa: E402
from core_app import d5, d5web  # noqa: E402

FAILURES = []
VIEWER, FOCUS = "ana", "n-retrieval"
HOSTILE = "</script><img src=x onerror=alert(1)>\x1b[2J‮ & more"

DRIVER = r"""
const fs = require("fs");
const R = require(process.argv[2]);
const input = JSON.parse(fs.readFileSync(process.argv[3], "utf8"));

const vectors = input.vectors.map((v) => {
  const points = R.project(v.frame, v.width, v.height, v.zoom, v.pan);
  return {
    points,
    hits: v.samples.map(([x, y]) => R.hit(v.frame, points, x, y, v.zoom)),
    order: R.keyboardOrder(v.frame),
    lines: R.treeLines(v.frame),
  };
});

// A fake DOM just big enough for mount(); markup setters throw.
class El {
  constructor(tag) {
    this.tag = tag;
    this.children = [];
    this.attrs = {};
    this.listeners = {};
    this._text = "";
  }
  appendChild(c) { this.children.push(c); c.parentNode = this; return c; }
  removeChild(c) { this.children = this.children.filter((x) => x !== c); return c; }
  get firstChild() { return this.children[0] || null; }
  setAttribute(k, v) { this.attrs[k] = String(v); }
  addEventListener(t, f) { (this.listeners[t] ||= []).push(f); }
  set textContent(v) { this._text = String(v); this.children = []; }
  get textContent() { return this._text + this.children.map((c) => c.textContent).join(""); }
  set innerHTML(_) { throw new Error("innerHTML used"); }
  set outerHTML(_) { throw new Error("outerHTML used"); }
  insertAdjacentHTML() { throw new Error("insertAdjacentHTML used"); }
  getBoundingClientRect() { return { left: 0, top: 0, width: this.w, height: this.h }; }
  fire(type, ev) { for (const f of this.listeners[type] || []) f(Object.assign({ preventDefault() {} }, ev)); }
}
const els = { graph: new El("svg"), floor: new El("pre"), status: new El("p") };
els.graph.w = input.page.width; els.graph.h = input.page.height;
const doc = {
  getElementById: (id) => els[id],
  createElementNS: (_ns, tag) => new El(tag),
  createElement: (tag) => new El(tag),
  write() { throw new Error("document.write used"); },
};
const app = R.mount(doc, input.page);
const log = [];
const snap = (step) => log.push({
  step,
  focus: app.state.focus,
  selected: app.state.selected,
  status: els.status.textContent,
  floor: els.floor.textContent,
  labels: els.graph.children.filter((c) => c.tag === "g").map((g) => g.children[1].textContent),
});
snap("mount");
for (const step of input.steps) {
  if (step[0] === "key") els.graph.fire("keydown", { key: step[1] });
  else {
    const p = app.state.points[step[1]];
    els.graph.fire(step[0], { clientX: p[0], clientY: p[1] });
  }
  snap(step.join(" "));
}
process.stdout.write(JSON.stringify({ vectors, log }));
"""


def expect(name, got, want):
    if got != want:
        FAILURES.append(f"{name}:\n  got  {got!r}\n  want {want!r}")


def near_threshold(frame, points, x, y, zoom):
    """True when a sample sits within rounding of a hit boundary."""
    radius = d5web.NODE_RADIUS * max(zoom, 1.0)
    for node in frame["nodes"]:
        px, py = points[node["id"]]
        if abs(math.hypot(x - px, y - py) - radius) < 1e-6:
            return True
    for edge in frame["edges"]:
        (ax, ay), (bx, by) = points[edge["source"]], points[edge["target"]]
        length = math.hypot(bx - ax, by - ay)
        if length == 0:
            continue
        t = max(
            0.0, min(1.0, ((x - ax) * (bx - ax) + (y - ay) * (by - ay)) / length**2)
        )
        d = math.hypot(x - (ax + t * (bx - ax)), y - (ay + t * (by - ay)))
        if abs(d - d5web.EDGE_SLOP) < 1e-6:
            return True
    return False


def vector(frame, width, height, zoom, pan, rand):
    points = d5web.project(frame, width, height, zoom, tuple(pan))
    samples = [list(p) for p in points.values()]
    for edge in frame["edges"]:
        (ax, ay), (bx, by) = points[edge["source"]], points[edge["target"]]
        samples.append([(ax + bx) / 2, (ay + by) / 2])
    samples += [[rand.uniform(0, width), rand.uniform(0, height)] for _ in range(60)]
    return {
        "frame": frame,
        "width": width,
        "height": height,
        "zoom": zoom,
        "pan": pan,
        "samples": samples,
    }


def build_vectors():
    rand = random.Random(14037)
    app = core_app.demo_graph()
    frames = list(web_app.reachable_frames(app, VIEWER, FOCUS).values())
    big = d5web.synthetic(400, 4)
    frames.append(
        d5.build_frame(
            big, "a", {"focus": "s-0", "verbs": ["reply"], "radius": d5.MAX_RADIUS}
        )
    )
    frames.append(d5.build_frame(big, "a", {"focus": "s-37", "radius": 2}))
    out = []
    for frame in frames:
        for width, height, zoom, pan in (
            (640, 480, 1.0, [0.0, 0.0]),
            (390, 844, 1.7, [12.5, -30.0]),
        ):
            out.append(vector(frame, width, height, zoom, pan, rand))
    return out


def run_node(payload):
    node = shutil.which("node")
    if node is None:
        FAILURES.append("node is not on PATH; the renderer cannot be checked")
        return None
    with tempfile.TemporaryDirectory() as tmp:
        driver = Path(tmp) / "driver.js"
        data = Path(tmp) / "input.json"
        driver.write_text(DRIVER, encoding="utf-8")
        data.write_text(json.dumps(payload), encoding="utf-8")
        done = subprocess.run(
            [node, str(driver), str(web_app.RENDERER), str(data)],
            capture_output=True,
            text=True,
            timeout=120,
            check=False,
        )
    if done.returncode != 0:
        FAILURES.append(f"node driver failed:\n{done.stderr}")
        return None
    return json.loads(done.stdout)


def check_renderer_against_reference(vectors, results):
    for i, (v, got) in enumerate(zip(vectors, results)):
        frame = v["frame"]
        want_points = d5web.project(
            frame, v["width"], v["height"], v["zoom"], tuple(v["pan"])
        )
        worst = max(
            math.hypot(got["points"][k][0] - x, got["points"][k][1] - y)
            for k, (x, y) in want_points.items()
        )
        if worst > 1e-9:
            FAILURES.append(f"vector {i}: projection differs by {worst}")
        for (x, y), hit in zip(v["samples"], got["hits"]):
            want = d5web.hit(frame, want_points, x, y, v["zoom"])
            want = list(want) if want else None
            if hit != want and not near_threshold(frame, want_points, x, y, v["zoom"]):
                FAILURES.append(f"vector {i}: hit at ({x:.3f},{y:.3f}) {hit} != {want}")
        expect(f"vector {i} keyboard order", got["order"], d5web.keyboard_order(frame))
        expect(f"vector {i} floor", got["lines"], d5.tree_lines(frame))


def check_page(app):
    page = web_app.interactive_page(app, VIEWER, FOCUS, title=HOSTILE)
    script = re.search(
        r'<script id="graph-data" type="application/json">(.*?)</script>', page, re.S
    )
    if script is None:
        FAILURES.append("page has no data block")
        return
    expect("one closing tag per script", page.count("</script>"), 2)
    body = script.group(1)
    for bad in ("<", ">", "&"):
        if bad in body:
            FAILURES.append(f"data block carries a raw {bad!r}")
    data = json.loads(body)
    expect(
        "data equals page_data",
        data,
        json.loads(json.dumps(web_app.page_data(app, VIEWER, FOCUS))),
    )
    if HOSTILE in page or "<img" in page:
        FAILURES.append("hostile title reached the page unescaped")
    # Frames are the app's own, sanitised, for this viewer only.
    for focus, frame in data["frames"].items():
        want = terminal.clean(
            app.frame(VIEWER, dict(core_app.THREAD_QUERY, focus=focus))
        )
        expect(f"frame {focus}", frame, json.loads(json.dumps(want)))
    ids = {n["id"] for f in data["frames"].values() for n in f["nodes"]}
    if any("dee" in i for i in ids):
        FAILURES.append("a node only dee may read reached ana's page")


def check_cap():
    capped = web_app.page_data(core_app.demo_graph(), VIEWER, FOCUS, cap=1)
    expect("cap holds", list(capped["frames"]), [FOCUS])


def gesture_payload(app):
    """A hostile label in the thread, then a walk through every gesture."""
    app.reply(
        "m-evil",
        "chat-message",
        "bo",
        "chat",
        "2026-12-01T11:00:00Z",
        to=FOCUS,
        title=HOSTILE,
    )
    page = web_app.page_data(app, VIEWER, FOCUS)
    first = page["frames"][FOCUS]
    order = d5web.keyboard_order(first)
    other = next(i for i in order[1:] if i in page["frames"])
    steps = [
        ["key", "ArrowDown"],
        ["key", "ArrowDown"],
        ["key", "ArrowUp"],
        ["key", "Enter"],
        ["click", order[2]],
        ["dblclick", other],
        ["key", "f"],
    ]
    return page, order, other, steps


def check_gestures(page, order, other, log):
    first = page["frames"][FOCUS]
    by_id = {n["id"]: n for n in first["nodes"]}

    def describe(node):
        text = f"{node['label']} [{node['kind']}]"
        for badge in node["badges"]:
            text += f" ({badge})"
        if node["more"]:
            text += f" (+{node['more']} more)"
        return text

    expect("mount floor", log[0]["floor"], "\n".join(d5.tree_lines(first)))
    expect(
        "mount labels",
        sorted(log[0]["labels"]),
        sorted(n["label"] for n in first["nodes"]),
    )
    expect("arrow selects first in order", log[1]["selected"], order[0])
    expect("arrow moves on", log[2]["selected"], order[1])
    expect("arrow moves back", log[3]["selected"], order[0])
    expect("arrow announces", log[3]["status"], describe(by_id[order[0]]))
    expect("enter opens", log[4]["status"], "open: " + describe(by_id[order[0]]))
    expect(
        "click opens the node under the pointer",
        log[5]["status"],
        "open: " + describe(by_id[order[2]]),
    )
    expect("double click refocuses", log[6]["focus"], other)
    expect(
        "refocus floor",
        log[6]["floor"],
        "\n".join(d5.tree_lines(page["frames"][other])),
    )
    expect("f keeps the focus on the selected node", log[7]["focus"], other)
    if not any(
        HOSTILE.replace("\x1b", "�").replace("‮", "�") in s for s in log[0]["labels"]
    ):
        FAILURES.append("the hostile label was not drawn as sanitised text")


def main():
    app = core_app.demo_graph()
    check_page(app)
    check_cap()
    vectors = build_vectors()
    page, order, other, steps = gesture_payload(core_app.demo_graph())
    out = run_node({"vectors": vectors, "page": page, "steps": steps})
    if out is not None:
        check_renderer_against_reference(vectors, out["vectors"])
        check_gestures(page, order, other, out["log"])
    for failure in FAILURES:
        print("FAIL", failure)
    print(
        f"{len(vectors)} vectors, {'ok' if not FAILURES else f'{len(FAILURES)} failures'}"
    )
    return 1 if FAILURES else 0


if __name__ == "__main__":
    sys.exit(main())
