"""Exercise native GET and form POSTs in Lynx against the running, seeded test app."""

from html.parser import HTMLParser
import os
import subprocess
from urllib.parse import urlencode, urlsplit


class Forms(HTMLParser):
    def __init__(self):
        super().__init__()
        self.forms = []
        self.current = None

    def handle_starttag(self, tag, attrs):
        attrs = dict(attrs)
        if tag == "form":
            self.current = {}
            self.forms.append(self.current)
        elif tag == "input" and self.current is not None and attrs.get("type") == "hidden":
            self.current[attrs["name"]] = attrs["value"]

    def handle_endtag(self, tag):
        if tag == "form":
            self.current = None


def lynx(url, fields=None, rendered=False):
    command = ["lynx", "-nolist", "-dump" if rendered else "-source"]
    body = None
    if fields is not None:
        command.append("-post_data")
        body = urlencode(fields) + "\n---\n"
    return subprocess.run([*command, url], input=body, text=True, capture_output=True,
                          timeout=20, check=True).stdout


def form(html, action):
    parser = Forms()
    parser.feed(html)
    return next(fields for fields in parser.forms if fields.get("action") == action)


def main():
    base = os.environ["ATLAS_NOTES_BASE_URL"]
    if urlsplit(base).hostname != "127.0.0.1":
        raise ValueError("expected the isolated loopback app host")
    route = base.rstrip("/") + "/atlas-notes/basic"
    home = lynx(route)
    reader = lynx(route, {**form(home, "session"), "account": "reader-a"})
    matches = lynx(route, {**form(reader, "search"), "query": "orchard"})
    assert matches.index("note-a · r2") < matches.index("note-b · r1")
    assert "hidden-edge" not in matches
    opened = lynx(route, form(matches, "open"), rendered=True)
    assert "pub-a2" in opened and "The orchard ledger records spring grafts." in opened, opened
    print("Lynx: orchard → note-a/r2 ahead of note-b/r1 → opened pub-a2 via HTML forms.")


if __name__ == "__main__":
    main()
