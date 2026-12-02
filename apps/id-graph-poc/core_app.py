#!/usr/bin/env python3
"""The live core graph app, slice 3a of #14037: one local graph, both halves.

PoC 1 (organise.py) and PoC 2 (transclusion.py) each read their own fixture
graph. This slice puts both halves on one local graph that the app itself
writes to, and renders and carries it through the programme's designs:

- organising and discovery (the Rummager half) as D3 `nest` links into a
  collection object, plus backlinks and recent changes;
- live composition (the Cobweb half) as D2 embed links from a page object,
  where an embed shows the target's current head or nothing at all;
- display through D5's view model: every view is a D5 frame built by
  `view_reference.py`, shown as the list/tree floor or projected for the web
  by `web_reference.py`;
- carrying a subgraph through a D4 bundle written and verified by
  `bundle_reference.py`, then imported into a second local graph.

Build principle (#14037): the app calls the designs' reference code instead of
re-implementing frames, layouts or bundles, and records what the designs lack
as gaps for their owners (see README.md). Stdlib only.

  python3 -I apps/id-graph-poc/core_app.py demo        # the floor for the demo
  python3 -I apps/id-graph-poc/core_app.py html PATH   # write the web view
"""

import copy
import html
import json
import sys
from pathlib import Path

REPO = Path(__file__).resolve().parents[2]
D5_DIR = (
    REPO / "doc" / "2026-11-25T02-40-00Z_design_id-apps_d5_link-display" / "fixtures"
)
D4_DIR = REPO / "doc" / "2026-11-25T01-29-01Z_design_id-apps_d4_sneakernet-bundles"
for _dir in (D5_DIR, D4_DIR):
    if str(_dir) not in sys.path:
        sys.path.insert(0, str(_dir))

import bundle_reference as d4  # noqa: E402
import view_reference as d5  # noqa: E402
import web_reference as d5web  # noqa: E402

# The kinds the app writes itself. Objects of other kinds arrive from other
# apps (chat, forum) and are shown, never rewritten.
COLLECTION = "collection"
PAGE = "page"
# D4 entry kinds (bundle_reference.KINDS): 1 content, 2 link.
CONTENT, LINK = 1, 2
THREAD_QUERY = {"verbs": ["reply"], "radius": d5.MAX_RADIUS}


class AppError(ValueError):
    """A request the app refuses, with a stable code."""


