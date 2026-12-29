#!/usr/bin/env bash
# Print one build variant's cargo feature set from the single profile
# source (composition/variants.toml, S2 of #14056 / plan §7.4).
#
# Usage: variant-features.sh <web|lib> [--minus-defaults]
#   <variant>          the variant name in composition/variants.toml.
#   --minus-defaults   omit the root default features (for callers that
#                      build WITH cargo defaults on, e.g. a bare
#                      `cargo build --features ...`).
#
# Output: a comma-separated feature list on stdout (one terminating
# newline). With --minus-defaults the output MAY BE EMPTY (lib: its
# features equal the root defaults, #24074) — empty is success, not an
# error. Callers must therefore guard before passing --features,
# following scripts/build.sh, instead of interpolating blindly
# (`--features ""` is not the lib build):
#
#   feature_flags="$(variant-features.sh "$variant" --minus-defaults)"
#   if [[ -n "$feature_flags" ]]; then
#     cargo build --features "$feature_flags"
#   else
#     cargo build
#   fi
#
# Operator-script argument contract (#3352 / #10567): the whole command
# line is declared above; anything else is a usage error before any file
# read.
set -euo pipefail

usage() {
  echo "Usage: variant-features.sh <web|lib> [--minus-defaults]" >&2
}

if [[ $# -lt 1 || $# -gt 2 ]]; then
  usage
  echo "Error: expected 1 or 2 arguments, got $#" >&2
  exit 1
fi

variant="$1"
minus_defaults=false
if [[ $# -eq 2 ]]; then
  if [[ $2 != "--minus-defaults" ]]; then
    usage
    echo "Error: unknown option '$2'" >&2
    exit 1
  fi
  minus_defaults=true
fi

# Resolve symlinks before anchoring (#23949): dirname of the
# invocation path is the symlink's tree, not this script's tree, so a
# symlinked invocation would use the wrong tree.
script_path="$(readlink -f "$0")" || script_path=""
if [[ -z $script_path ]]; then
  echo "Error: cannot resolve script path: $0" >&2
  exit 1
fi
here="$(cd "$(dirname "$script_path")" && pwd)"
source_file="$here/../composition/variants.toml"
if [[ ! -f $source_file || -L $source_file ]]; then
  echo "Error: profile source not found or not a regular file: $source_file" >&2
  exit 1
fi

python3 -I - "$source_file" "$variant" "$minus_defaults" <<'PY'
import sys, tomllib
path, variant, minus = sys.argv[1], sys.argv[2], sys.argv[3] == "true"
import re

FEATURE = re.compile(r"[A-Za-z0-9_][A-Za-z0-9_-]*")


def refuse(message):
    print(f"Error: {message}", file=sys.stderr)
    sys.exit(1)


def feature_list(value, field):
    # A bare string is iterable: without this check `features = "serve"`
    # silently prints "s,e,r,v,e" and the caller builds the wrong set.
    if not isinstance(value, list) or not value:
        refuse(f"{field} must be a non-empty list of feature names")
    for item in value:
        if not isinstance(item, str) or FEATURE.fullmatch(item) is None:
            refuse(f"{field} contains an invalid feature name: {item!r}")
    if len(set(value)) != len(value):
        refuse(f"{field} contains duplicate feature names")
    return list(value)


try:
    with open(path, "rb") as f:
        data = tomllib.load(f)
except (OSError, tomllib.TOMLDecodeError) as error:
    refuse(f"cannot parse profile source {path}: {error}")
# Unknown keys are refused at every level (#23895): this file is the
# single profile source, so a typo that adds a key (`feature = [...]`
# beside `features`, `defaults` under [root], a stray top-level table)
# must fail loudly instead of being silently ignored.
unknown_top = sorted(set(data) - {"variant", "root"})
if unknown_top:
    refuse(f"unknown top-level keys in profile source: {unknown_top}")
variants = data.get("variant", {})
if not isinstance(variants, dict) or not variants:
    refuse("variant must be a non-empty table in the profile source")
for name, prof in variants.items():
    if not isinstance(prof, dict):
        refuse(f"variant '{name}' must be a table in the profile source")
    unknown = sorted(set(prof) - {"features", "description"})
    if unknown:
        refuse(f"variant '{name}' has unknown keys: {unknown}")
    if "description" in prof and not isinstance(prof["description"], str):
        refuse(f"variant '{name}' description must be a string")
    feature_list(prof.get("features"), f"variant '{name}' features")
root = data.get("root", {})
if not isinstance(root, dict):
    refuse("root must be a table in the profile source")
unknown_root = sorted(set(root) - {"default"})
if unknown_root:
    refuse(f"root has unknown keys: {unknown_root}")
# Validate root.default whenever root is present, not only under
# --minus-defaults, so a garbled root cannot hide behind a plain read.
default = feature_list(root.get("default"), "root default") if root else []
if variant not in variants:
    refuse(f"unknown variant '{variant}'; known: {sorted(variants)}")
features = feature_list(variants[variant].get("features"), f"variant '{variant}' features")
if minus:
    if not root:
        refuse("root default is required for --minus-defaults")
    features = [f for f in features if f not in default]
print(",".join(features))
PY
