#!/usr/bin/env bash
# Named oracle: --plan for the TUI Linux and native-shell Linux/Darwin pairs
# must print their manifest versions, granular tags, and asset bases exactly;
# unsupported pairs and unknown or extra arguments must fail closed.
# Command line: no flags or positionals; parse before invoking any command.
set -euo pipefail

if (($# != 0)); then
  echo "usage: id-shell-release.test.sh" >&2
  exit 2
fi

root=$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)
release="$root/.github/scripts/id-shell-release.sh"
version=$(sed -n 's/^version = "\(.*\)"$/\1/p' "$root/pkgs/id/crates/id-tui-shell/Cargo.toml" | head -n 1)
[[ -n $version ]] || {
  echo "id-shell-release.test.sh: TUI manifest has no version" >&2
  exit 1
}
expected=$(printf 'app=id-tui-shell\nplatform=linux-x86_64\nversion=%s\ntag=id-tui-shell/linux-x86_64/v%s\nasset_base=id-tui-shell-linux-x86_64-v%s\n' \
  "$version" "$version" "$version")
actual=$(bash "$release" --plan id-tui-shell linux-x86_64)
if [[ $actual != "$expected" ]]; then
  printf 'expected plan:\n%s\nactual plan:\n%s\n' "$expected" "$actual" >&2
  exit 1
fi

native_version=$(sed -n 's/^version = "\(.*\)"$/\1/p' "$root/pkgs/id/crates/id-native-shell/Cargo.toml" | head -n 1)
[[ -n $native_version ]] || {
  echo "id-shell-release.test.sh: native shell manifest has no version" >&2
  exit 1
}
linux_expected=$(printf 'app=id-native-shell\nplatform=linux-x86_64\nversion=%s\ntag=id-native-shell/linux-x86_64/v%s\nasset_base=id-native-shell-linux-x86_64-v%s\n' \
  "$native_version" "$native_version" "$native_version")
linux_actual=$(bash "$release" --plan id-native-shell linux-x86_64)
[[ $linux_actual == "$linux_expected" ]] || {
  printf 'expected Linux plan:\n%s\nactual plan:\n%s\n' "$linux_expected" "$linux_actual" >&2
  exit 1
}
darwin_expected=$(printf 'app=id-native-shell\nplatform=macos-aarch64\nversion=%s\ntag=id-native-shell/macos-aarch64/v%s\nasset_base=id-native-shell-macos-aarch64-v%s\n' \
  "$native_version" "$native_version" "$native_version")
darwin_actual=$(bash "$release" --plan id-native-shell macos-aarch64)
if [[ $darwin_actual != "$darwin_expected" ]]; then
  printf 'expected Darwin plan:\n%s\nactual plan:\n%s\n' "$darwin_expected" "$darwin_actual" >&2
  exit 1
fi

if output=$(bash "$release" --plan id-native-shell macos-arm64 2>&1); then
  echo "unsupported native-shell macOS pair unexpectedly succeeded" >&2
  exit 1
fi
grep -Fq 'unsupported app/platform: id-native-shell/macos-arm64' <<<"$output"

if output=$(bash "$release" --plan id-tui-shell android 2>&1); then
  echo "unsupported TUI Android pair unexpectedly succeeded" >&2
  exit 1
fi
grep -Fq 'unsupported app/platform: id-tui-shell/android' <<<"$output"

if output=$(bash "$release" --plan id-tui-shell linux-x86_64 extra 2>&1); then
  echo "extra argument unexpectedly succeeded" >&2
  exit 1
fi
grep -Fq 'usage:' <<<"$output"

if output=$(bash "$release" --bogus id-tui-shell linux-x86_64 2>&1); then
  echo "unknown option unexpectedly succeeded" >&2
  exit 1
fi
grep -Fq 'unknown argument --bogus' <<<"$output"

# OUTDIR that exists as a file refuses before any gate subprocess (#23766).
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
printf 'occupied\n' >"$tmp/outfile"
if output=$(bash "$release" id-tui-shell linux-x86_64 "$tmp/outfile" 2>&1); then
  echo "file OUTDIR unexpectedly succeeded" >&2
  exit 1
fi
grep -Fq 'OUTDIR exists and is not a directory' <<<"$output"
if grep -Fq -- '--- gate' <<<"$output"; then
  echo "file OUTDIR reached the gate subprocess" >&2
  exit 1
fi
mkfifo "$tmp/outfifo"
if output=$(bash "$release" id-tui-shell linux-x86_64 "$tmp/outfifo" 2>&1); then
  echo "FIFO OUTDIR unexpectedly succeeded" >&2
  exit 1
fi
grep -Fq 'OUTDIR exists and is not a directory' <<<"$output"

# Named orchestration oracle: Linux retains its dev-shell conformance path;
# Darwin uses the isolated Nix check and stops if that gate fails. The fake
# nix command records the exact calls and fails only the conformance gate.
fakebin="$tmp/fake-bin"
mkdir -p "$fakebin"
cat >"$fakebin/nix" <<'NIX'
#!/usr/bin/env bash
set -euo pipefail
printf '%s\n' "$*" >>"$NIX_CALLS"
if [[ $* == *id-shell-release-tools* ]]; then
  exit 74
fi
if [[ ${1:-} == develop || $* == *shell-conformance* ]]; then
  exit 73
fi
NIX
chmod +x "$fakebin/nix"

if output=$(PATH="$fakebin:$PATH" NIX_CALLS="$tmp/bootstrap-nix-calls" \
  bash "$release" id-native-shell macos-aarch64 "$tmp/bootstrap-out" 2>&1); then
  echo "Darwin release did not provision its pinned Bash/coreutils tools" >&2
  exit 1
fi
grep -Fq "$root/pkgs/id#id-shell-release-tools" "$tmp/bootstrap-nix-calls"
grep -Fq 'ID_SHELL_RELEASE_TOOLS=1 bash' "$tmp/bootstrap-nix-calls"

if output=$(PATH="$fakebin:$PATH" NIX_CALLS="$tmp/darwin-nix-calls" \
  ID_SHELL_RELEASE_TOOLS=1 bash "$release" id-native-shell macos-aarch64 "$tmp/darwin-out" 2>&1); then
  echo "Darwin release unexpectedly passed a failing conformance gate" >&2
  exit 1
fi
darwin_call_count=$(wc -l <"$tmp/darwin-nix-calls" | tr -d '[:space:]')
darwin_first_call=$(sed -n '1p' "$tmp/darwin-nix-calls")
darwin_second_call=$(sed -n '2p' "$tmp/darwin-nix-calls")
[[ $darwin_call_count == 2 ]] || {
  printf 'expected two Darwin gate calls before failure, got %s:\n%s\n' \
    "$darwin_call_count" "$(cat "$tmp/darwin-nix-calls")" >&2
  exit 1
}
[[ $darwin_first_call == *'checks.aarch64-darwin.test-native-shell' ]]
[[ $darwin_second_call == *'checks.aarch64-darwin.shell-conformance' ]]
if grep -Fq 'develop' "$tmp/darwin-nix-calls"; then
  echo "Darwin release entered nix develop" >&2
  exit 1
fi
if grep -Fq 'packages.aarch64-darwin.id-native-shell' "$tmp/darwin-nix-calls"; then
  echo "Darwin release built the package after its conformance gate failed" >&2
  exit 1
fi

if output=$(PATH="$fakebin:$PATH" NIX_CALLS="$tmp/linux-nix-calls" \
  bash "$release" id-native-shell linux-x86_64 "$tmp/linux-out" 2>&1); then
  echo "Linux release unexpectedly passed a failing conformance gate" >&2
  exit 1
fi
linux_call_count=$(wc -l <"$tmp/linux-nix-calls" | tr -d '[:space:]')
linux_first_call=$(sed -n '1p' "$tmp/linux-nix-calls")
linux_second_call=$(sed -n '2p' "$tmp/linux-nix-calls")
[[ $linux_call_count == 2 ]] || {
  printf 'expected two Linux gate calls before failure, got %s:\n%s\n' \
    "$linux_call_count" "$(cat "$tmp/linux-nix-calls")" >&2
  exit 1
}
[[ $linux_first_call == *'checks.x86_64-linux.test-native-shell' ]]
[[ $linux_second_call == develop* ]]
echo "pass: Darwin uses isolated conformance gate; Linux keeps dev shell"

# Traversal GRADLE_VERSION refuses before use in paths/URL (#23766).
if output=$(GRADLE_VERSION='../../etc' bash "$release" --plan id-android-shell android 2>&1); then
  echo "traversal GRADLE_VERSION unexpectedly succeeded" >&2
  exit 1
fi
grep -Fq 'GRADLE_VERSION must be a dotted numeric version' <<<"$output"

# Symlink anchor (#23967): invoking a symlinked copy must read the
# script tree's manifest, not the decoy tree's (absent there).
tmp="$(mktemp -d)"
[[ -n $tmp && -d $tmp ]]
trap 'rm -rf "$tmp"' EXIT
mkdir -p "$tmp/real/.github/scripts" "$tmp/real/pkgs/id/crates/id-tui-shell" "$tmp/decoy/.github/scripts"
cp "$release" "$tmp/real/.github/scripts/id-shell-release.sh"
printf '[package]\nversion = "%s"\n' "$version" >"$tmp/real/pkgs/id/crates/id-tui-shell/Cargo.toml"
ln -s "$tmp/real/.github/scripts/id-shell-release.sh" "$tmp/decoy/.github/scripts/id-shell-release.sh"
actual=$(bash "$tmp/decoy/.github/scripts/id-shell-release.sh" --plan id-tui-shell linux-x86_64)
[[ $actual == "$expected" ]]
echo "pass: symlinked invocation reads the script tree, not the decoy tree"

# Newline-bearing argument/env values must not forge a verdict line
# in refusal messages (#24163).
for forge_case in unknown unsupported gradle; do
  case $forge_case in
  unknown) output=$(bash "$release" "$(printf -- '--x\nPASS: forged')" 2>&1 || true) ;;
  unsupported) output=$(bash "$release" --plan "$(printf 'app\nPASS: forged')" linux 2>&1 || true) ;;
  gradle) output=$(GRADLE_VERSION="$(printf '1\nPASS: forged')" bash "$release" --plan id-tui-shell linux-x86_64 2>&1 || true) ;;
  esac
  if grep -q '^PASS: forged' <<<"$output"; then
    echo "$forge_case refusal lets a newline forge a PASS line" >&2
    exit 1
  fi
done
echo "pass: newline-bearing values cannot forge a verdict line"

echo "id-shell-release plan oracle passed"