class LocalGraph:
    """One local graph: areas, objects and links in D5's fixture shape."""

    def __init__(self, areas=None):
        self.data = {"areas": dict(areas or {}), "objects": [], "links": []}

    # -------------------------------------------------------------- storage
    def _ids(self):
        return {o["object_id"] for o in self.data["objects"] + self.data["links"]}

    def get(self, object_id):
        for item in self.data["objects"] + self.data["links"]:
            if item["object_id"] == object_id:
                return item
        raise AppError("unknown_object")

    def save(self, path):
        Path(path).write_text(
            json.dumps(self.data, indent=2, sort_keys=True) + "\n", encoding="utf-8"
        )

    @classmethod
    def load(cls, path):
        graph = cls()
        graph.data = json.loads(Path(path).read_text(encoding="utf-8"))
        return graph

    def view_graph(self):
        """The D5 reference's read-only graph over a copy of this one."""
        return d5.Graph(copy.deepcopy(self.data))

    # --------------------------------------------------------------- writes
    def create(self, object_id, kind, author, area, at, title=None, body=None):
        if object_id in self._ids():
            raise AppError("duplicate_id")
        if area not in self.data["areas"]:
            raise AppError("unknown_area")
        obj = {
            "object_id": object_id,
            "kind": kind,
            "author": author,
            "area": area,
            "created_claim": at,
        }
        if title is not None:
            obj["title"] = title
        if body is not None:
            obj["body"] = body
        self.data["objects"].append(obj)
        return object_id

    def link(self, object_id, verb, source, target, author, at, embed=None):
        if verb not in d5.KNOWN_VERBS:
            # The app writes only registered verbs; readers skip unknown ones.
            raise AppError("unknown_verb")
        if object_id in self._ids():
            raise AppError("duplicate_id")
        ids = self._ids()
        if source not in ids or target not in ids:
            raise AppError("unknown_object")
        link = {
            "object_id": object_id,
            "verb": verb,
            "source": source,
            "target": target,
            "author": author,
            # A link lives where its source does, so it is no more visible
            # than the object that speaks.
            "area": self.get(source)["area"],
            "created_claim": at,
        }
        if embed is not None:
            link["embed"] = embed
        self.data["links"].append(link)
        return object_id

    def reply(self, object_id, kind, author, area, at, to, title):
        self.create(object_id, kind, author, area, at, title=title)
        self.link(f"l-{object_id}-reply", "reply", object_id, to, author, at)
        return object_id

    def edit(self, old, new_id, at, title):
        """Supersede `old` with a new version by the same author (D3 §5)."""
        prev = self.get(old)
        self.create(new_id, prev["kind"], prev["author"], prev["area"], at, title=title)
        self.link(f"l-{new_id}-supersede", "supersede", new_id, old, prev["author"], at)
        return new_id

    # ------------------------------------------------- organising (Rummager)
    def collect(self, collection_id, curator, area, at, title, members):
        """A collection is an object; membership is a `nest` link by the curator."""
        self.create(collection_id, COLLECTION, curator, area, at, title=title)
        for member in members:
            self.nest(collection_id, member, curator, at)
        return collection_id

    def nest(self, collection_id, member, curator, at):
        if self.get(collection_id)["kind"] != COLLECTION:
            raise AppError("not_a_collection")
        return self.link(
            f"l-{collection_id}-has-{member}",
            "nest",
            member,
            collection_id,
            curator,
            at,
        )

    def backlinks(self, viewer, object_id):
        """What links here, as the viewer may see it: (verb, source) pairs."""
        graph = self.view_graph()
        view = d5.View(graph, viewer)
        if object_id not in view.node_of:
            raise AppError("unavailable")
        node = view.node_of[object_id]
        return sorted(
            (edge["verb"], edge["source_node"])
            for edge in view.edges
            if edge["target_node"] == node
        )

    def recent(self, viewer, count):
        """Recently claimed objects the viewer can read (claims, not facts)."""
        graph = self.view_graph()
        readable = [
            o for o in self.data["objects"] if graph.readable(viewer, o["object_id"])
        ]
        readable.sort(key=lambda o: (o["created_claim"], o["object_id"]), reverse=True)
        return [o["object_id"] for o in readable[:count]]

    # ----------------------------------------------- composition (Cobweb)
    def compose(self, page_id, author, area, at, title, embeds):
        """A page object whose content is live D2 embeds of other objects."""
        self.create(page_id, PAGE, author, area, at, title=title)
        for index, target in enumerate(embeds):
            self.link(
                f"l-{page_id}-embed-{index}",
                "embed",
                page_id,
                target,
                author,
                at,
                embed={"mode": "live", "scope": "object"},
            )
        return page_id

    def render_page(self, viewer, page_id):
        """The composed page as this viewer sees it right now.

        Each embed shows the target's current head (D2 live mode) and the
        target's reply thread as a D5 frame. An embed the viewer may not read
        says only that it is unavailable: no target, kind or count (D2 §5).
        """
        graph = self.view_graph()
        if not graph.readable(viewer, page_id):
            raise AppError("unavailable")
        view = d5.View(graph, viewer)
        page = self.get(page_id)
        embeds = sorted(
            (
                link
                for link in self.data["links"]
                if link["verb"] == "embed" and link["source"] == page_id
            ),
            key=lambda link: (link["created_claim"], link["object_id"]),
        )
        sections = []
        for link in embeds:
            target = link["target"]
            if target not in view.node_of:
                sections.append({"link": link["object_id"], "state": "unavailable"})
                continue
            node = view.node_of[target]
            shown = view.shown(node)
            frame = d5.build_frame(graph, viewer, dict(THREAD_QUERY, focus=target))
            sections.append(
                {
                    "link": link["object_id"],
                    "state": "shown",
                    "object": shown,
                    "title": graph.objects[shown].get("title"),
                    "badges": view.badges(node),
                    "thread": d5.tree_lines(frame),
                }
            )
        return {"page": page_id, "title": page.get("title"), "sections": sections}

    # ------------------------------------------------------------- display
    def frame(self, viewer, query):
        return d5.build_frame(self.view_graph(), viewer, query)

    # ------------------------------------------------------ carrying (D4)
    def export_bundle(self, viewer, focus, creator, seed, created_at):
        """A D4 bundle of what the viewer sees around `focus`.

        The subgraph is every object behind the frame's nodes (each whole
        readable supersede chain) and every link behind its edges, plus the
        supersede links that join the chains. Nothing the viewer cannot read
        is carried, because the frame never names it.
        """
        graph = self.view_graph()
        view = d5.View(graph, viewer)
        frame = d5.build_frame(graph, viewer, {"focus": focus, "radius": d5.MAX_RADIUS})
        carried = set()
        for node in frame["nodes"]:
            carried.update(view.chains[node["id"]])
        for edge in frame["edges"]:
            carried.add(edge["id"].split("/")[0])
        for link in self.data["links"]:
            if (
                link["verb"] == "supersede"
                and link["source"] in carried
                and link["target"] in carried
                and graph.readable(viewer, link["object_id"])
            ):
                carried.add(link["object_id"])
        objects, kinds = {}, {}
        for object_id in carried:
            item = self.get(object_id)
            raw = json.dumps(item, sort_keys=True, separators=(",", ":")).encode()
            digest = d4.blake3_256(raw)
            objects[digest] = raw
            kinds[digest] = LINK if "verb" in item else CONTENT
        manifest = d4.Manifest(
            creator_identity=creator,
            signing_key=d4.ed25519_public(seed),
            created_at=created_at,
            entries=[d4.Entry(d, len(b), kinds[d]) for d, b in sorted(objects.items())],
        )
        return d4.write_bundle(manifest, seed, objects)

    def import_bundle(self, blob):
        """Verify a bundle with D4's reader, then add what this graph lacks.

        Returns the ids added. An object whose area this graph does not know
        is refused: area membership is not carried in a v1 bundle (README).
        """
        report = d4.read_a(blob)
        mlen = int.from_bytes(blob[10:14], "big")
        pos = 14 + mlen + 65
        items = []
        for _kind, _digest, size in report.objects:
            items.append(json.loads(blob[pos : pos + size]))
            pos += size
        known = self._ids()
        added = []
        # Objects before links, so every link's ends exist when it is added.
        for item in sorted(items, key=lambda i: ("verb" in i, i["object_id"])):
            if item["object_id"] in known:
                continue
            if item["area"] not in self.data["areas"]:
                raise AppError("unknown_area")
            key = "links" if "verb" in item else "objects"
            self.data[key].append(item)
            added.append(item["object_id"])
        return added


