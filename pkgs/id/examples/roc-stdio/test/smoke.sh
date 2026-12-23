#!/usr/bin/env bash
# End-to-end smoke test for `pkgs/id/examples/roc-stdio/`.
# Verifies the native x64musl stdio boundary in ../platform.roc and
# ../host/src/stdio_host.zig (`roc_init`, `roc_update`, `roc_view`),
# distinct from ../../roc-world/ABI.md and ../../roc-web-wasm/ABI.md.
#
# 1. Stages static musl link pieces & builds `targets/x64musl/libhost.a`.
# 2. Compiles a pure Roc stdio app in `mktemp -d` importing `Line`, `Layout`,
#    `Qr`, and `Pdf` via `roc build --target=x64musl`.
# 3. Drives the compiled static native binary over stdin/stdout with interactive
#    line commands (including ESC-laden input and an intentional guest ESC test).
# 4. Verifies expected outputs for Line, Layout, Qr, and Pdf AND asserts ZERO
#    `0x1B` bytes anywhere in stdout.

set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
STDIO_DIR="$(cd "$SCRIPT_DIR/.." && pwd)"
ID_DIR="$(cd "$STDIO_DIR/../.." && pwd)"

ROC="${ROC:-roc}"
PYTHON="${PYTHON:-python3}"

echo "[1/5] Building roc-stdio x64musl host..."
bash "$STDIO_DIR/build-host.sh"

SCRATCH="$(mktemp -d)"
trap 'rm -rf "$SCRATCH"' EXIT

REL_PF="$(realpath --relative-to="$SCRATCH" "$STDIO_DIR/platform.roc")"
REL_WORLD="$(realpath --relative-to="$SCRATCH" "$ID_DIR/examples/roc-world/package.roc")"
REL_LAYOUT="$(realpath --relative-to="$SCRATCH" "$ID_DIR/packages/id-layout/package.roc")"
REL_QR="$(realpath --relative-to="$SCRATCH" "$ID_DIR/packages/id-qr/package.roc")"
REL_PDF="$(realpath --relative-to="$SCRATCH" "$ID_DIR/packages/id-pdf/package.roc")"

cat > "$SCRATCH/main.roc" <<ROC
app [program] {
    pf: platform "$REL_PF",
    world: "$REL_WORLD",
    layout: "$REL_LAYOUT",
    qr: "$REL_QR",
    pdf: "$REL_PDF",
}

import world.Line
import layout.Layout
import qr.Qr
import pdf.Pdf

Model := { reply : Str, turns : U64 }

program = { init, update, view }

init : U64 -> Model
init = |_seed| { reply: "READY", turns: 0 }

update : Model, Str -> Model
update = |model, raw_line| {
    cmd = Line.parse_line(raw_line)
    next_turns = model.turns + 1
    out = match cmd.command {
        "echo" => {
            arg0 = Line.arg(cmd, 0) ?? ""
            mode = Line.param(cmd, "mode") ?? "none"
            Line.format_line("ECHO:\${arg0}:mode=\${mode}")
        }
        "layout" => {
            name = Line.arg(cmd, 0) ?? "single"
            match Layout.preset(name) {
                Ok(node) => {
                    slots = Layout.solve(node, { x: 0.U32, y: 0.U32, width: 120.U32, height: 40.U32 })
                    sm_pages = Layout.split_for_breakpoint(node, SM)
                    "LAYOUT:\${name}:slots=\${U64.to_str(List.len(slots))}:sm_pages=\${U64.to_str(List.len(sm_pages))}"
                }
                Err(_) => "LAYOUT:ERR"
            }
        }
        "qr" => {
            payload = Line.arg(cmd, 0) ?? "hello"
            match Qr.encode(payload, M) {
                Ok(code) => {
                    rt = match Qr.decode_matrix(code.modules, code.size) {
                        Ok(s) => s
                        Err(_) => "DECODE_ERR"
                    }
                    hb = Qr.to_halfblock(code)
                    has_block = if Str.contains(hb, "\u(2588)") { "yes" } else { "no" }
                    "QR:v\${U8.to_str(code.version)}:decoded=\${rt}:halfblock=\${has_block}"
                }
                Err(_) => "QR:ERR"
            }
        }
        "pdf" => {
            title = Line.arg(cmd, 0) ?? "Doc"
            d = Pdf.doc(title, [
                Pdf.heading(2, "Native Section"),
                Pdf.paragraph("Rendered natively via roc-stdio."),
                Pdf.table(["ColA", "ColB"], [["1", "2"]]),
            ])
            s = Pdf.render_str(d)
            ok_head = if Str.starts_with(s, "%PDF-1.4\n") { "yes" } else { "no" }
            ok_eof = if Str.ends_with(s, "%%EOF\n") { "yes" } else { "no" }
            "PDF:head=\${ok_head}:eof=\${ok_eof}:bytes=\${U64.to_str(Str.count_utf8_bytes(s))}"
        }
        "raw_esc" => "\u(1b)[31;1mHOST_STRIPPED\u(1b)[0m\u(1b)]0;title\u(07)_OK"
        "c1_csi" => "PRE_\u(9b)31mSTRIPPED_FLÛTE_děkuji_cześć_Λfoo_Лондон_Û31mred_♛┛🚀"
        "c1_osc" => "OSC_\u(9d)OK_\u(80)\u(90)\u(9f)END"
        _ => "UNKNOWN:\${cmd.command}"
    }
    { reply: out, turns: next_turns }
}

