#!/usr/bin/env python3
import json, sys, os

W = os.path.dirname(os.path.abspath(__file__))
for n in sys.argv[1:]:
    try:
        d = json.load(open(f"{W}/data/{n}.json"))
    except FileNotFoundError:
        print(f"=== #{n} NOT FETCHED\n")
        continue
    L = d["labels"]
    prio = [x for x in L if x.startswith("priority/")]
    kind = [x for x in L if x.startswith("kind/")]
    status = [x for x in L if x.startswith("status")]
    print(f"=== #{d['number']} {d['title']}")
    print(
        f"  P={prio} K={kind} S={status} nc={len(d['comments'])} upd={d['updated_at'][:10]} bb={[(b['number'], b['state']) for b in d['blocked_by']]}"
    )
    body = (d["body"] or "").replace("\n", " | ")
    print(f"  BODY[{len(d['body'] or '')}]: {body[:800]}")
    for c in d["comments"][-2:]:
        print(
            f"  LAST {c['created_at'][:10]} {c['user']}: {c['body'].replace(chr(10), ' | ')[:420]}"
        )
    print()
