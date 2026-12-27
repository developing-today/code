#!/usr/bin/env python3
"""Run the ID Meeting Planner from a terminal or a local browser."""

import argparse
from datetime import UTC, datetime, timedelta
from html import escape
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
import json
from pathlib import Path
import sys
from urllib.parse import parse_qs, urlencode, urlsplit

from meeting import calendar, local_text, plan
from selection import (
    ACTION, CONTENT_TYPE, SELECTION_VERSION, DateSelection,
    LOCAL_DATE_DESTINATIONS, create_meeting_draft, resolve_handler,
)


ROUTE = "/meeting-planner"
PORTABLE = ROUTE + "/selection.json"
REVIEW = ROUTE + "/handoff"
DRAFT = ROUTE + "/draft"
SELECTION_ROUTES = (PORTABLE, REVIEW, DRAFT)
MAX_SELECTION_FILE_BYTES = 4096


def unique_json_fields(pairs):
    result = {}
    for key, value in pairs:
        if key in result:
            raise ValueError("Date selection cannot contain duplicate JSON fields.")
        result[key] = value
    return result


def read_selection_file(path):
    """Read one UTF-8 date envelope, including at most 4 KiB of JSON and spacing."""
    with Path(path).open("rb") as stream:
        raw = stream.read(MAX_SELECTION_FILE_BYTES + 1)
    if len(raw) > MAX_SELECTION_FILE_BYTES:
        raise ValueError(f"Date selection file exceeds {MAX_SELECTION_FILE_BYTES} bytes")
    return json.loads(raw.decode("utf-8"), object_pairs_hook=unique_json_fields)


def defaults():
    return dict(at=datetime.now(UTC).strftime("%Y-%m-%dT%H:00"), origin="UTC",
                zones="America/Chicago, Europe/London", minutes="30", occurrence="ask", title="Team meeting")


def from_fields(fields):
    return plan(fields["at"], fields["origin"], fields["zones"], fields["minutes"],
                fields["occurrence"], fields["title"])


