#!/usr/bin/env python3
"""Run the ID Meeting Planner from a terminal or a local browser."""

import argparse
from datetime import UTC, datetime, timedelta
from html import escape
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
import json
from pathlib import Path
import sqlite3
import sys
from urllib.parse import parse_qs, urlencode, urlsplit

from meeting import calendar, local_text, plan
from selection import (
    ACTION, CONTENT_TYPE, SELECTION_VERSION, DateSelection,
    LOCAL_DATE_DESTINATIONS, Handoffs, create_meeting_draft, resolve_handler,
)


ROUTE = "/meeting-planner"
PORTABLE = ROUTE + "/selection.json"
REVIEW = ROUTE + "/handoff"
DRAFT = ROUTE + "/draft"
SAVE = ROUTE + "/save"
REVOKE = ROUTE + "/revoke"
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
    try:
        return json.loads(raw.decode("utf-8"), object_pairs_hook=unique_json_fields)
    except RecursionError as exc:
        raise ValueError("Date selection is too deeply nested.") from exc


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


def page(values, content="", *, show_form=True):
    return ("""<!doctype html><html lang="en"><meta charset="utf-8"><meta name="viewport" content="width=device-width,initial-scale=1">
<title>Meeting Planner</title><style>
*{box-sizing:border-box}body{margin:2rem auto;padding:0 1rem;max-width:58rem;font:1rem/1.5 system-ui,sans-serif;color:#172d35}
h1,h2{line-height:1.15}label{display:grid;gap:.25rem}form{display:grid;gap:1rem;grid-template-columns:repeat(auto-fit,minmax(min(100%,14rem),1fr))}
input,select,button{font:inherit;padding:.45rem;max-width:100%}button{color:white;background:#155766;border:0;border-radius:.25rem;align-self:end}
table{border-collapse:collapse;width:100%}td,th{padding:.4rem;text-align:left;border-bottom:1px solid #c8d3d6;overflow-wrap:anywhere}li{margin-bottom:.6rem}a{color:#135c70}
</style><main><h1>Meeting Planner</h1>""" + (inputs(values) if show_form else "") + content + "</main></html>").encode()


def portable_json(value):
    selection = DateSelection.parse(value)
    return json.dumps({
        "version": SELECTION_VERSION,
        "content_type": CONTENT_TYPE,
        "action": ACTION,
        "selection": {"date": selection.selected_date.isoformat()},
        "expires_at": selection.expires_at.astimezone(UTC).isoformat(),
    }, separators=(",", ":")) + "\n"


def handoff_fields(date, expiry, ticket):
    return {"ticket": ticket} if ticket else {"date": date, "expires_at": expiry}


def handoff_action(route, label, **params):
    fields = "".join(f'<input type="hidden" name="{key}" value="{escape(value, quote=True)}">'
                     for key, value in params.items())
    return f'<form method="post" action="{route}">{fields}<button>{label}</button></form>'


