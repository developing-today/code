#!/usr/bin/env python3
"""Interactive web page for the core graph app, slice 3c of #14037.

The page draws the same thread the floor, the static page (slice 3a) and the
terminal (slice 3b) show, and answers D5 slice 2's gestures in the browser
with no server: the renderer (served by id-web as /apps/graph/renderer.js,
kept in pkgs/id/crates/id-web/src/default_home_routes/d5_graph_renderer.js) projects each frame, hit-tests
the pointer, walks the keyboard order and keeps the list/tree floor beside the
picture. Refocusing needs the frame for the new focus, so the page carries the
frames for the nodes the viewer can reach from the first one, up to a cap;
a node past the cap says it is not loaded instead of guessing.

Every frame is built by the app for the viewer, so a node the viewer may not
read never reaches the page. Labels are sanitised with D5 slice 4's rule, and
the embedded JSON escapes <, > and & so no label can close the script block.

  python3 -I apps/id-graph-poc/web_app.py out.html   # write the demo page
"""

import html
import json
import sys
from pathlib import Path

_HERE = Path(__file__).resolve().parent
if str(_HERE) not in sys.path:
    sys.path.insert(0, str(_HERE))

import core_app  # noqa: E402  (puts the D5 fixtures on sys.path)
import terminal  # noqa: E402

RENDERER = (
    _HERE.parents[1]
    / "pkgs/id/crates/id-web/src/default_home_routes/d5_graph_renderer.js"
)
MAX_FRAMES = 32  # refocus targets the page carries
WIDTH, HEIGHT = 640, 480


def reachable_frames(app, viewer, focus, cap=MAX_FRAMES):
    """Frames keyed by focus, breadth first from `focus`, at most `cap`."""
    frames, queue = {}, [focus]
    while queue and len(frames) < cap:
        node_id = queue.pop(0)
        if node_id in frames:
            continue
        try:
            frame = app.frame(viewer, dict(core_app.THREAD_QUERY, focus=node_id))
        except (core_app.AppError, core_app.d5.QueryError):
            continue
        frame = terminal.clean(frame)
        frames[node_id] = frame
        queue.extend(n["id"] for n in frame["nodes"] if n["id"] not in frames)
    return frames


def page_data(app, viewer, focus, width=WIDTH, height=HEIGHT, cap=MAX_FRAMES):
    """Everything the page script needs."""
    return {
        "focus": focus,
        "width": width,
        "height": height,
        "frames": reachable_frames(app, viewer, focus, cap),
    }


def script_json(data):
    """JSON that is safe inside a <script> element."""
    text = json.dumps(data, sort_keys=True, ensure_ascii=True, separators=(",", ":"))
    return text.replace("<", "\\u003c").replace(">", "\\u003e").replace("&", "\\u0026")


def interactive_page(app, viewer, focus, title="thread", cap=MAX_FRAMES):
    """A self-contained HTML page: SVG, floor, status line and the renderer."""
    data = page_data(app, viewer, focus, cap=cap)
    renderer = RENDERER.read_text(encoding="utf-8")
    if "</script" in renderer.lower():
        raise ValueError("renderer must not contain a closing script tag")
    return (
        "<!DOCTYPE html>\n"
        '<html lang="en"><head><meta charset="utf-8">'
        f"<title>{html.escape(title)}</title>"
        "<style>svg{max-width:100%;height:auto}"
        "line{stroke:#888}g.selected circle{stroke:#000;stroke-width:2}"
        "circle{fill:#36c}g.focus circle{fill:#c63}</style></head><body>"
        f"<h1>{html.escape(title)}</h1>"
        f'<svg id="graph" viewBox="0 0 {WIDTH} {HEIGHT}" tabindex="0" role="application" '
        'aria-label="thread graph: arrow keys move, Enter opens, f focuses" '
        'aria-describedby="floor"></svg>'
        '<p id="status" role="status" aria-live="polite"></p>'
        '<pre id="floor"></pre>'
        f'<script id="graph-data" type="application/json">{script_json(data)}</script>'
        f"<script>{renderer}\n"
        'IdGraphRenderer.mount(document, JSON.parse(document.getElementById("graph-data").textContent));'
        "</script></body></html>\n"
    )


def main(argv):
    if len(argv) != 2:
        print(__doc__.strip().splitlines()[-1], file=sys.stderr)
        return 2
    app = core_app.demo_graph()
    Path(argv[1]).write_text(
        interactive_page(app, "ana", "n-retrieval", title="Retrieval practice thread"),
        encoding="utf-8",
    )
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