view : Model -> Str
view = |model| "T\${U64.to_str(model.turns)}|\${model.reply}"
ROC

echo "[2/5] Compiling native x64musl smoke binary and demo/roc-stdio-demo..."
"$ROC" build "$SCRATCH/main.roc" --target=x64musl --output="$SCRATCH/stdio-smoke"
file "$SCRATCH/stdio-smoke"
bash "$STDIO_DIR/demo/build.sh"

echo "[3/5] Driving native stdio binary (ID_DISPLAY=text, C1 CSI/OSC stripping, 2/3/4-byte UTF-8 preservation)..."
printf '/echo \033[31mred\033[0m mode=safe\r\n/layout id_default_home\n/qr HELLO\n/pdf Report\n/raw_esc\n/c1_csi\n/c1_osc' \
    | ID_DISPLAY=text "$SCRATCH/stdio-smoke" > "$SCRATCH/stdout.bin"

"$PYTHON" - "$SCRATCH/stdout.bin" <<'PY'
import sys

data = open(sys.argv[1], "rb").read()
assert b"\x1b" not in data, f"FAIL: found 0x1B ESC byte in stdout: {data!r}"
assert b"\xc2\x9b" not in data, f"FAIL: found UTF-8 C1 CSI (0xC2 0x9B) in stdout: {data!r}"
assert b"\xc2\x9d" not in data, f"FAIL: found UTF-8 C1 OSC (0xC2 0x9D) in stdout: {data!r}"

decoded = data.decode("utf-8")
assert not any(0x80 <= ord(ch) <= 0x9F for ch in decoded), f"FAIL: found C1 control codepoint in stdout: {decoded!r}"

lines = decoded.splitlines()
print("Captured stdout lines:")
for ln in lines:
    print("  ", ln)

assert len(lines) == 8, f"expected 8 lines (init + 7 commands incl. final EOF line), got {len(lines)}"
assert lines[0] == "T0|READY", lines[0]
assert lines[1] == "T1|ECHO:red:mode=safe", lines[1]
assert lines[2] == "T2|LAYOUT:id_default_home:slots=5:sm_pages=5", lines[2]
assert lines[3] == "T3|QR:v1:decoded=HELLO:halfblock=yes", lines[3]
assert lines[4].startswith("T4|PDF:head=yes:eof=yes:bytes="), lines[4]
pdf_bytes = int(lines[4].split("bytes=")[1])
assert pdf_bytes > 500, f"unexpectedly small PDF: {pdf_bytes}"
assert lines[5] == "T5|HOST_STRIPPED_OK", lines[5]
assert lines[6] == "T6|PRE_STRIPPED_FLÛTE_děkuji_cześć_Λfoo_Лондон_Û31mred_♛┛🚀", lines[6]
assert lines[7] == "T7|OSC_OK_END", lines[7]
print("PASS: roc-stdio smoke binary passed with ZERO 0x1B/C1 bytes and 2/3/4-byte UTF-8 preserved!")
PY