def selection_page(selection, resolution, draft, origin, ticket=None, saved=False):
    fields = handoff_fields(selection["selection"]["date"], selection["expires_at"], ticket)
    portable_query = escape(urlencode(fields), quote=True)
    values = defaults()
    download = f'<p><a download="calendar-date-selection.json" href="{PORTABLE}?{portable_query}">Download date selection (JSON)</a></p>'
    cancel = f'<p><a href="{ROUTE}">{"Close draft" if saved else "Cancel draft"}</a></p>'
    if resolution.status == "portable":
        content = "<p>No installed handler accepts this date.</p>"
    elif resolution.status == "choose-recipient":
        links = []
        for candidate in resolution.candidates:
            query = urlencode({**fields, "recipient": candidate.id, "origin": origin})
            links.append(f'<li><a href="{ROUTE}/draft?{escape(query, quote=True)}">{escape(candidate.id)}</a></li>')
        content = "<p>Choose a destination handler:</p><ul>" + "".join(links) + "</ul>"
    else:
        content = (f"<h2>Local meeting draft</h2><p>Date: {draft.selected_date.isoformat()}</p>"
                   f"<p>Destination: {escape(draft.recipient)}</p>"
                   f"<p>Local start: {local_text(draft.meeting.start.astimezone(draft.meeting.zones[0]))} "
                   f"({escape(str(draft.meeting.zones[0]))})</p>")
        meeting = draft.meeting
        origin = str(meeting.zones[0])
        values.update(at=meeting.start.astimezone(meeting.zones[0]).strftime("%Y-%m-%dT%H:%M"),
                      title=meeting.title, origin=origin, zones="",
                      minutes=str(int(meeting.duration.total_seconds() // 60)))
        if saved:
            content += '<p role="status">Initial draft saved. Edits in the planner stay separate.</p>'
        elif ticket:
            content += '<p>Save the initial time and destination. Edits above apply only to event export.</p>'
            content += handoff_action(SAVE, "Save initial draft", ticket=ticket,
                                      recipient=draft.recipient, origin=origin)
    return page(values, "<section>" + content + download + cancel + "</section>", show_form=draft is not None)


def handoff_review(selection, resolution, origin, ticket=None, saved=False):
    date = selection.selected_date.isoformat()
    expiry = selection.expires_at.astimezone(UTC).isoformat()
    fields = handoff_fields(date, expiry, ticket)
    portable_query = escape(urlencode(fields), quote=True)
    candidates = (resolution.recipient,) if resolution.recipient else resolution.candidates
    choices = []
    for candidate in candidates:
        draft_query = escape(urlencode({
            **fields, "origin": origin, "recipient": candidate.id,
        }), quote=True)
        zone = escape(candidate.fixed_origin or origin)
        choices.append(f'<li>Destination: {escape(candidate.id)} ({zone}). Team meeting at 09:00 for 30 minutes. '
                       f'<a href="{DRAFT}?{draft_query}">Open local draft</a></li>')
    recipients = "<ul>" + "".join(choices) + "</ul>" if choices else "<p>No installed handler.</p>"
    revoke = handoff_action(REVOKE, "Revoke handoff", ticket=ticket) if ticket and not saved else ""
    return page(defaults(), (
        '<section><h2>Review date handoff</h2>'
        f'<p>Selected date: {date}</p><p>Expires: {expiry}</p>'
        '<p>Only the selected calendar date will prefill the draft.</p>'
        + recipients
        + f'<p><a download="calendar-date-selection.json" href="{PORTABLE}?{portable_query}">Download date selection (JSON)</a></p>'
        + revoke + f'<p><a href="{ROUTE}">Decline handoff</a></p></section>'
    ), show_form=False)


class Handler(BaseHTTPRequestHandler):
    def log_request(self, code="-", size="-"):
        # Keep handoff links and selected dates out of ordinary HTTP access logs.
        self.log_message("%s %s %s", self.command, code, size)

    def do_POST(self):
        if self.path not in (SAVE, REVOKE):
            self.send_error(404)
            return
        status = 200
        try:
            address = f"127.0.0.1:{self.server.server_port}"
            if (self.headers.get("Host") != address or self.headers.get("Origin") != "http://" + address
                    or self.headers.get_content_type() != "application/x-www-form-urlencoded"):
                raise ValueError("Use the local planner form to change a handoff.")
            length = int(self.headers.get("Content-Length", "0"))
            if not 0 < length <= 4096:
                raise ValueError("Invalid form size.")
            data = self.rfile.read(length)
            query = parse_qs(data.decode(), keep_blank_values=True, strict_parsing=True, max_num_fields=3)
            expected = {"ticket"} if self.path == REVOKE else {"ticket", "recipient", "origin"}
            if (len(data) != length or set(query) != expected or
                    any(len(items) != 1 or not items[0] for items in query.values())):
                raise ValueError("Invalid handoff fields.")
            ticket = query["ticket"][0]
            journal = self.journal()
            if self.path == REVOKE:
                journal.revoke(ticket)
                body = page({}, "<p>Handoff revoked. Existing copies are unchanged.</p>", show_form=False)
            else:
                origin = query["origin"][0]
                handlers = getattr(self.server, "date_handlers", LOCAL_DATE_DESTINATIONS["local"])
                value, resolution, draft = journal.save(ticket, handlers, query["recipient"][0], origin)
                body = selection_page(value, resolution, draft, origin, ticket, True)
        except (ValueError, sqlite3.Error) as error:
            status, body = 400, page({}, f'<p role="alert">{escape(str(error))}</p>', show_form=False)
        self.respond(status, body, "text/html; charset=utf-8", None, True)

    def journal(self):
        if not getattr(self.server, "journal", None):
            raise ValueError("Ticket support requires a local journal.")
        return self.server.journal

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
                allowed = {"date", "expires_at", "ticket"}
            elif request.path in (REVIEW, DRAFT):
                allowed = {"date", "expires_at", "ticket", "recipient", "origin"}
            else:
                allowed = {*values, "offset"}
            if any(len(items) != 1 or key not in allowed for key, items in query.items()):
                raise ValueError("Unrecognized or repeated meeting parameter.")
            if request.path in SELECTION_ROUTES:
                handlers = getattr(self.server, "date_handlers", LOCAL_DATE_DESTINATIONS["local"])
                recipient = query.get("recipient", [None])[0]
                origin = query.get("origin", [None])[0]
                ticket = query.get("ticket", [None])[0]
                saved = False
                if ticket is not None:
                    if "date" in query or "expires_at" in query:
                        raise ValueError("Choose a ticket or a portable date, never both.")
                    selection, recipient, origin, saved = self.journal().open(ticket, recipient, origin)
                else:
                    if "date" not in query or "expires_at" not in query:
                        raise ValueError("Choose a date selection first.")
                    selection = {
                        "version": SELECTION_VERSION,
                        "content_type": CONTENT_TYPE,
                        "action": ACTION,
                        "selection": {"date": query["date"][0]},
                        "expires_at": query["expires_at"][0],
                    }
                    origin = origin or "UTC"
                if request.path == PORTABLE:
                    body = portable_json(selection).encode("utf-8")
                    mime, attachment = "application/json; charset=utf-8", "calendar-date-selection.json"
                elif request.path == REVIEW:
                    parsed = DateSelection.parse(selection)
                    resolution = resolve_handler(parsed, handlers, recipient)
                    body = handoff_review(parsed, resolution, origin, ticket, saved)
                else:
                    resolution, draft = create_meeting_draft(
                        selection, handlers, recipient=recipient, origin=origin)
                    body = selection_page(selection, resolution, draft, origin, ticket, saved)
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
        except (ValueError, sqlite3.Error) as error:
            status, body = 400, page(values, f'<p role="alert">{escape(str(error))}</p>')
        self.respond(status, body, mime, attachment, request.path in SELECTION_ROUTES)

    def respond(self, status, body, mime, attachment, private):
        self.send_response(status)
        self.send_header("Content-Type", mime)
        self.send_header("Content-Length", str(len(body)))
        if private:
            self.send_header("Content-Security-Policy", "frame-ancestors 'none'; form-action 'self'")
            self.send_header("Cache-Control", "no-store")
            self.send_header("Referrer-Policy", "origin" if "ticket=" in self.path else "no-referrer")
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
    draft.add_argument("--save", action="store_true", help="save the initial draft for a local ticket")
    portable = modes.add_parser("portable", help="write a validated date selection to standard output")
    portable.add_argument("--selection-file", required=True, help="UTF-8 JSON selection envelope, at most 4096 bytes")
    review = modes.add_parser("review", help="preview a date handoff without starting a draft")
    action = review.add_mutually_exclusive_group()
    action.add_argument("--issue", action="store_true", help="issue a local ticket from a file")
    action.add_argument("--revoke", action="store_true", help="withdraw an uncommitted ticket")
    prune = modes.add_parser("prune-expired", help="preview cleanup of expired local handoffs")
    prune.add_argument("--journal", required=True, help="existing local SQLite journal")
    prune.add_argument("--apply", action="store_true", help="delete the expired batch instead of previewing")
    serve = modes.add_parser("serve")
    serve.add_argument("--port", type=int, default=18691)
    for command in (serve, review, draft):
        command.add_argument("--date-destinations", choices=tuple(LOCAL_DATE_DESTINATIONS), default="local",
                             help="enabled built-in date draft destinations. Use none for JSON export only.")
        command.add_argument("--journal", help="local SQLite journal for revocable tickets")
    for command in (review, draft):
        source = command.add_mutually_exclusive_group(required=True)
        source.add_argument("--selection-file", help="UTF-8 JSON selection, at most 4096 bytes")
        source.add_argument("--ticket", help="local handoff from the same journal")
        command.add_argument("--recipient", help="explicit installed handler id")
        command.add_argument("--from-zone", dest="origin", help="time zone for the selected date (default UTC)")
    args = parser.parse_args()
    handlers = LOCAL_DATE_DESTINATIONS[getattr(args, "date_destinations", "local")]
    journal = Handoffs(args.journal) if getattr(args, "journal", None) else None
    if args.mode == "prune-expired":
        try:
            count = journal.prune_expired(apply=args.apply)
        except (OSError, ValueError, sqlite3.Error) as error:
            parser.exit(2, f"{error}\n")
        print(f"Removed expired handoffs: {count}" if args.apply
              else f"Expired handoffs in next batch: {count}. Nothing removed.")
        return
    if args.mode == "serve":
        if not 0 <= args.port <= 65535:
            parser.error("port must be 0 through 65535")
        with ThreadingHTTPServer(("127.0.0.1", args.port), Handler) as server:
            server.date_handlers = handlers
            server.journal = journal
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
    if args.mode in ("review", "draft"):
        if args.ticket is not None and (not args.ticket or not journal):
            parser.error("A nonempty ticket and --journal are required.")
        if args.mode == "review" and args.issue and (
                not journal or not args.selection_file or args.recipient or args.origin):
            parser.error("Issue a date only with --selection-file and --journal. Choose a handler later.")
        if args.mode == "review" and args.revoke and not args.ticket:
            parser.error("Revocation requires a ticket.")
        if args.mode == "draft" and args.save and not args.ticket:
            parser.error("Saving requires a ticket.")
        try:
            if args.mode == "review" and args.revoke:
                journal.revoke(args.ticket)
                print("Handoff revoked. Existing copies are unchanged.")
                return
            saved = False
            if args.ticket:
                value, recipient, origin, saved = journal.open(args.ticket, args.recipient, args.origin)
            else:
                value = read_selection_file(args.selection_file)
                recipient, origin = args.recipient, args.origin or "UTC"
            if args.mode == "review":
                selection = DateSelection.parse(value)
                decision = resolve_handler(selection, handlers, recipient)
                if args.issue:
                    print("Ticket: " + journal.issue(value))
                print(f"Selected date: {selection.selected_date.isoformat()}")
                print(f"Expires: {selection.expires_at.astimezone(UTC).isoformat()}")
                if decision.recipient is not None:
                    print(f"Destination: {decision.recipient.id}")
                elif decision.candidates:
                    print("Choose one destination: " + ", ".join(item.id for item in decision.candidates))
                else:
                    print("No installed handler. Export the original file with the portable subcommand.")
                print("Only the selected date is used to prefill a draft. No draft was opened.")
                return
            if args.save:
                _, resolution, draft = journal.save(args.ticket, handlers, recipient, origin)
                saved = True
            else:
                resolution, draft = create_meeting_draft(
                    value, handlers, recipient=recipient, origin=origin)
        except (OSError, ValueError, sqlite3.Error) as error:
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
            print(f"Duration: {int(draft.meeting.duration.total_seconds() // 60)} minutes")
            print("Initial draft saved." if saved else "Close this preview to cancel. No draft was saved.")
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
