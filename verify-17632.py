#!/usr/bin/env python3
# Re-census for #17632: atlas service-api lead route block vs summary table
# vs server.rs dispatch arms. Oracle: all three route sets are equal.
import re, sys

root = "pkgs/atlas-search"
md = open(root + "/book/reference/service-api.md").read()
rs = open(root + "/crates/atlas-search/src/server.rs").read()

# 1. dispatch arms: ("GET", ["v1", "content", canonical_hash]) =>
arm_re = re.compile(r'\("(GET|POST|DELETE|PUT)", \[([^\]]+)\]\)')
seg_names = {"canonical_hash": "<hash>", "job_id": "<job_id>", "chunk_id": "<chunk_id>"}
dispatch = set()
region = rs[rs.index("fn dispatch(&self"):][:16000]
for method, segs in arm_re.findall(region):
    parts = []
    for s in segs.split(","):
        s = s.strip()
        if s.startswith('"'):
            parts.append(s.strip('"'))
        else:
            parts.append(seg_names.get(s, "<" + s + ">"))
    dispatch.add(method + " /" + "/".join(parts))
# the /feedback unversioned alias is documented separately in the chapter
dispatch.discard("POST /feedback")
dispatch.discard("GET /feedback")

# 2. lead http block
block = re.search(r"```http\n(.*?)```", md, re.S).group(1)
lead = set()
for line in block.strip().splitlines():
    m = re.match(r"(GET|POST|DELETE|PUT)\s+(\S+)", line.strip())
    if m:
        lead.add(m.group(1) + " " + m.group(2).split("?")[0])

# 3. summary table rows: | `GET /path` |
table = set()
for m in re.finditer(r"\| `(GET|POST|DELETE|PUT) ([^`]+)`", md):
    p = m.group(2).replace("&lt;", "<").replace("&gt;", ">")
    table.add(m.group(1) + " " + p.split("?")[0])

print("dispatch=%d lead=%d table=%d" % (len(dispatch), len(lead), len(table)))
ok = True
for name, s in (("lead", lead), ("table", table)):
    if s != dispatch:
        ok = False
        print(name, "MISMATCH missing:", sorted(dispatch - s), "extra:", sorted(s - dispatch))
if ok:
    print("VERIFY_17632_OK")
else:
    sys.exit(1)
