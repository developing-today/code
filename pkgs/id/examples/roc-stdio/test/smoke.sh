#!/usr/bin/env bash
# End-to-end smoke test for `pkgs/id/examples/roc-stdio/`.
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

echo "[1/3] Building roc-stdio x64musl host..."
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
        _ => "UNKNOWN:\${cmd.command}"
    }
    { reply: out, turns: next_turns }
}

view : Model -> Str
view = |model| "T\${U64.to_str(model.turns)}|\${model.reply}"
ROC

echo "[2/3] Compiling native x64musl smoke binary with roc build..."
"$ROC" build "$SCRATCH/main.roc" --target=x64musl --output="$SCRATCH/stdio-smoke"
file "$SCRATCH/stdio-smoke"

echo "[3/3] Driving native stdio binary and asserting exact escape-free output..."
printf '/echo \033[31mred\033[0m mode=safe\r\n/layout id_default_home\n/qr HELLO\n/pdf Report\n/raw_esc' \
    | "$SCRATCH/stdio-smoke" > "$SCRATCH/stdout.bin"

"$PYTHON" - "$SCRATCH/stdout.bin" <<'PY'
import sys

data = open(sys.argv[1], "rb").read()
assert b"\x1b" not in data, f"FAIL: found 0x1B ESC byte in stdout: {data!r}"

lines = data.decode("utf-8").splitlines()
print("Captured stdout lines:")
for ln in lines:
    print("  ", ln)

assert len(lines) == 6, f"expected 6 lines (init + 5 commands incl. final EOF line), got {len(lines)}"
assert lines[0] == "T0|READY", lines[0]
assert lines[1] == "T1|ECHO:red:mode=safe", lines[1]
assert lines[2] == "T2|LAYOUT:id_default_home:slots=5:sm_pages=5", lines[2]
assert lines[3] == "T3|QR:v1:decoded=HELLO:halfblock=yes", lines[3]
assert lines[4].startswith("T4|PDF:head=yes:eof=yes:bytes="), lines[4]
pdf_bytes = int(lines[4].split("bytes=")[1])
assert pdf_bytes > 500, f"unexpectedly small PDF: {pdf_bytes}"
assert lines[5] == "T5|HOST_STRIPPED_OK", lines[5]
print("PASS: roc-stdio native x64musl smoke test passed with ZERO 0x1B bytes!")
PY
