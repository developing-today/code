#!/usr/bin/env python3
# Re-census for #17650: worlds-and-caps id-caps Public modules list vs
# crates/id-caps/src/lib.rs pub mod declarations. Oracle: sets are equal.
import re, sys

actual = set(re.findall(r"^\s*pub mod (\w+)", open("pkgs/id/crates/id-caps/src/lib.rs").read(), re.M))
md = open("pkgs/id/book/library/worlds-and-caps.md").read()
sec = md.split("## id-caps")[1].split("### The provider catalog")[0]
lst = sec.split("### Public modules")[1].split("The modules fall into families")[0]
doc = set(re.findall(r"`([a-z_][a-z0-9_]*)`", lst))
print("lib=%d list=%d" % (len(actual), len(doc)))
missing = sorted(actual - doc)
extra = sorted(doc - actual)
print("missing:", missing, "extra:", extra)
if missing or extra:
    sys.exit(1)
print("VERIFY_17650_OK")
