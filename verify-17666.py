#!/usr/bin/env python3
# Re-census for #17666: cli-serve.md serve flag table vs ServeArgs +
# WorldRuntimeArgs long flags. Oracle: every source long flag is a row in
# the chapter's serve table (the table that also lists --world-max-open).
import re, sys

def struct_block(src, name):
    i = src.find("pub struct " + name)
    return src[i:src.find("\n}\n", i)]

def long_flags(block):
    out = set()
    for m in re.finditer(r"#\[arg\(", block):
        # balanced scan to the closing ]
        depth = 0
        j = m.start()
        while j < len(block):
            if block[j] == "[":
                depth += 1
            elif block[j] == "]":
                depth -= 1
                if depth == 0:
                    break
            j += 1
        seg = block[m.start():j]
        fm = re.search(r"pub (\w+):", block[j:])
        if not fm:
            continue
        field = fm.group(1)
        if "long" in seg:
            lm = re.search(r'long\s*=\s*"([a-z0-9-]+)"', seg)
            out.add("--" + (lm.group(1) if lm else field.replace("_", "-")))
    return out

mod = open("pkgs/id/crates/id-cli/src/cli/mod.rs").read()
world = open("pkgs/id/crates/id-cli/src/cli/world.rs").read()
srcflags = long_flags(struct_block(mod, "ServeArgs")) | long_flags(struct_block(world, "WorldRuntimeArgs"))

md = open("pkgs/id/book/reference/cli-serve.md").read()
# the serve table is the one containing --world-max-open; take rows from the
# first flag table up to the publish section
serve_part = md.split("id publish")[0]
doc = set(re.findall(r"^\| `(--[a-z0-9-]+)`", serve_part, re.M))
print("source=%d doc_rows=%d" % (len(srcflags), len(doc)))
missing = sorted(srcflags - doc)
print("missing_from_table:", missing)
if missing:
    sys.exit(1)
print("VERIFY_17666_OK")
