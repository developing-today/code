#!/usr/bin/env python3
"""Done checks for the core app slice 3a (#14037): exit 0 when all pass.

The acceptance case is D5's Zettelkasten/reply-thread case in one graph: a
note, its replies from other apps (a chat message and a forum post), and a
composed page embedding the thread, organised into a collection by someone
who wrote none of it, then carried to another graph in a D4 bundle.

  python3 -I apps/id-graph-poc/check_core_app.py
"""

import sys
import tempfile
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))

import core_app  # noqa: E402
from core_app import AppError, LocalGraph, d4, d5, demo_graph  # noqa: E402

SEED = bytes(range(32))  # a fixed test key; it signs nothing outside this check
CREATED_AT = 1796202000  # 2026-12-01T10:00:00Z

FAILURES = []


def expect(name, got, want):
    if got != want:
        FAILURES.append(f"{name}:\n  got  {got!r}\n  want {want!r}")


def thread(app, viewer, focus="n-retrieval"):
    return d5.tree_lines(app.frame(viewer, dict(core_app.THREAD_QUERY, focus=focus)))


def refused(code, fn, *args, **kwargs):
    try:
        fn(*args, **kwargs)
    except AppError as err:
        return str(err) == code
    return False


def main():
    app = demo_graph()
    graph = app.view_graph()

    # One graph holds every app's objects.
    expect(
        "kinds in one graph",
        sorted({o["kind"] for o in app.data["objects"]}),
        ["chat-message", "collection", "forum-post", "note", "page"],
    )

    # Display: the thread is a D5 frame, replies first, as the list/tree floor.
    ana_thread = [
        "Retrieval practice beats rereading [note]",
        "  <- reply: Flashcards did this for my Spanish [chat-message]",
        "    <- reply: Re: flashcards, spaced or massed? [note]",
        "  <- reply: Re: retrieval practice, the 2006 study [forum-post]",
    ]
    expect("thread as ana sees it", thread(app, "ana"), ana_thread)
    # The private reply shows to its reader and leaves no trace for others.
    expect(
        "thread as dee sees it",
        thread(app, "dee"),
        ana_thread[:-1]
        + [
            "  <- reply: Re: retrieval practice, the 2006 study [forum-post]",
            "  <- reply: Private: try this on the exam deck [note]",
        ],
    )
    for viewer in ("ana", "dee", "anon"):
        frame = app.frame(viewer, {"focus": "n-retrieval", "radius": 3})
        expect(f"frame invariants for {viewer}", d5.invariants(graph, frame), [])
        expect(
            f"no private node for {viewer}",
            viewer == "dee" or all(n["id"] != "n-dee" for n in frame["nodes"]),
            True,
        )

    # Organising: the curator ed collected objects they wrote none of.
    expect(
        "curator wrote none of the members",
        {app.get(m)["author"] for m in ("n-retrieval", "p-cy")} & {"ed"},
        set(),
    )
    expect(
        "what links here (ana)",
        app.backlinks("ana", "n-retrieval"),
        [("embed", "pg-study"), ("reply", "m-bo"), ("reply", "p-cy")],
    )
    expect(
        "collection members (anon)",
        app.backlinks("anon", "c-study"),
        [("nest", "n-retrieval"), ("nest", "p-cy")],
    )
    expect("recent (anon)", app.recent("anon", 3), ["pg-study", "c-study", "n-ana-2"])
    expect(
        "an unreadable object answers like a missing one",
        refused("unavailable", app.backlinks, "ana", "n-dee"),
        True,
    )

    # Composition: the page embeds the note live and shows its thread.
    page = app.render_page("ana", "pg-study")
    expect("page title", page["title"], "How we study")
    expect(
        "embed before edit",
        [(s["object"], s["badges"], s["thread"]) for s in page["sections"]],
        [("n-retrieval", [], ana_thread)],
    )
    # Editing the embedded note changes the page without recomposing it.
    app.edit(
        "n-retrieval",
        "n-retrieval-v2",
        "2026-12-01T11:00:00Z",
        "Retrieval practice beats rereading (Roediger and Karpicke)",
    )
    after = app.render_page("ana", "pg-study")["sections"][0]
    expect("live head after edit", after["object"], "n-retrieval-v2")
    expect("edited badge", after["badges"], ["edited"])
    expect(
        "thread follows the head",
        after["thread"][0],
        "Retrieval practice beats rereading (Roediger and Karpicke) [note] (edited)",
    )
    expect("replies kept across the edit", after["thread"][1:], ana_thread[1:])
    # A forged edit by someone else is ignored by the view, not obeyed.
    app.create(
        "n-hijack",
        "note",
        "bo",
        "notes",
        "2026-12-01T11:05:00Z",
        title="Rereading is fine actually",
    )
    app.link(
        "l-hijack",
        "supersede",
        "n-hijack",
        "n-retrieval-v2",
        "bo",
        "2026-12-01T11:05:00Z",
    )
    expect(
        "wrong-author supersede ignored",
        app.render_page("ana", "pg-study")["sections"][0]["object"],
        "n-retrieval-v2",
    )
    # An embed of something the viewer cannot read leaks nothing.
    app.compose(
        "pg-dee", "dee", "pages", "2026-12-01T11:10:00Z", "Exam prep", ["n-dee"]
    )
    expect(
        "unreadable embed",
        app.render_page("ana", "pg-dee")["sections"],
        [{"link": "l-pg-dee-embed-0", "state": "unavailable"}],
    )
    expect(
        "readable embed for its owner",
        app.render_page("dee", "pg-dee")["sections"][0]["object"],
        "n-dee",
    )

    # Writes the app refuses.
    expect(
        "unknown verb",
        refused("unknown_verb", app.link, "x", "cites", "m-bo", "p-cy", "ana", "t"),
        True,
    )
    expect(
        "duplicate id",
        refused("duplicate_id", app.create, "m-bo", "note", "ana", "notes", "t"),
        True,
    )
    expect(
        "nest into a non-collection",
        refused("not_a_collection", app.nest, "p-cy", "m-bo", "ed", "t"),
        True,
    )

    # Storage: the local graph round-trips through its file.
    with tempfile.TemporaryDirectory() as tmp:
        path = Path(tmp) / "graph.json"
        app.save(path)
        expect("save/load", LocalGraph.load(path).data, app.data)

    # Carrying: export what ana sees around the note, import it elsewhere.
    blob = app.export_bundle("ana", "n-retrieval", "idp:example/ana", SEED, CREATED_AT)
    report = d4.read_a(blob)
    expect("bundle creator", report.creator_identity, "idp:example/ana")
    expect("bundle verifies with reader B", d4.read_b(blob)[0], report.bundle_id)
    receiver = LocalGraph(
        {"notes": "public", "chat": "public", "forum": "public", "pages": "public"}
    )
    added = receiver.import_bundle(blob)
    expect("private reply not carried", "n-dee" in added, False)
    expect("forged edit not carried", "n-hijack" in added, False)
    expect(
        "imported thread matches the source",
        thread(receiver, "anon", "n-retrieval"),
        thread(app, "anon", "n-retrieval"),
    )
    expect("import is idempotent", receiver.import_bundle(blob), [])
    expect(
        "an area the receiver lacks is refused",
        refused("unknown_area", LocalGraph({"notes": "public"}).import_bundle, blob),
        True,
    )
    tampered = blob[:-2] + bytes([blob[-2] ^ 1]) + blob[-1:]
    try:
        receiver.import_bundle(tampered)
        expect("tampered bundle refused", "accepted", "digest_mismatch")
    except d4.BundleError as err:
        expect("tampered bundle refused", str(err), "digest_mismatch")

    # Web view: escaped, with the floor as its accessible text.
    page_html = core_app.web_page(app, "ana", "n-retrieval", "pg-study")
    expect("web view has the svg", "<svg" in page_html, True)
    expect("web view has the floor", "&lt;- reply: Flashcards" in page_html, True)
    expect("web view leaks no private title", "exam deck" in page_html, False)

    for failure in FAILURES:
        print("FAIL", failure)
    if FAILURES:
        return 1
    print("core app slice 3a: all checks pass")
    return 0


if __name__ == "__main__":
    sys.exit(main())
