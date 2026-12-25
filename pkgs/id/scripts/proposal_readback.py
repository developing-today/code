#!/usr/bin/env python3
"""Usage: proposal_readback.py prepare PROPOSALS | verify PROPOSALS READBACK.

Read JSON arrays from files. Emit a single JSON report on stdout. Never file,
edit, close or enqueue anything. Exit 1 for review, 2 for invalid input.
"""

import argparse
from collections import Counter
from dataclasses import dataclass
import hashlib
import json
from pathlib import Path
import re
import sys
import unicodedata


REPO = "developing-today/code"
MARKER = "<!-- id-proposal-v1:"
FOOTER = re.compile(r"\n\n<!-- pm-metadata:start -->\n" + r"```json\n(.+?)\n```\n<!-- pm-metadata:end -->\n?", re.S)


def unique(pairs):
    result = {}
    for key, value in pairs:
        if key in result:
            raise ValueError("duplicate JSON key")
        result[key] = value
    return result


def read_rows(path):
    if not path.is_file() or path.stat().st_size > 16 * 1024 * 1024:
        raise ValueError("expected a regular JSON file up to 16 MiB")
    rows = json.loads(path.read_text(encoding="utf-8"), object_pairs_hook=unique)
    if not isinstance(rows, list) or not all(isinstance(r, dict) for r in rows):
        raise ValueError("expected an array of objects")
    return rows


@dataclass(frozen=True)
class Proposal:
    batch: str
    item: int
    title: str
    proposal: str

    @classmethod
    def parse(cls, row):
        if set(row) != {"batch", "item", "title", "proposal"}:
            raise ValueError("expected batch, item, title and proposal")
        p = cls(**row)
        if (not isinstance(p.batch, str) or not re.fullmatch(r"[1-9][0-9]*-b[1-9][0-9]*", p.batch)
                or type(p.item) is not int or p.item < 1):
            raise ValueError("invalid source batch or item")
        if (not isinstance(p.title, str) or not p.title.strip() or len(p.title) > 256
                or p.title != p.title.strip() or len(p.title.splitlines()) != 1
                or not isinstance(p.proposal, str) or not p.proposal.strip()
                or MARKER in p.proposal or "pm-metadata:" in p.proposal):
            raise ValueError("invalid title or proposal")
        if len(p.body) > 65536:
            raise ValueError("proposal too large")
        return p

    @property
    def source(self):
        return f"{self.batch}/{self.item}"

    @property
    def digest(self):
        raw = json.dumps(["id-proposal-v1", REPO, self.batch, self.item, self.title, self.proposal],
                         ensure_ascii=False, separators=(",", ":"))
        return hashlib.sha256(raw.encode()).hexdigest()

    @property
    def body(self):
        return (f"{MARKER}{self.digest} -->\n"
                f"Source SUGGESTED_ISSUES-{self.batch}.md, item {self.item}\n\n{self.proposal}")

    @property
    def title_key(self):
        return "".join(c for c in unicodedata.normalize("NFKC", self.title).casefold() if c.isalnum())


def prepare(rows):
    sources = {}
    for row in rows:
        proposal = Proposal.parse(row)
        if proposal.source in sources and sources[proposal.source] != proposal:
            raise ValueError(f"conflicting versions of {proposal.source}")
        sources[proposal.source] = proposal
    if not sources:
        raise ValueError("empty proposal set")
    return [sources[k] for k in sorted(sources)]


def matches(actual, expected):
    if actual == expected:
        return True
    if not actual.startswith(expected):
        return False
    # Ignore only the structured provenance footer emitted by the PM writer.
    footer = FOOTER.fullmatch(actual[len(expected):])
    if not footer:
        return False
    try:
        meta = json.loads(footer[1], object_pairs_hook=unique)
    except ValueError:
        return False
    return isinstance(meta, dict) and type(meta.get("pm_meta")) is int and meta["pm_meta"] == 1


def report(proposals, issues=None):
    by_digest = {p.digest: p for p in proposals}
    titles = Counter(p.title_key for p in proposals)
    reasons = {p.source: set() for p in proposals}
    unknown = set()
    seen = {}
    numbers = {p.source: set() for p in proposals}
    for p in proposals:
        # Catch a source packet paired with the wrong title *before* rendering.
        # No title is inferred from the first free-text line.
        for line in p.proposal.splitlines():
            explicit = re.fullmatch(r"\s*(?:[-*+]\s+)?title\s*:\s*(.*)", line, flags=re.I)
            if explicit and explicit[1].strip() != p.title:
                reasons[p.source].add("embedded-title-mismatch")
        if not p.title_key or titles[p.title_key] != 1:
            reasons[p.source].add("ambiguous-title")
    for issue in issues or []:
        number, title, body = (issue.get(k) for k in ("number", "title", "body"))
        if type(number) is not int or number < 1:
            raise ValueError("invalid issue number")
        if (issue.get("html_url") != f"https://github.com/{REPO}/issues/{number}"
                or "pull_request" in issue or not isinstance(body, str) or not isinstance(title, str)):
            unknown.add(number)
            continue
        marker = re.match(r"<!-- id-proposal-v1:([0-9a-f]{64}) -->\n", body)
        p = by_digest.get(marker[1]) if marker else None
        if p is None:
            unknown.add(number)
            continue
        numbers[p.source].add(number)
        if number in seen and seen[number] != p.source:
            reasons[p.source].add("number-reused")
            reasons[seen[number]].add("number-reused")
        seen[number] = p.source
        if title != p.title:
            reasons[p.source].add("title-changed")
        if not matches(body, p.body):
            reasons[p.source].add("body-changed")
        if issue.get("state") != "open":
            reasons[p.source].add("not-open")
    result = []
    for p in proposals:
        ids = sorted(numbers[p.source])
        if issues is not None and len(ids) != 1:
            reasons[p.source].add("multiple-issues" if ids else "missing")
        item = {"source": p.source, "sha256": p.digest, "issues": ids,
                "review": sorted(reasons[p.source])}
        if issues is None:
            item.update(title=p.title, body=p.body)
        result.append(item)
    ok = not unknown and not any(reasons.values())
    return {"format": "id.proposal-readback.v1", "repository": REPO,
            "mode": "prepare" if issues is None else "verify", "ok": ok,
            "unmatched_issues": sorted(unknown), "items": result}


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    commands = parser.add_subparsers(dest="command", required=True)
    for name in ("prepare", "verify"):
        sub = commands.add_parser(name, allow_abbrev=False)
        sub.add_argument("proposals", type=Path)
        if name == "verify":
            sub.add_argument("readback", type=Path)
    args = parser.parse_args(argv)
    try:
        proposals = prepare(read_rows(args.proposals))
        output = report(proposals, read_rows(args.readback) if args.command == "verify" else None)
    except (ValueError, OSError, RecursionError) as error:
        parser.error(str(error))
    print(json.dumps(output, sort_keys=True, indent=2))
    return 0 if output["ok"] else 1


if __name__ == "__main__":
    sys.exit(main())