def offset_for(meeting, start):
    return int((start - meeting.start).total_seconds() // 60)


def chosen(meeting, offset):
    if offset == "0":
        return meeting.start
    for start in meeting.suggestions():
        if str(offset_for(meeting, start)) == offset:
            return start
    raise ValueError("Select one of the listed working-hour offsets, or 0 for the requested time.")


def inputs(values):
    def field(name, label, kind="text", attrs=""):
        value = escape(values[name], quote=True)
        return f'<label>{label}<input type="{kind}" name="{name}" value="{value}" {attrs}></label>'
    fields = [
        field("title", "Meeting title", attrs='required maxlength="120"'),
        field("at", "Local start", "datetime-local", "required"),
        field("origin", "Starting time zone", attrs="required"),
        field("zones", "Other IANA zones, separated by commas"),
        field("minutes", "Duration in minutes", "number", 'required min="1" max="240"'),
    ]
    choices = [("ask", "Ask when needed"), ("earlier", "Earlier"), ("later", "Later")]
    options = "".join(f'<option value="{v}"{" selected" if values["occurrence"] == v else ""}>{name}</option>'
                      for v, name in choices)
    fields.append(f'<label>Repeated local time<select name="occurrence">{options}</select></label>')
    return f'<form action="{ROUTE}">{"".join(fields)}<button>Find meeting times</button></form>'


def results(meeting, values):
    def link(offset, label):
        query = escape(urlencode({**values, "offset": offset}), quote=True)
        return f'<a href="{ROUTE}/event.ics?{query}">{label}</a>'
    rows = "".join(f"<tr><th>{escape(z)}</th><td>{local_text(a)}</td><td>{local_text(b)}</td></tr>"
                   for z, a, b in meeting.times(meeting.start))
    suggestions = []
    for start in meeting.suggestions():
        label = " · ".join(f"{escape(z)} {local_text(a)}" for z, a, _ in meeting.times(start))
        suggestions.append(f"<li>{label} {link(offset_for(meeting, start), 'Download event')}</li>")
    choices = "<ul>" + "".join(suggestions) + "</ul>" if suggestions else "<p>No shared working hours in the next 24 hours.</p>"
    return (f"<h2>{escape(meeting.title)}</h2><table><thead><tr><th>Zone</th><th>Starts</th><th>Ends</th></tr></thead>"
            f"<tbody>{rows}</tbody></table><p>{link(0, 'Download requested time (.ics)')}</p>"
            "<h2>Shared working hours</h2><p>Monday–Friday, 09:00–17:00 in every zone. "
            f"Start times are 30 minutes apart from your requested time.</p>{choices}")


def page(values, content=""):
    return ("""<!doctype html><html lang="en"><meta charset="utf-8"><meta name="viewport" content="width=device-width,initial-scale=1">
<title>Meeting Planner</title><style>
*{box-sizing:border-box}body{margin:2rem auto;padding:0 1rem;max-width:58rem;font:1rem/1.5 system-ui,sans-serif;color:#172d35}
h1,h2{line-height:1.15}label{display:grid;gap:.25rem}form{display:grid;gap:1rem;grid-template-columns:repeat(auto-fit,minmax(min(100%,14rem),1fr))}
input,select,button{font:inherit;padding:.45rem;max-width:100%}button{color:white;background:#155766;border:0;border-radius:.25rem;align-self:end}
table{border-collapse:collapse;width:100%}td,th{padding:.4rem;text-align:left;border-bottom:1px solid #c8d3d6;overflow-wrap:anywhere}li{margin-bottom:.6rem}a{color:#135c70}
</style><main><h1>Meeting Planner</h1>""" + inputs(values) + content + "</main></html>").encode()


def portable_json(value):
    selection = DateSelection.parse(value)
    return json.dumps({
        "version": SELECTION_VERSION,
        "content_type": CONTENT_TYPE,
        "action": ACTION,
        "selection": {"date": selection.selected_date.isoformat()},
        "expires_at": selection.expires_at.astimezone(UTC).isoformat(),
    }, separators=(",", ":")) + "\n"


def selection_page(selection, resolution, draft, origin):
    portable_query = escape(urlencode({
        "date": selection["selection"]["date"], "expires_at": selection["expires_at"],
    }), quote=True)
    download = f'<p><a href="{PORTABLE}?{portable_query}">Download date selection (JSON)</a></p>'
    cancel = f'<p><a href="{ROUTE}">Cancel draft</a></p>'
    if resolution.status == "portable":
        content = "<p>No installed handler accepts this date.</p>"
    elif resolution.status == "choose-recipient":
        links = []
        for candidate in resolution.candidates:
            query = urlencode({"date": selection["selection"]["date"],
                               "expires_at": selection["expires_at"], "recipient": candidate.id,
                               "origin": origin})
            links.append(f'<li><a href="{ROUTE}/draft?{escape(query, quote=True)}">{escape(candidate.id)}</a></li>')
        content = "<p>Choose a destination handler:</p><ul>" + "".join(links) + "</ul>"
    else:
        content = (f"<h2>Local meeting draft</h2><p>Date: {draft.selected_date.isoformat()}</p>"
                   f"<p>Destination: {escape(draft.recipient)}</p>"
                   f"<p>Local start: {local_text(draft.meeting.start.astimezone(draft.meeting.zones[0]))} "
                   f"({escape(str(draft.meeting.zones[0]))})</p>")
    return page(defaults(), "<section>" + content + download + cancel + "</section>")


def handoff_review(selection, resolution, origin):
    date = selection.selected_date.isoformat()
    expiry = selection.expires_at.astimezone(UTC).isoformat()
    portable_query = escape(urlencode({"date": date, "expires_at": expiry}), quote=True)
    candidates = (resolution.recipient,) if resolution.recipient else resolution.candidates
    choices = []
    for candidate in candidates:
        draft_query = escape(urlencode({
            "date": date, "expires_at": expiry, "origin": origin, "recipient": candidate.id,
        }), quote=True)
        zone = f" ({escape(candidate.fixed_origin)})" if candidate.fixed_origin else ""
        choices.append(f'<li>Destination: {escape(candidate.id)}{zone}. '
                       f'<a href="{DRAFT}?{draft_query}">Open local draft</a></li>')
    recipients = "<ul>" + "".join(choices) + "</ul>" if choices else "<p>No installed handler.</p>"
    return page(defaults(), (
        '<section><h2>Review date handoff</h2>'
        f'<p>Selected date: {date}</p><p>Expires: {expiry}</p>'
        '<p>Only the selected calendar date will prefill the draft.</p>'
        + recipients
        + f'<p><a href="{PORTABLE}?{portable_query}">Download date selection (JSON)</a></p>'
        + f'<p><a href="{ROUTE}">Decline handoff</a></p></section>'
    ))


def add_date_destinations(command):
    command.add_argument(
        "--date-destinations", choices=tuple(LOCAL_DATE_DESTINATIONS), default="local",
        help="enabled built-in local date draft destinations (default: local); none keeps JSON export",
    )


class Handler(BaseHTTPRequestHandler):
    def do_GET(self):
        request = urlsplit(self.path)
        if request.path not in (ROUTE, ROUTE + "/event.ics", *SELECTION_ROUTES):
            self.send_error(404)
            return
        values = defaults()
        status, mime, attachment = 200, "text/html; charset=utf-8", None
        try:
            query = parse_qs(request.query, keep_blank_values=True, max_num_fields=8)
            if request.path == PORTABLE:
                allowed = {"date", "expires_at"}
            elif request.path in (REVIEW, DRAFT):
                allowed = {"date", "expires_at", "recipient", "origin"}
            else:
                allowed = {*values, "offset"}
            if any(len(items) != 1 or key not in allowed for key, items in query.items()):
                raise ValueError("Unrecognized or repeated meeting parameter.")
            if request.path in SELECTION_ROUTES:
                if "date" not in query or "expires_at" not in query:
                    raise ValueError("Choose a date selection first.")
                selection = {
                    "version": SELECTION_VERSION,
                    "content_type": CONTENT_TYPE,
                    "action": ACTION,
                    "selection": {"date": query["date"][0]},
                    "expires_at": query["expires_at"][0],
                }
                if request.path == PORTABLE:
                    body = portable_json(selection).encode("utf-8")
                    mime, attachment = "application/json; charset=utf-8", "calendar-date-selection.json"
                elif request.path == REVIEW:
                    handlers = getattr(self.server, "date_handlers", LOCAL_DATE_DESTINATIONS["local"])
                    parsed = DateSelection.parse(selection)
                    resolution = resolve_handler(parsed, handlers,
                                                 query.get("recipient", [None])[0])
                    body = handoff_review(parsed, resolution, query.get("origin", ["UTC"])[0])
                else:
                    origin = query.get("origin", ["UTC"])[0]
                    handlers = getattr(self.server, "date_handlers", LOCAL_DATE_DESTINATIONS["local"])
                    resolution, draft = create_meeting_draft(
                        selection, handlers,
                        recipient=query.get("recipient", [None])[0], origin=origin)
                    body = selection_page(selection, resolution, draft, origin)
            else:
                values.update({k: v[0] for k, v in query.items() if k in values})
                if request.path.endswith(".ics"):
                    if "at" not in query:
                        raise ValueError("Choose a meeting time first.")
                    meeting = from_fields(values)
                    body = calendar(meeting, chosen(meeting, query.get("offset", ["0"])[0]))
                    mime, attachment = "text/calendar; charset=utf-8", "meeting.ics"
                else:
                    body = page(values, results(from_fields(values), values) if query else "")
        except ValueError as error:
            status, body = 400, page(values, f'<p role="alert">{escape(str(error))}</p>')
        self.send_response(status)
        self.send_header("Content-Type", mime)
        self.send_header("Content-Length", str(len(body)))
        if request.path in SELECTION_ROUTES:
            self.send_header("Cache-Control", "no-store")
            self.send_header("Referrer-Policy", "no-referrer")
        if attachment:
            self.send_header("Content-Disposition", f'attachment; filename="{attachment}"')
        self.end_headers()
        self.wfile.write(body)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    modes = parser.add_subparsers(dest="mode", required=True)
    for name in ["plan", "calendar"]:
        command = modes.add_parser(name)
        command.add_argument("--at", required=True, help="local YYYY-MM-DDTHH:MM")
        command.add_argument("--from-zone", dest="origin", required=True)
        command.add_argument("--zones", default="", help="comma-separated IANA destinations")
        command.add_argument("--minutes", default="30")
        command.add_argument("--occurrence", default="ask", choices=["ask", "earlier", "later"])
        command.add_argument("--title", default="Team meeting")
        if name == "calendar":
            command.add_argument("--offset", default="0", help="minutes from requested start as listed by plan")
    draft = modes.add_parser("draft", help="open a versioned date selection as a local draft")
    draft.add_argument("--selection-file", required=True, help="UTF-8 JSON selection envelope, at most 4096 bytes")
    draft.add_argument("--recipient", help="explicit installed handler id when more than one matches")
    draft.add_argument("--from-zone", dest="origin", default="UTC", help="local zone used for the selected date")
    portable = modes.add_parser("portable", help="write a validated date selection to standard output")
    portable.add_argument("--selection-file", required=True, help="UTF-8 JSON selection envelope, at most 4096 bytes")
    review = modes.add_parser("review", help="preview a date handoff without starting a draft")
    review.add_argument("--selection-file", required=True, help="UTF-8 JSON selection envelope, at most 4096 bytes")
    review.add_argument("--recipient", help="explicit installed handler id")
    serve = modes.add_parser("serve")
    serve.add_argument("--port", type=int, default=18691)
    for command in (draft, review, serve):
        add_date_destinations(command)
    args = parser.parse_args()
    if args.mode == "serve":
        if not 0 <= args.port <= 65535:
            parser.error("port must be 0 through 65535")
        with ThreadingHTTPServer(("127.0.0.1", args.port), Handler) as server:
            server.date_handlers = LOCAL_DATE_DESTINATIONS[args.date_destinations]
            print(f"http://127.0.0.1:{server.server_port}{ROUTE}", flush=True)
            server.serve_forever()
        return
    if args.mode == "portable":
        try:
            output = portable_json(read_selection_file(args.selection_file))
        except (OSError, ValueError) as error:
            parser.exit(2, f"{error}\n")
        sys.stdout.write(output)
        return
    if args.mode == "review":
        try:
            selection = DateSelection.parse(read_selection_file(args.selection_file))
            decision = resolve_handler(selection, LOCAL_DATE_DESTINATIONS[args.date_destinations], args.recipient)
        except (OSError, ValueError) as error:
            parser.exit(2, f"{error}\n")
        print(f"Selected date: {selection.selected_date.isoformat()}")
        print(f"Expires: {selection.expires_at.astimezone(UTC).isoformat()}")
        if decision.recipient is not None:
            print(f"Destination: {decision.recipient.id}")
        elif decision.candidates:
            print("Choose one destination: " + ", ".join(item.id for item in decision.candidates))
        else:
            print("No installed handler; use the portable subcommand.")
        print("Only the selected date is used to prefill a draft. No draft was opened.")
        return
    if args.mode == "draft":
        try:
            selection = read_selection_file(args.selection_file)
            resolution, draft = create_meeting_draft(
                selection, LOCAL_DATE_DESTINATIONS[args.date_destinations],
                recipient=args.recipient, origin=args.origin)
        except (OSError, ValueError) as error:
            parser.exit(2, f"{error}\n")
        if resolution.status == "portable":
            print("No installed handler accepts this selection. Use the portable subcommand to export it.")
        elif resolution.status == "choose-recipient":
            print("Choose a destination handler:")
            for handler in resolution.candidates:
                print(f"  {handler.id}")
        else:
            print(f"Local meeting draft for {draft.selected_date.isoformat()} ({draft.recipient})")
            start = local_text(draft.meeting.start.astimezone(draft.meeting.zones[0]))
            print(f"{start} ({draft.meeting.zones[0]}) — {draft.meeting.title}")
            print("Draft is local and cancellable; no source note or account data was transferred.")
        return
    try:
        meeting = from_fields(vars(args))
        if args.mode == "calendar":
            sys.stdout.buffer.write(calendar(meeting, chosen(meeting, args.offset)))
            return
        print(meeting.title)
        for name, a, b in meeting.times(meeting.start):
            print(f"{name}  {local_text(a)} — {local_text(b)}")
        print("Shared working hours (weekdays 09:00–17:00; next 24 hours)")
        slots = list(meeting.suggestions())
        for start in slots:
            clocks = " · ".join(f"{name} {local_text(a)}" for name, a, _ in meeting.times(start))
            print(f"+{offset_for(meeting, start)} min  {clocks}")
        if not slots:
            print("No shared working hours in the next 24 hours.")
    except ValueError as error:
        parser.exit(2, f"{error}\n")


if __name__ == "__main__":
    main()
