#!/usr/bin/env python3
"""Interactive terminal host for the local Atlas Notes app (Python 3.11+)."""

import argparse
import http.client
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import tomllib
import unicodedata

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import challenge as arcade


def display(text):
    """Keep note and provider text from introducing terminal control sequences."""
    if not isinstance(text, str):
        raise ValueError("expected text")
    return "".join(
        char if unicodedata.category(char) not in ("Cc", "Cf") else ascii(char)[1:-1]
        for char in text
    )


def source_label(source):
    return f"{display(source['source_id'])} @ {display(source['revision_id'])}"


def request(port, app_id, operation, payload):
    # Direct loopback, without environment proxies, credentials or redirects.
    conn = http.client.HTTPConnection("127.0.0.1", port, timeout=10)
    try:
        conn.request(
            "POST", f"/api/{app_id}/{operation}", json.dumps(payload),
            {"Content-Type": "application/json", "Accept": "application/json"},
        )
        response = conn.getresponse()
        if response.status != 200:
            raise ValueError(f"{operation} refused (HTTP {response.status}); search again")
        body = response.read()
        return body if operation == "export" else json.loads(body)
    finally:
        conn.close()


def save_export(filename, data):
    """Publish a complete private file without replacing another export."""
    path = Path(filename)
    temporary = tempfile.NamedTemporaryFile(dir=path.parent, delete=False)
    try:
        with temporary:
            temporary.write(data)
        os.link(temporary.name, path)
    finally:
        os.unlink(temporary.name)


def graph_plan(data, record):
    """Preserve the exact authorized export and attach its revision identifiers."""
    if record["format"] != "id.atlas-note.v1" or not isinstance(record["text"], str):
        raise ValueError("expected an Atlas Notes revision")
    operations = [{"op": "document", "label": "Atlas note", "format": "json",
                   "text": data.decode("utf-8")}]
    for key, value in (("source_id", record["source"]["source_id"]),
                       ("revision_id", record["source"]["revision_id"]),
                       ("provenance_id", record["provenance_id"])):
        if not isinstance(value, str) or not value:
            raise ValueError("expected an Atlas revision identifier")
        operations.append({"op": "property", "subject": "$0", "key": key, "value": value})
    return {"operations": operations}


def save_graph(data, record):
    """The operator selects the binary and collection outside the app session."""
    binary = os.environ.get("ID_GRAPH_BIN", "")
    store = os.environ.get("ID_GRAPH_STORE", "")
    if not Path(binary).is_absolute() or not Path(store).is_absolute():
        raise ValueError("set absolute ID_GRAPH_BIN and ID_GRAPH_STORE paths to enable graph export")
    proposal = json.dumps(graph_plan(data, record), ensure_ascii=False).encode("utf-8")
    try:
        result = subprocess.run([binary, "graph", "--store", store, "apply"],
                                input=proposal, capture_output=True, check=True, timeout=30)
    except (OSError, subprocess.SubprocessError) as exc:
        raise ValueError("native graph export failed, check the binary and collection") from exc
    return json.loads(result.stdout)["ids"][0]


def explain(hit):
    print(f"Source: {source_label(hit['source'])}")
    print(f"Publication: {display(hit['provenance_id'])}")
    print("Matched terms: " + ", ".join(display(term) for term in hit["matched_terms"]))
    print("Permitted one-hop links:")
    for edge in hit["permitted_links"]:
        print(f"  {source_label(edge['target'])} via {display(edge['edge_id'])}"
              f" ({display(edge['provenance_id'])})")
    if not hit["permitted_links"]:
        print("  (none)")


def show_quote(result):
    if result["kind"] == "matched":
        record = result["citation"]
        print(f"Passage: {source_label(record['source'])} [{result['start']},{result['end']})")
        print(display(result["text"]))
        print("Citation: " + json.dumps(record, separators=(",", ":")))
    else:
        print({
            "ambiguous": 'Ambiguous passage. Try cite N {"exact":"text","prefix":"before ","suffix":" after"}',
            "missing": "Passage missing. Check the exact text and context.",
            "unavailable": "Cited revision unavailable for this reader.",
        }[result["kind"]])


