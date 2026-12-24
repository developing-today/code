#!/usr/bin/env bash
# Safe regression test for generated root Nix app recipe dispatch.
# Usage: test-root-generated-app-dispatch.sh
set -euo pipefail

if [[ $# -ne 0 ]]; then
  echo "Usage: $(basename "$0")" >&2
  exit 2
fi

root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
just_bin="$(command -v just)"
tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT
mkdir -p "$tmp/bin"
cat >"$tmp/bin/just" <<'EOF'
#!/usr/bin/env bash
set -euo pipefail
printf '%s\n' "$*" >>"$JUST_DISPATCH_LOG"
EOF
chmod +x "$tmp/bin/just"
export JUST_DISPATCH_LOG="$tmp/dispatch.log"

check_dispatch() {
  local recipe="$1" expected="$2"
  shift 2
  : >"$JUST_DISPATCH_LOG"
  (cd "$root" && PATH="$tmp/bin:$PATH" "$just_bin" "$recipe" "$@")
  if ! grep -Fxq -- "$expected" "$JUST_DISPATCH_LOG"; then
    echo "expected root recipe $recipe to dispatch: $expected" >&2
    cat "$JUST_DISPATCH_LOG" >&2
    exit 1
  fi
}

# Oracle: every public recipe admitted by lib/default.nix exists at root.
python3 -I -c '
import json, sys
with open(sys.argv[1]) as source:
    recipes = json.load(source)["recipes"]
for name, recipe in recipes.items():
    if name != "default" and not recipe.get("private", False):
        print(name)
' "$root/just-recipes.json" >"$tmp/recipes"
while IFS= read -r recipe; do
  "$just_bin" --justfile "$root/justfile" --show "$recipe" >/dev/null
done <"$tmp/recipes"

# Oracle: the two root entry points forward the exact module and shard args.
check_dispatch crash-gate '--justfile pkgs/id/justfile crash-gate'
check_dispatch test-shard-sandbox '--justfile pkgs/id/justfile test-shard-sandbox 0 4' 0 4

echo 'root generated app dispatch tests passed'
