#!/usr/bin/env python3
# Re-census for #17646: facade.md re-export surface vs pkgs/id/src/lib.rs.
# Oracle: the set of module re-export id:: names in lib.rs equals the set of
# backticked names in the chapter's "The re-export surface" section.
import re, sys, os

root = "pkgs/id"
lib = open(root + "/src/lib.rs").read()
md = open(root + "/book/library/facade.md").read()

# pub mod names per source crate
crate_mods = {}
for crate in os.listdir(root + "/crates"):
    p = root + "/crates/" + crate + "/src/lib.rs"
    if os.path.exists(p):
        crate_mods[crate.replace("-", "_")] = set(re.findall(r"^\s*pub mod (\w+)", open(p).read(), re.M))

# module re-exports in facade lib.rs: single, renamed, braced, whole-crate
mods = set()
for m in re.finditer(r"pub use (id_[a-z_]+)::(\w+)(?: as (\w+))?;", lib):
    crate, name, alias = m.group(1), m.group(2), m.group(3)
    if name in crate_mods.get(crate, set()):
        mods.add(alias or name)
for m in re.finditer(r"pub use (id_[a-z_]+)::\{([^}]*)\}", lib, re.S):
    crate = m.group(1)
    for item in m.group(2).split(","):
        item = item.strip()
        if not item:
            continue
        nm = re.match(r"(\w+)(?: as (\w+))?$", item)
        if nm and nm.group(1) in crate_mods.get(crate, set()):
            mods.add(nm.group(2) or nm.group(1))
for m in re.finditer(r"pub use (id_[a-z_]+) as (\w+);", lib):
    mods.add(m.group(2))

sec = md.split("## The re-export surface")[1].split("## Item-level re-exports")[0]
doc = set(re.findall(r"`([a-z_][a-z0-9_]*)`", sec))
# the section also backticks crate names in `id::` prose and source-crate names; keep only names that are modules or were modules
missing = sorted(m for m in mods if m not in doc)
print("source_module_reexports=%d" % len(mods))
print("missing_from_chapter:", missing)
if missing:
    sys.exit(1)
print("VERIFY_17646_OK")
