#!/usr/bin/env bash
# Regression test for scripts/build.sh variant handling (#6869).
#
# build.sh crashed for the `lib` variant before reaching cargo:
# needs_frontend was assigned only inside the web/assets Step 1 block
# but expanded unconditionally under `set -u`. This test runs all
# three variants of the real script in a fixture tree with a stubbed
# cargo, so a variant-specific unbound variable (or a variant quietly
# gaining/losing its cargo flags) fails here instead of in a just
# recipe.
# Usage: build-sh-test.sh
#   Accepts no positional arguments (operator-script argument contract,
#   #3352 / #10567): extra arguments are rejected before any fixture work.
set -euo pipefail

usage() {
  echo "Usage: build-sh-test.sh" >&2
}

if [[ $# -ne 0 ]]; then
  usage
  echo "Error: unaccounted argument(s): $*" >&2
  exit 1
fi

script="$(cd "$(dirname "$0")" && pwd)/build.sh"
self="$(cd "$(dirname "$0")" && pwd)/build-sh-test.sh"
tmp="$(mktemp -d)" || tmp=""
if [[ -z $tmp || ! -d $tmp ]]; then
  echo "build-sh-test: mktemp -d failed" >&2
  exit 1
fi
trap 'rm -rf "$tmp"' EXIT

mkdir -p "$tmp/bin" "$tmp/work/web/dist" "$tmp/work/src" "$tmp/work/crates" "$tmp/work/scripts" "$tmp/work/composition" \
  "$tmp/work/target/debug" "$tmp/work/target/release"
cp "$script" "$tmp/work/build.sh"
cp "$(dirname "$script")/variant-features.sh" "$tmp/work/scripts/variant-features.sh"
cp "$(dirname "$script")/../composition/variants.toml" "$tmp/work/composition/variants.toml"
chmod +x "$tmp/work/scripts/variant-features.sh"

# Stub cargo: record every invocation, produce nothing. build.sh
# touches the binary itself after a successful cargo run.
printf '#!%s\necho "cargo $@" >>"%s/cargo.log"\n' "${ID_TEST_FAKE_SH:-/bin/sh}" "$tmp" >"$tmp/bin/cargo"
chmod +x "$tmp/bin/cargo"
# Stub bun likewise: the future-manifest case below must observe the
# frontend rebuild decision without a real bun install.
printf '#!%s\necho "bun $@" >>"%s/bun.log"\n' "${ID_TEST_FAKE_SH:-/bin/sh}" "$tmp" >"$tmp/bin/bun"
chmod +x "$tmp/bin/bun"
export PATH="$tmp/bin:$PATH"

cd "$tmp/work"
# Fleet runners set CARGO_TARGET_DIR globally; keep the default-path cases
# below isolated, then set it explicitly in the shared-target case.
unset CARGO_TARGET_DIR
# An up-to-date manifest: the frontend step must stay a no-op so the
# web/assets controls never invoke bun.
printf '{"main.js":{}}\n' >web/dist/manifest.json
touch Cargo.toml Cargo.lock

fail() {
  echo "build-sh-test: FAIL: $1" >&2
  exit 1
}

# lib debug: must reach cargo with NO --features web and record the
# lib variant. (Pre-fix: exit 1, "needs_frontend: unbound variable",
# cargo never called.)
bash ./build.sh lib debug >lib.out 2>lib.err || {
  cat lib.err >&2
  fail "lib debug exited non-zero"
}
grep -qx 'cargo build' "$tmp/cargo.log" ||
  fail "lib debug did not invoke plain 'cargo build' (log: $(cat "$tmp/cargo.log" 2>/dev/null || echo none))"
[ "$(cat target/.build-variant)" = "lib" ] ||
  fail "lib debug did not write 'lib' to target/.build-variant"

# lib release: same contract on the release paths.
bash ./build.sh lib release >libr.out 2>libr.err || {
  cat libr.err >&2
  fail "lib release exited non-zero"
}
grep -qx 'cargo build --release' "$tmp/cargo.log" ||
  fail "lib release did not invoke 'cargo build --release'"
[ "$(cat target/.build-variant-release)" = "lib" ] ||
  fail "lib release did not write 'lib' to target/.build-variant-release"

# assets control: exits 0 and never invokes cargo.
before="$(wc -l <"$tmp/cargo.log")"
bash ./build.sh assets >assets.out 2>&1 ||
  fail "assets exited non-zero"
after="$(wc -l <"$tmp/cargo.log")"
[ "$before" = "$after" ] || fail "assets invoked cargo"

# web control: still invokes cargo with the generated web feature set and records
# the web variant (the variant mismatch with the lib build above is
# what must trigger the rebuild).
bash ./build.sh web debug >web.out 2>web.err || {
  cat web.err >&2
  fail "web debug exited non-zero"
}
grep -qx 'cargo build --features web,ssh' "$tmp/cargo.log" ||
  fail "web debug did not invoke 'cargo build --features web,ssh'"
[ "$(cat target/.build-variant)" = "web" ] ||
  fail "web debug did not write 'web' to target/.build-variant"

# ── Disturbed-marker cases (#6883) ──────────────────────────────────
# The marker is the only variant evidence for the binary at the shared
# target/debug/id path. A missing, empty, or garbage marker must force
# a rebuild of the requested variant — never an "up to date" verdict on
# a binary that may be the other variant. (Pre-fix: all three cases
# printed "up to date" and never invoked cargo.)

# Missing marker: delete it, request lib — cargo must run with the lib
# flags and the marker must be rewritten as 'lib'.
rm target/.build-variant
bash ./build.sh lib debug >missing.out 2>missing.err || {
  cat missing.err >&2
  fail "missing-marker lib debug exited non-zero"
}
[ "$(tail -n 1 "$tmp/cargo.log")" = "cargo build" ] ||
  fail "missing marker did not force a lib rebuild (log tail: $(tail -n 1 "$tmp/cargo.log"))"
[ "$(cat target/.build-variant)" = "lib" ] ||
  fail "missing-marker rebuild did not rewrite the marker as 'lib'"

# Empty marker (the interrupted-build state): truncate it, request
# web — cargo must run with the generated web feature set, marker rewritten as 'web'.
: >target/.build-variant
bash ./build.sh web debug >empty.out 2>empty.err || {
  cat empty.err >&2
  fail "empty-marker web debug exited non-zero"
}
[ "$(tail -n 1 "$tmp/cargo.log")" = "cargo build --features web,ssh" ] ||
  fail "empty marker did not force a web rebuild (log tail: $(tail -n 1 "$tmp/cargo.log"))"
[ "$(cat target/.build-variant)" = "web" ] ||
  fail "empty-marker rebuild did not rewrite the marker as 'web'"

# Garbage marker: content that is neither variant, request lib — cargo
# must run with the lib flags, marker rewritten as 'lib'.
printf 'banana\n' >target/.build-variant
bash ./build.sh lib debug >garbage.out 2>garbage.err || {
  cat garbage.err >&2
  fail "garbage-marker lib debug exited non-zero"
}
[ "$(tail -n 1 "$tmp/cargo.log")" = "cargo build" ] ||
  fail "garbage marker did not force a lib rebuild (log tail: $(tail -n 1 "$tmp/cargo.log"))"
[ "$(cat target/.build-variant)" = "lib" ] ||
  fail "garbage-marker rebuild did not rewrite the marker as 'lib'"

# Exact-match control: with the marker intact and matching, an
# immediate re-run of the same variant takes the up-to-date path and
# does NOT invoke cargo (the other side of the #6883 rule).
before="$(wc -l <"$tmp/cargo.log")"
bash ./build.sh lib debug >uptodate.out 2>uptodate.err || {
  cat uptodate.err >&2
  fail "exact-match lib debug exited non-zero"
}
after="$(wc -l <"$tmp/cargo.log")"
[ "$before" = "$after" ] ||
  fail "exact-match marker wrongly forced a rebuild (cargo invoked)"
grep -q 'up to date' uptodate.out ||
  fail "exact-match re-run did not report 'up to date'"

# ── Argument contract (#10501) ──────────────────────────────────────
# Extra positional arguments must be rejected before any frontend or
# Rust build work, with usage on stderr and non-zero exit.
before="$(wc -l <"$tmp/cargo.log")"
if bash ./build.sh lib debug extra >extra.out 2>extra.err; then
  fail "extra argument was accepted"
fi
after="$(wc -l <"$tmp/cargo.log")"
[ "$before" = "$after" ] || fail "extra argument invoked cargo"
grep -q 'Usage: build.sh \[variant\] \[profile\]' extra.err ||
  fail "extra argument did not print usage"
grep -q 'unaccounted argument' extra.err ||
  fail "extra argument did not report unaccounted argument"

# Empty variant/profile arguments must be refused, not silently
# defaulted to web/debug (a caller expanding an unset variable would
# otherwise build the wrong variant). Cargo must not run.
before="$(wc -l <"$tmp/cargo.log")"
if bash ./build.sh "" debug >emptyvariant.out 2>emptyvariant.err; then
  fail "empty variant argument was accepted (silently defaulted)"
fi
grep -q "variant must be" emptyvariant.err ||
  fail "empty variant did not report the variant error"
if bash ./build.sh lib "" >emptyprofile.out 2>emptyprofile.err; then
  fail "empty profile argument was accepted (silently defaulted)"
fi
grep -q "profile must be" emptyprofile.err ||
  fail "empty profile did not report the profile error"
after="$(wc -l <"$tmp/cargo.log")"
[ "$before" = "$after" ] || fail "empty variant/profile invoked cargo"

# ── Own argument contract (#10567) ────────────────────────────────────
# This script takes no arguments either: a copy invoked with an extra
# argument must be rejected (exit 1, usage + unaccounted-argument on
# stderr) before any fixture work. TMPDIR is pointed at a fresh dir so
# a broken preflight would leave its mktemp tree behind as evidence.
mkdir -p "$tmp/selfcheck-empty"
cp "$self" "$tmp/selfcheck.sh"
rc=0
TMPDIR="$tmp/selfcheck-empty" bash "$tmp/selfcheck.sh" extra >"$tmp/selfcheck.out" 2>"$tmp/selfcheck.err" || rc=$?
[ "$rc" -eq 1 ] || fail "own extra argument exited $rc instead of 1"
grep -q 'Usage: build-sh-test.sh' "$tmp/selfcheck.err" ||
  fail "own extra argument did not print usage"
grep -q 'unaccounted argument' "$tmp/selfcheck.err" ||
  fail "own extra argument did not report unaccounted argument"
if [ -n "$(ls -A "$tmp/selfcheck-empty")" ]; then
  fail "own extra argument did fixture work before rejection"
fi

# ── Shared target path ──────────────────────────────────────────────
# fleet shell --build sets CARGO_TARGET_DIR to a broker lease. The helper
# must inspect and mark the binary there rather than a stale local target/.
shared="$tmp/shared-target"
mkdir -p "$shared/debug" "$shared/release"
rm -f target/debug/id
before="$(wc -l <"$tmp/cargo.log")"
CARGO_TARGET_DIR="$shared" bash ./build.sh lib debug >shared.out 2>shared.err || {
  cat shared.err >&2
  fail "shared-target lib debug exited non-zero"
}
after="$(wc -l <"$tmp/cargo.log")"
[ "$after" -eq "$((before + 1))" ] ||
  fail "shared target did not invoke cargo exactly once"
[ -f "$shared/debug/id" ] ||
  fail "shared target did not place the binary under CARGO_TARGET_DIR"
[ "$(cat "$shared/.build-variant")" = "lib" ] ||
  fail "shared target did not place the variant marker under CARGO_TARGET_DIR"
[ ! -e target/debug/id ] ||
  fail "shared target unexpectedly wrote a local target/debug/id"

# Exact match on the leased target must still avoid recompiling.
before="$after"
CARGO_TARGET_DIR="$shared" bash ./build.sh lib debug >shared-uptodate.out 2>shared-uptodate.err || {
  cat shared-uptodate.err >&2
  fail "shared-target exact match exited non-zero"
}
after="$(wc -l <"$tmp/cargo.log")"
[ "$before" = "$after" ] ||
  fail "shared-target exact match invoked cargo"
grep -q 'up to date' shared-uptodate.out ||
  fail "shared-target exact match did not report 'up to date'"

# ── Boundary cases (#23832) ───────────────────────────────────────
# Explicitly empty CARGO_TARGET_DIR refuses instead of defaulting.
before="$(wc -l <"$tmp/cargo.log")"
if CARGO_TARGET_DIR='' bash ./build.sh lib debug >emptytarget.out 2>emptytarget.err; then
  fail "empty CARGO_TARGET_DIR was accepted (silently defaulted)"
fi
grep -q 'CARGO_TARGET_DIR is set but empty' emptytarget.err ||
  fail "empty CARGO_TARGET_DIR did not report the error"
after="$(wc -l <"$tmp/cargo.log")"
[ "$before" = "$after" ] || fail "empty CARGO_TARGET_DIR invoked cargo"

# Wrong-CWD tree: a binary plus matching marker under a directory
# with no source tree must refuse, not certify "up to date" on a
# scan that never saw a source file.
mkdir -p "$tmp/elsewhere/target/debug"
: >"$tmp/elsewhere/target/debug/id"
printf 'lib\n' >"$tmp/elsewhere/target/.build-variant"
before="$(wc -l <"$tmp/cargo.log")"
if (cd "$tmp/elsewhere" && bash "$tmp/work/build.sh" lib debug) >elsewhere.out 2>elsewhere.err; then
  fail "missing source tree was certified up to date"
fi
grep -q 'expected Cargo.toml' elsewhere.err ||
  fail "missing source tree did not name the missing marker (err: $(cat elsewhere.err))"
after="$(wc -l <"$tmp/cargo.log")"
[ "$before" = "$after" ] || fail "missing source tree invoked cargo"

# Future-dated binary: rebuild the local lib binary first (the shared
# case removed it), then date it a day ahead — the next run must
# rebuild instead of trusting a binary newer than every real edit.
bash ./build.sh lib debug >future-prep.out 2>future-prep.err || {
  cat future-prep.err >&2
  fail "future-binary prep lib debug exited non-zero"
}
touch -d '+1 day' target/debug/id
before="$(wc -l <"$tmp/cargo.log")"
bash ./build.sh lib debug >future.out 2>future.err || {
  cat future.err >&2
  fail "future-dated binary lib debug exited non-zero"
}
after="$(wc -l <"$tmp/cargo.log")"
[ "$after" -eq "$((before + 1))" ] ||
  fail "future-dated binary was certified up to date (cargo not invoked)"
grep -q 'future-dated' future.out ||
  fail "future-dated binary did not report the future date"

# Future-dated manifest: assets must rebuild the frontend (bun stub
# observes it) instead of trusting the manifest forever.
touch -d '+1 day' web/dist/manifest.json
: >"$tmp/bun.log"
bash ./build.sh assets >future-manifest.out 2>future-manifest.err || {
  cat future-manifest.err >&2
  fail "future-dated manifest assets exited non-zero"
}
grep -q 'bun install' "$tmp/bun.log" ||
  fail "future-dated manifest was certified up to date (bun not invoked)"
touch web/dist/manifest.json

# Newline source filename: age every scanned input, confirm the
# up-to-date control, then add a newline-named .rs file — its edit
# must invalidate the cache, not split into two nonexistent paths.
touch -d '2 hours ago' Cargo.toml Cargo.lock target/debug/id
find crates -type f -exec touch -d '2 hours ago' {} +
before="$(wc -l <"$tmp/cargo.log")"
bash ./build.sh lib debug >newline-control.out 2>newline-control.err || {
  cat newline-control.err >&2
  fail "newline control lib debug exited non-zero"
}
after="$(wc -l <"$tmp/cargo.log")"
[ "$before" = "$after" ] || fail "aged-tree control wrongly forced a rebuild"
: >"$(printf 'src/a\nb.rs')"
bash ./build.sh lib debug >newline.out 2>newline.err || {
  cat newline.err >&2
  fail "newline-source lib debug exited non-zero"
}
after="$(wc -l <"$tmp/cargo.log")"
[ "$after" -eq "$((before + 1))" ] ||
  fail "newline-named source did not invalidate the cache"
rm "$(printf 'src/a\nb.rs')"

# ── Teardown: manifest/source rebuild path (#6883/#6869 fixed form) ─
# Not part of the arg-contract case; keep the file ending stable.
# Empty mktemp output (#24253): a stub mktemp printing nothing
# (exit 0) must fail closed naming mktemp, never deriving
# root-anchored fixture paths from an empty tmp.
empty_mktemp_bin="$tmp/empty-mktemp-bin"
mkdir -p "$empty_mktemp_bin"
printf '#!/usr/bin/env bash\nexit 0\n' >"$empty_mktemp_bin/mktemp"
chmod +x "$empty_mktemp_bin/mktemp"
if PATH="$empty_mktemp_bin:$PATH" bash "$self" \
  >"$tmp/empty-mktemp.out" 2>&1; then
  echo "FAIL: empty mktemp output unexpectedly succeeded" >&2
  exit 1
fi
if ! grep -q 'mktemp' "$tmp/empty-mktemp.out"; then
  cat "$tmp/empty-mktemp.out" >&2
  echo "FAIL: empty mktemp failure did not name mktemp" >&2
  exit 1
fi

echo "build-sh tests passed"
