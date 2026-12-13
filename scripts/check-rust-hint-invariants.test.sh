#!/usr/bin/env bash
# Contract test for check-rust-hint-invariants.sh (#24687): unchecked
# hint calls need a // SAFETY: proof + benchmark justification, and
# black_box is barred from cryptographic/constant-time contexts.
set -euo pipefail
unset GIT_DIR GIT_WORK_TREE GIT_INDEX_FILE GIT_OBJECT_DIRECTORY \
  GIT_ALTERNATE_OBJECT_DIRECTORIES GIT_COMMON_DIR
source_script="$(cd "$(dirname "$0")" && pwd)/check-rust-hint-invariants.sh"
tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT
mkdir -p "$tmp/crates/demo/src" "$tmp/crates/demo/benches"
git -C "$tmp" init -q -b main

# Clean fixture: documented unchecked call + benchmark black_box.
cat > "$tmp/crates/demo/src/lib.rs" <<'RS'
// SAFETY: index was bounds-checked above; benchmark: hint_invariants
// micro-benchmark shows the checked form costs 4% on the hot loop.
pub unsafe fn get(v: &[u8], i: usize) -> u8 { unsafe { *v.get_unchecked(i) } }
pub fn f(v: &[u8]) -> u8 {
    // SAFETY: len is 4 by construction; benchmark justification in
    // benches/hint.rs (checked form regresses throughput).
    unsafe { std::hint::assert_unchecked(v.len() == 4) };
    v[0]
}
RS
cat > "$tmp/crates/demo/benches/hint.rs" <<'RS'
fn main() { let x = std::hint::black_box(41); assert_eq!(x + 1, 42); }
RS
(cd "$tmp" && bash "$source_script" >/dev/null)

# Undocumented unchecked call must fail.
cat > "$tmp/crates/demo/src/lib.rs" <<'RS'
pub fn f() { unsafe { std::hint::unreachable_unchecked() } }
RS
if (cd "$tmp" && bash "$source_script" >/dev/null 2>&1); then
  echo "unexpected success: undocumented unreachable_unchecked" >&2; exit 1
fi

# SAFETY without benchmark justification must fail.
cat > "$tmp/crates/demo/src/lib.rs" <<'RS'
pub fn f() {
    // SAFETY: len is 4 by construction.
    unsafe { std::hint::assert_unchecked(true) };
}
RS
if (cd "$tmp" && bash "$source_script" >/dev/null 2>&1); then
  echo "unexpected success: SAFETY without benchmark justification" >&2; exit 1
fi

# black_box in a cryptographic context must fail.
rm "$tmp/crates/demo/src/lib.rs"
mkdir -p "$tmp/crates/acme-crypto/src"
cat > "$tmp/crates/acme-crypto/src/lib.rs" <<'RS'
pub fn mask(x: u8) -> u8 { std::hint::black_box(x) }
RS
if (cd "$tmp" && bash "$source_script" >/dev/null 2>&1); then
  echo "unexpected success: black_box in crypto context" >&2; exit 1
fi

# Extra argument is a usage error (exit 2).
if bash "$source_script" extra >/dev/null 2>&1; then
  echo "unexpected success: extra argument" >&2; exit 1
fi
echo "PASS: check-rust-hint-invariants contract test"