def terminal(port, app):
    app_id = app["id"]
    if app_id != "atlas-notes":
        raise ValueError("expected atlas-notes manifest")
    print(display(app["name"]))
    account = "reader-a"
    initial = request(port, app_id, "session", {"account": account})
    session = initial["session"]
    date_preview = None
    game = None
    last_quote = None
    last_reveal = None
    if initial.get("local_notebook"):
        print("Study Cards: after cite or resolve, use card QUESTION | review ID | confirm ID | cancel ID")
        print("cards | reveal ID | forget ID | deck NEW_FILE | copy-answer ID NEW_FILE (includes answer text)")
        print("After reveal: remember | miss · day N (advance one day) | progress NEW_FILE")
        print("Local notebook with selectable demo accounts. Use non-sensitive notes.")
        print("Publish a replacement with: publish a TEXT or publish b TEXT")
    print("ID session: Reader A")
    print("Commands: reader a|b | publish | grant | revoke | search WORDS | inspect N | open N | date N YYYY-MM-DD | save-date NEW_FILE | cancel-date | export N FILE | graph N | cite N TEXT | resolve JSON | challenge | answer TEXT | hint | next | challenge-snapshot | challenge-restore JSON | quit")
    hits = []
    token = None
    while True:
        try:
            line = input("> ").strip()
        except EOFError:
            print()
            return
        command, _, argument = line.partition(" ")
        argument = argument.strip()
        if command == "quit":
            return
        try:
            if command in ("reader", "search", "publish", "grant", "revoke", "open", "date"):
                date_preview = None
            if command in ("reader", "search", "publish", "grant", "revoke", "resolve", "cite"):
                last_quote = None
                last_reveal = None
            if command == "reader" and argument in ("a", "b"):
                account = "reader-" + argument
                session = request(port, app_id, "session", {"account": account})["session"]
                hits, token = [], None
                print(f"ID session: Reader {argument.upper()}")
            elif command in ("grant", "revoke") and not argument:
                if account != "reader-a":
                    print("Only the current Reader A ID session can change grants.")
                    continue
                result = request(port, app_id, command, {"session": session})
                if command == "grant":
                    print(
                        f"Reader B already has the {result['granted']} grant."
                        if result.get("already_active")
                        else f"Granted Reader B access to {result['granted']}."
                    )
                else:
                    print(
                        f"Revoked Reader B's {result['scope']} grant."
                        if result["revoked"]
                        else f"Reader B has no active {result['scope']} grant."
                    )
            elif command == "publish":
                fields = {"session": session}
                if initial.get("local_notebook"):
                    slot, _, text = argument.partition(" ")
                    if slot not in ("a", "b") or not text.strip():
                        print("Use publish a TEXT or publish b TEXT")
                        continue
                    fields.update(source="note-" + slot, text=text)
                elif argument:
                    print("Start the server with --notebook PATH to publish your own notes.")
                    continue
                result = request(port, app_id, "publish", fields)
                hits, token = [], None
                print("Created " + " and ".join(display(item) for item in result["published"]))
            elif command == "search" and argument:
                hits, token = [], None
                result = request(port, app_id, "search", {"query": argument, "session": session})
                response = result["response"]
                status = response["status"]
                if status["kind"] == "unavailable":
                    print(f"Unavailable: {display(status['provider'])} ({display(status['reason'])})")
                    continue
                if status["kind"] != "ready":
                    raise ValueError("unrecognized search status")
                print(f"Reader: {display(response['reader_id'])} | Policy: {response['policy_epoch']}"
                      f" | Generation: {display(response['generation'])}")
                for index, hit in enumerate(response["hits"], start=1):
                    print(f"{index}. {source_label(hit['source'])} (score {int(hit['score'])})")
                if not response["hits"]:
                    print("No matches.")
                hits, token = response["hits"], result["token"]
            elif command == "resolve" and argument:
                match = request(port, app_id, "resolve", {
                    "session": session, "citation": json.loads(argument),
                })
                last_quote = match.get("citation")
                show_quote(match)
            elif command in ("card", "review", "confirm", "cancel", "cards", "reveal", "deck",
                             "copy-answer", "forget", "remember", "miss", "day", "progress"):
                op = {"card": "preview", "copy-answer": "copy"}.get(command, command)
                fields = {"session": session, "op": op}
                if command in ("remember", "miss"):
                    if argument or not last_reveal:
                        raise ValueError("Reveal a due card first, then enter remember or miss.")
                    fields.update(op="grade", mark=command, **last_reveal)
                else:
                    last_reveal = None
                if command == "day":
                    if not argument.isascii() or not argument.isdecimal():
                        raise ValueError("Enter the next study day.")
                    fields.update(day=int(argument))
                elif command == "card":
                    if not last_quote:
                        raise ValueError("Cite or resolve a passage first.")
                    fields.update(citation=last_quote, question=argument)
                elif command == "copy-answer":
                    key, _, filename = argument.partition(" ")
                    fields.update(id=key)
                elif command in ("deck", "progress"):
                    filename = argument
                elif command not in ("cards", "remember", "miss"):
                    fields.update(id=argument)
                if command in ("deck", "copy-answer", "progress") and not filename.strip():
                    raise ValueError("Choose a new filename.")
                result = request(port, app_id, "study", fields)
                kind = result.get("kind")
                last_reveal = None
                if kind == "preview":
                    print(f"Review Study Cards · {source_label(result['source'])} · {result['expires_in']} seconds left")
                    print(display(result["question"]))
                    print("Selection: " + json.dumps(result["selector"], ensure_ascii=True))
                    print("Reference only. The question and source digests are saved. No answer text.")
                    print("Handoff ID: " + result["id"])
                elif kind == "saved":
                    print("Saved card: " + result["id"])
                elif kind == "revealed":
                    print("Answer: " + display(result["text"]))
                    if "attempt" in result:
                        last_reveal = {"id": argument, "attempt": result["attempt"]}
                        print("Grade within five minutes: remember or miss")
                    else:
                        print("No grade due.")
                elif kind == "graded":
                    print(f"Grade saved. Box {result['box']}, due day {result['due_day']}.")
                elif kind == "cards":
                    print("Study Cards:", len(result["cards"]), "· Day", result["day"])
                    for card in result["cards"]:
                        grade = card["review"]
                        print(card["id"], display(card["front"]),
                              f"· Box {grade['box']}, due day {grade['due_day']}")
                elif command == "day":
                    print("List your cards, then enter the next consecutive day.")
                elif kind == "forgotten":
                    print("Removed reference. Exports are unchanged.")
                elif kind == "cancelled":
                    print("Cancelled.")
                elif kind == "full":
                    print("Study limit reached. Cancel a preview or remove a saved reference.")
                elif kind == "answer_in_question":
                    print("Keep the selected answer out of the question.")
                elif result.get("v") == 2 or (command == "progress" and result.get("v") == 1):
                    save_export(filename, (json.dumps(result, ensure_ascii=False) + "\n").encode())
                    print({"copy-answer": "Exported a plaintext answer.", "deck": "Exported reference deck.",
                           "progress": "Exported private progress."}[command])
                else:
                    print("Card or source unavailable.")
            elif command in ("save-date", "cancel-date"):
                if not date_preview:
                    print("Use date N YYYY-MM-DD to review one date from a search result first.")
                    continue
                if (command == "save-date") != bool(argument):
                    print("Use save-date NEW_FILE or cancel-date.")
                    continue
                result = request(port, app_id, "date", {
                    "op": "cancel" if command == "cancel-date" else "export",
                    "session": session, "id": date_preview["id"],
                })
                if command == "cancel-date":
                    print("Date preview cancelled.")
                else:
                    try:
                        save_export(argument, (json.dumps(result) + "\n").encode())
                    except OSError as exc:
                        print(f"Cannot save date. Try another filename. {display(str(exc))}")
                        continue
                    print("Date exported. Open the selection file in Meeting Planner before expiry.")
                date_preview = None
            elif command in ("inspect", "open", "export", "graph", "cite", "date"):
                if command in ("cite", "date"):
                    argument, _, passage = argument.partition(" ")
                if command == "export":
                    argument, _, filename = argument.partition(" ")
                    if not filename.strip():
                        print("Choose a result number and a new filename.")
                        continue
                if not argument.isascii() or not argument.isdecimal():
                    print("Choose a numbered result from the latest search.")
                    continue
                index = int(argument) - 1
                if not 0 <= index < len(hits):
                    print("Choose a numbered result from the latest search.")
                    continue
                hit = hits[index]
                if command == "date":
                    date_preview = request(port, app_id, "date", {
                        "op": "preview", "session": session, "token": token, "index": index, "date": passage,
                    })
                    print(f"Meeting Planner · {display(date_preview['date'])} · expires {display(date_preview['expires_at'])}")
                    print("Only the date is copied. Revoking access cannot recall exported copies.")
                    print("Use save-date NEW_FILE or cancel-date.")
                    continue
                if command == "cite":
                    selector = json.loads(passage) if passage.startswith("{") else {"exact": passage}
                    if not isinstance(selector, dict):
                        raise ValueError("expected a quote or selector object")
                    selector.setdefault("type", "TextQuoteSelector")
                    match = request(port, app_id, "cite", {
                        "session": session, "token": token, "index": index, "selector": selector,
                    })
                    last_quote = match.get("citation")
                    show_quote(match)
                    continue
                if command == "inspect":
                    explain(hit)
                    continue
                if command in ("export", "graph"):
                    data = request(port, app_id, "export", {"token": token, "index": index, "session": session})
                    record = json.loads(data)
                    if record["source"] != hit["source"] or record["provenance_id"] != hit["provenance_id"]:
                        raise ValueError("export differs from selected revision")
                    if command == "graph":
                        print(f"Saved graph ID {display(save_graph(data, record))}")
                        continue
                    try:
                        save_export(filename, data)
                    except OSError as exc:
                        print(f"Could not save export: {display(str(exc))}")
                        continue
                    print(f"Exported: {source_label(record['source'])} to {display(filename)}")
                    continue
                opened = request(port, app_id, "open", {"token": token, "index": index, "session": session})
                if opened["source"] != hit["source"] or opened["provenance_id"] != hit["provenance_id"]:
                    raise ValueError("opened revision differs from the selected result")
                print(f"Opened: {source_label(opened['source'])}")
                for paragraph in opened["text"].split("\n"):
                    print(display(paragraph))
            elif command in ("challenge", "answer", "hint", "next",
                             "challenge-snapshot", "challenge-restore"):
                # Local arcade mode: touches no session, grant, or note.
                if command == "challenge":
                    if game is None or game["phase"] in ("won", "lost"):
                        game = arcade.new_game()
                    print(display(arcade.prompt(game)))
                elif game is None and command != "challenge-restore":
                    print("Start with: challenge")
                elif command == "answer":
                    game, message = arcade.answer(game, argument)
                    print(display(message))
                elif command == "hint":
                    game, message = arcade.hint(game)
                    print(display(message))
                elif command == "next":
                    game, message = arcade.next_round(game)
                    print(display(message))
                elif command == "challenge-snapshot":
                    print("Challenge snapshot: " + json.dumps(arcade.snapshot(game)))
                else:
                    game = arcade.restore(json.loads(argument))
                    print(display(arcade.prompt(game)))
            else:
                print("Commands: reader a|b | publish | grant | revoke | search WORDS | inspect N | open N | date N YYYY-MM-DD | save-date NEW_FILE | cancel-date | export N FILE | graph N | cite N TEXT | resolve JSON | challenge | answer TEXT | hint | next | challenge-snapshot | challenge-restore JSON | quit")
        except (OSError, http.client.HTTPException):
            hits, token = [], None
            print("Unavailable: local Atlas Notes service. Start the service and search again.")
        except (KeyError, IndexError, ValueError, TypeError, RecursionError) as exc:
            hits, token = [], None
            print(f"Unable to use result: {display(str(exc))}")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--port", type=int, required=True, help="local ID app service port")
    args = parser.parse_args()
    if not 1 <= args.port <= 65535:
        parser.error("--port must be between 1 and 65535")
    manifest = Path(__file__).resolve().parents[1] / "app.toml"
    with manifest.open("rb") as stream:
        app = tomllib.load(stream)["app"]
    try:
        terminal(args.port, app)
    except KeyboardInterrupt:
        print()
        return 130
    return 0


if __name__ == "__main__":
    sys.exit(main())
