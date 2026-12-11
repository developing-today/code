#!/usr/bin/env python3
"""Run the ID Meeting Planner from a terminal or a local browser."""

import argparse
from datetime import UTC, datetime, timedelta
from html import escape
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
import sys
from urllib.parse import parse_qs, urlencode, urlsplit

from meeting import calendar, local_text, plan


ROUTE = "/meeting-planner"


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


class Handler(BaseHTTPRequestHandler):
    def do_GET(self):
        request = urlsplit(self.path)
        if request.path not in (ROUTE, ROUTE + "/event.ics"):
            self.send_error(404)
            return
        values = defaults()
        status, mime, attachment = 200, "text/html; charset=utf-8", False
        try:
            query = parse_qs(request.query, keep_blank_values=True, max_num_fields=8)
            if any(len(items) != 1 or key not in {*values, "offset"} for key, items in query.items()):
                raise ValueError("Unrecognized or repeated meeting parameter.")
            values.update({k: v[0] for k, v in query.items() if k in values})
            if request.path.endswith(".ics"):
                if "at" not in query:
                    raise ValueError("Choose a meeting time first.")
                meeting = from_fields(values)
                body = calendar(meeting, chosen(meeting, query.get("offset", ["0"])[0]))
                mime, attachment = "text/calendar; charset=utf-8", True
            else:
                body = page(values, results(from_fields(values), values) if query else "")
        except ValueError as error:
            status, body = 400, page(values, f'<p role="alert">{escape(str(error))}</p>')
        self.send_response(status)
        self.send_header("Content-Type", mime)
        self.send_header("Content-Length", str(len(body)))
        if attachment:
            self.send_header("Content-Disposition", 'attachment; filename="meeting.ics"')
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
    serve = modes.add_parser("serve")
    serve.add_argument("--port", type=int, default=18691)
    args = parser.parse_args()
    if args.mode == "serve":
        if not 0 <= args.port <= 65535:
            parser.error("port must be 0 through 65535")
        with ThreadingHTTPServer(("127.0.0.1", args.port), Handler) as server:
            print(f"http://127.0.0.1:{server.server_port}{ROUTE}", flush=True)
            server.serve_forever()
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