echo "[4/5] Verifying ID_DISPLAY fail-closed refusal and demo/roc-stdio-demo..."
DEMO_BIN="$STDIO_DIR/demo/roc-stdio-demo"

# 4a. Invalid ID_DISPLAY must fail closed with non-zero exit, canonical stderr, zero stdout, and no input echo
set +e
printf 'quit\n' | ID_DISPLAY=bogus_mode_xyz "$DEMO_BIN" > "$SCRATCH/bad.out" 2> "$SCRATCH/bad.err"
BAD_RC=$?
set -e

"$PYTHON" - "$BAD_RC" "$SCRATCH/bad.out" "$SCRATCH/bad.err" <<'PY'
import sys

rc = int(sys.argv[1])
out = open(sys.argv[2], "rb").read()
err = open(sys.argv[3], "rb").read()
assert rc != 0, f"expected non-zero exit code on invalid ID_DISPLAY, got {rc}"
assert out == b"", f"expected zero stdout on invalid ID_DISPLAY, got {out!r}"
assert err == b"world: ID_DISPLAY must be one of: auto, alternate, primary, text\r\n", f"unexpected stderr: {err!r}"
assert b"bogus_mode_xyz" not in err, f"refusal message must never echo client input: {err!r}"
print(f"PASS: invalid ID_DISPLAY rejected with exit={rc} and canonical stderr!")
PY

# 4b. demo/roc-stdio-demo under ID_DISPLAY=text (2/3/4-byte UTF-8 + padded quit -> BYE + exit 0)
printf 'hello world ♛┛🚀\nFLÛTE děkuji cześć Λfoo Лондон\nÛ31mred\n  quit  \n' \
    | ID_DISPLAY=text "$DEMO_BIN" > "$SCRATCH/demo.out"
"$PYTHON" - "$SCRATCH/demo.out" <<'PY'
import sys

data = open(sys.argv[1], "rb").read()
assert b"\x1b" not in data, f"FAIL: found 0x1B in demo stdout: {data!r}"
assert b"\xc2\x9b" not in data, f"FAIL: found C1 CSI in demo stdout: {data!r}"
assert b"\xc2\x9d" not in data, f"FAIL: found C1 OSC in demo stdout: {data!r}"
decoded = data.decode("utf-8")
assert not any(0x80 <= ord(ch) <= 0x9F for ch in decoded), f"FAIL: found C1 control in demo stdout: {decoded!r}"
lines = decoded.splitlines()
assert lines == [
    "READY mode=text",
    "ACK: hello world ♛┛🚀",
    "ACK: FLÛTE děkuji cześć Λfoo Лондон",
    "ACK: Û31mred",
    "BYE",
], f"unexpected demo output: {lines!r}"
print("PASS: roc-stdio-demo passed READY mode=text / ACK 2/3/4-byte UTF-8 / padded quit BYE with ZERO ESC bytes!")
PY

echo "[5/5] Verifying raw-echo RFC 3629 UTF-8 soundness and C1 CSI smuggling defense..."
cat > "$SCRATCH/raw_echo.roc" <<ROC
app [program] {
    pf: platform "$REL_PF",
}

Model := { line : Str }

program = { init, update, view }

init : U64 -> Model
init = |_seed| { line: "READY" }

update : Model, Str -> Model
update = |_model, raw_line| { line: "ECHO:\${raw_line}" }

view : Model -> Str
view = |model| model.line
ROC

"$ROC" build "$SCRATCH/raw_echo.roc" --target=x64musl --output="$SCRATCH/raw-echo"

"$PYTHON" - "$SCRATCH/raw-echo" <<'PY'
import subprocess
import sys

bin_path = sys.argv[1]

