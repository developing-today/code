"""Script-free, read-only HTML presentation of an Atlas Notes reader session."""

from html import escape
from urllib.parse import parse_qsl
import secrets


def page(content):
    return (
        '<!doctype html><html lang="en"><meta charset="utf-8">'
        '<meta name="viewport" content="width=device-width,initial-scale=1">'
        '<title>Find a note · ID</title><main><h1>Find a note</h1>' + content + '</main></html>'
    ).encode()


def form(action, fields, controls):
    inputs = "".join(
        f'<input type="hidden" name="{escape(key)}" value="{escape(value)}">'
        for key, value in fields.items()
    )
    return f'<form method="post" action="{escape(action)}">{inputs}{controls}</form>'


def choose(route, nonce):
    return page(form(route, {"action": "session", "nonce": nonce},
                     '<label>Local reader <select name="account"><option value="reader-a">Reader A</option>'
                     '<option value="reader-b">Reader B</option></select></label> <button>Continue</button>'))


def search_again(route):
    return f'<p><a href="{escape(route)}">Choose a reader and search again</a></p>'


def search_form(route, nonce, session):
    return form(route, {"action": "search", "nonce": nonce, "session": session},
                '<label>Words from the note <input name="query" required maxlength="256"></label> '
                '<button>Search</button>') + f'<p><a href="{escape(route)}">Switch reader</a></p>'


def revision(source):
    return escape(source["source_id"]) + " · " + escape(source["revision_id"])


def ranked(result, route, nonce, session):
    response = result["response"]
    if response["status"]["kind"] == "unavailable":
        return "<p>Search unavailable: " + escape(response["status"]["reason"]) + "</p>"
    if response["status"]["kind"] != "ready":
        raise ValueError("unrecognized search status")
    if not response["hits"]:
        return "<p>No matching notes.</p>"
    items = []
    for index, hit in enumerate(response["hits"]):
        detail = (f'<h3>{revision(hit["source"])}</h3><p>Matched terms: '
                  + escape(", ".join(hit["matched_terms"])) + "</p><p>Provenance: "
                  + escape(hit["provenance_id"]) + "</p>")
        if hit["permitted_links"]:
            links = "".join(
                f'<li>{revision(edge["target"])} · {escape(edge["edge_id"])} · {escape(edge["provenance_id"])}</li>'
                for edge in hit["permitted_links"]
            )
            detail += "<h4>Permitted one-hop links</h4><ul>" + links + "</ul>"
        fields = {"action": "open", "nonce": nonce, "session": session, "token": result["token"], "index": str(index)}
        items.append("<li>" + detail + form(route, fields, "<button>Open exact revision</button>") + "</li>")
    return "<h2>Ranked results</h2><ol>" + "".join(items) + "</ol>"


def submit(raw, route, nonce, notebook):
    pairs = parse_qsl(raw.decode("ascii"), keep_blank_values=True, strict_parsing=True,
                      max_num_fields=5, encoding="utf-8", errors="strict")
    data = dict(pairs)
    if len(pairs) != len(data):
        raise ValueError("duplicate form field")
    presented = data.pop("nonce", "")
    if not presented.isascii() or not secrets.compare_digest(nonce, presented):
        return 403, page("<p>Form expired. Open the app again.</p>")
    action = data.pop("action", None)
    if action == "session" and set(data) == {"account"} and data["account"] in {"reader-a", "reader-b"}:
        session = notebook.create_session(data["account"])
        return 200, page(search_form(route, nonce, session))
    session = data.pop("session", "")
    if not session:
        raise ValueError("missing reader session")
    if action == "search" and set(data) == {"query"} and 0 < len(data["query"].strip()) <= 256:
        result = notebook.search(data["query"].strip(), session)
        content = ranked(result, route, nonce, session)
    elif action == "open" and set(data) == {"index", "token"} and data["index"].isascii() and data["index"].isdecimal():
        opened = notebook.open(data["token"], int(data["index"]), session)
        content = (f'<h2>Opened revision</h2><p>{revision(opened["source"])}</p><p>Provenance: '
                   + escape(opened["provenance_id"]) + "</p><pre>" + escape(opened["text"]) + "</pre>")
    else:
        raise ValueError("invalid form")
    return 200, page(content + search_form(route, nonce, session))