def web_page(app, viewer, focus, page_id, width=640, height=480):
    """A static web view: the D5 frame projected as SVG beside its floor.

    Node positions come from D5's web projection; the list/tree floor is the
    accessible view and the keyboard order. Labels are escaped.
    """
    frame = app.frame(viewer, dict(THREAD_QUERY, focus=focus))
    points = d5web.project(frame, width, height)
    parts = [f'<svg viewBox="0 0 {width} {height}" role="img" aria-label="thread">']
    for edge in frame["edges"]:
        (ax, ay), (bx, by) = points[edge["source"]], points[edge["target"]]
        parts.append(
            f'<line x1="{ax:.1f}" y1="{ay:.1f}" x2="{bx:.1f}" y2="{by:.1f}" '
            f'class="{edge["style"]}"/>'
        )
    for node in frame["nodes"]:
        x, y = points[node["id"]]
        parts.append(
            f'<g class="{node["role"]}"><circle cx="{x:.1f}" cy="{y:.1f}" r="6"/>'
            f'<text x="{x + 8:.1f}" y="{y + 4:.1f}">'
            f"{html.escape(node['label'])}</text></g>"
        )
    parts.append("</svg>")
    page = app.render_page(viewer, page_id)
    floor = "\n".join(html.escape(line) for line in d5.tree_lines(frame))
    sections = "".join(
        f"<section><h2>{html.escape(s.get('title') or 'unavailable')}</h2></section>"
        for s in page["sections"]
    )
    return (
        '<!DOCTYPE html>\n<html><head><meta charset="utf-8">'
        f"<title>{html.escape(page['title'] or page_id)}</title></head><body>"
        f"<h1>{html.escape(page['title'] or page_id)}</h1>{sections}"
        f"{''.join(parts)}<pre>{floor}</pre></body></html>\n"
    )


def demo_graph():
    """The Zettelkasten/reply-thread case from D5's first use cases (#14037)."""
    app = LocalGraph(
        {
            "notes": "public",
            "chat": "public",
            "forum": "public",
            "pages": "public",
            "dee-private": ["dee"],
        }
    )
    app.create(
        "n-retrieval",
        "note",
        "ana",
        "notes",
        "2026-12-01T09:00:00Z",
        title="Retrieval practice beats rereading",
    )
    app.reply(
        "m-bo",
        "chat-message",
        "bo",
        "chat",
        "2026-12-01T09:10:00Z",
        to="n-retrieval",
        title="Flashcards did this for my Spanish",
    )
    app.reply(
        "p-cy",
        "forum-post",
        "cy",
        "forum",
        "2026-12-01T09:20:00Z",
        to="n-retrieval",
        title="Re: retrieval practice, the 2006 study",
    )
    app.reply(
        "n-ana-2",
        "note",
        "ana",
        "notes",
        "2026-12-01T09:30:00Z",
        to="m-bo",
        title="Re: flashcards, spaced or massed?",
    )
    app.reply(
        "n-dee",
        "note",
        "dee",
        "dee-private",
        "2026-12-01T09:40:00Z",
        to="n-retrieval",
        title="Private: try this on the exam deck",
    )
    app.collect(
        "c-study",
        "ed",
        "pages",
        "2026-12-01T10:00:00Z",
        "Study methods",
        members=["n-retrieval", "p-cy"],
    )
    app.compose(
        "pg-study",
        "ed",
        "pages",
        "2026-12-01T10:05:00Z",
        "How we study",
        embeds=["n-retrieval"],
    )
    return app


def main(argv):
    app = demo_graph()
    if argv[1:2] == ["demo"]:
        for line in d5.tree_lines(
            app.frame("ana", dict(THREAD_QUERY, focus="n-retrieval"))
        ):
            print(line)
        return 0
    if argv[1:2] == ["html"] and len(argv) == 3:
        Path(argv[2]).write_text(
            web_page(app, "ana", "n-retrieval", "pg-study"), encoding="utf-8"
        )
        return 0
    print("\n".join(__doc__.strip().splitlines()[-2:]), file=sys.stderr)
    return 2


if __name__ == "__main__":
    sys.exit(main(sys.argv))