def scan_rfc3629_escapes(buf: bytes):
    """Exact RFC 3629 UTF-8 + ESC/C1-CSI scanner matching E2E assertions.mjs."""
    hits = []
    i = 0
    n = len(buf)
    while i < n:
        b = buf[i]
        if b == 0x1B:
            hits.append((i, "ESC_0x1B"))
            i += 1
            continue
        if b < 0x80:
            i += 1
            continue
        if 0xC2 <= b <= 0xDF and i + 1 < n and (buf[i + 1] & 0xC0) == 0x80:
            if b == 0xC2 and buf[i + 1] == 0x9B:
                hits.append((i, "C1_CSI_UTF8"))
            i += 2
            continue
        if 0xE0 <= b <= 0xEF and i + 2 < n:
            b1, b2 = buf[i + 1], buf[i + 2]
            b1_ok = (0xA0 <= b1 <= 0xBF) if b == 0xE0 else ((0x80 <= b1 <= 0x9F) if b == 0xED else (0x80 <= b1 <= 0xBF))
            if b1_ok and (b2 & 0xC0) == 0x80:
                i += 3
                continue
        if 0xF0 <= b <= 0xF4 and i + 3 < n:
            b1, b2, b3 = buf[i + 1], buf[i + 2], buf[i + 3]
            b1_ok = (0x90 <= b1 <= 0xBF) if b == 0xF0 else ((0x80 <= b1 <= 0x8F) if b == 0xF4 else (0x80 <= b1 <= 0xBF))
            if b1_ok and (b2 & 0xC0) == 0x80 and (b3 & 0xC0) == 0x80:
                i += 4
                continue
        if b == 0x9B:
            hits.append((i, "C1_CSI_RAW"))
        i += 1
    return hits

cases = [
    ("overlong-3b-E0-80-9B", b"\xe0\x80\x9b31mX\n", None),
    ("surrogate-3b-ED-A0-9B", b"\xed\xa0\x9b31mX\n", None),
    ("overlong-4b-F0-80-80-9B", b"\xf0\x80\x80\x9b31mX\n", None),
    ("above-max-4b-F4-90-80-9B", b"\xf4\x90\x80\x9b31mX\n", None),
    ("raw-invalid-FF-FE", b"\xff\xfeA\n", "ECHO:\ufffd\ufffdA"),
    ("utf8-c1-csi", b"\xc2\x9b31mX\n", "ECHO:X"),
    ("ansi-esc-csi", b"\x1b[31mX\n", "ECHO:X"),
    ("valid-2-3-4-utf8", "ÛΛЛ♛┛🚀\n".encode("utf-8"), "ECHO:ÛΛЛ♛┛🚀"),
]

for name, payload, expected_line in cases:
    proc = subprocess.run(
        [bin_path],
        input=payload,
        env={"ID_DISPLAY": "text"},
        capture_output=True,
        check=False,
    )
    assert proc.returncode == 0, f"{name}: unexpected rc={proc.returncode} stderr={proc.stderr!r}"
    out = proc.stdout
    hits = scan_rfc3629_escapes(out)
    assert not hits, f"{name}: found escape hits {hits!r} in stdout={out.hex()}"
    assert b"\x1b" not in out, f"{name}: raw 0x1B leaked in {out.hex()}"
    assert b"\xff" not in out and b"\xfe" not in out, f"{name}: raw 0xFF/0xFE leaked in {out.hex()}"
    decoded = out.decode("utf-8")  # strictly asserts valid RFC 3629 UTF-8
    assert not any(0x80 <= ord(ch) <= 0x9F for ch in decoded), f"{name}: C1 control leaked in {decoded!r}"
    lines = decoded.splitlines()
    assert len(lines) == 2 and lines[0] == "READY", f"{name}: unexpected lines={lines!r}"
    if expected_line is not None:
        assert lines[1] == expected_line, f"{name}: expected {expected_line!r}, got {lines[1]!r}"
    else:
        assert "\ufffd" in lines[1], f"{name}: expected U+FFFD replacement in {lines[1]!r}"
    print(f"  PASS {name}: {lines[1]!r}")

print("PASS: raw-echo RFC 3629 UTF-8 + C1 CSI smuggling regression suite passed (8/8)!")
PY


