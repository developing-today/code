#!/usr/bin/env bash
# End-to-end compile-time + wasm32 runtime verification for `platform-pure.roc`.
#
# Uses isolated `mktemp -d` scratch directories so no loose `.roc` files are
# ever placed directly in `examples/roc-world/` (which `world_compile.rs` scans).
#
# Verifies:
# 1. Positive pure app importing `pf.{Screen,Ui,Line,RocJson,Term}` and
#    standalone packages `id-layout`, `id-qr`, `id-pdf`:
#    - passes `roc check` and `roc test`
#    - compiles via `roc build --target=wasm32 --wasm-memory=8454144`
#    - optimizes with `wasm-opt -Os --all-features`, strips and validates via `wasm-tools`
#    - exports ZERO imports and NO `plaza_wants` symbol
#    - executes in Node `WebAssembly.instantiate` exercising `Ui`, `Line`,
#      `Layout`, `Qr`, and `Pdf` end-to-end (proving zero wasm32 memory corruption)
# 2. Negative test 1: importing `pf.RocCap` fails `roc check` (`pf.RocCap`, `does not exist`)
# 3. Negative test 2: adding `wants` to `program` fails `roc check` (closed-record mismatch)
#
# ABI reference: `./ABI.md` (reduced 7-callback pure Plaza ABI v1 omitting
# `plaza_wants`, paired `plaza_abi_version`/`plaza_compiler_dialect_version`/
# `plaza_state_codec_version` getters, and `plaza_out_len` shared output slot),
# `./platform-pure.roc`, and `./build-host.sh`.

set -euo pipefail
if [ "$#" -gt 0 ]; then
    echo "usage: test-platform-pure.sh (takes no arguments)" >&2
    printf 'test-platform-pure.sh: usage error: unexpected argument: %q\n' "$1" >&2
    exit 2
fi

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
PKGS_DIR="$(cd "$SCRIPT_DIR/../../packages" && pwd)"

ROC="${ROC:-roc}"
WASM_OPT="${WASM_OPT:-wasm-opt}"
WASM_TOOLS="${WASM_TOOLS:-wasm-tools}"
NODE="${NODE:-node}"

for tool in "$ROC" "$WASM_OPT" "$WASM_TOOLS" "$NODE" realpath; do
    if ! command -v "$tool" >/dev/null 2>&1; then
        printf 'test-platform-pure.sh: required tool not found: %q\n' "$tool" >&2
        exit 1
    fi
done
for req_file in     "$SCRIPT_DIR/platform-pure.roc"     "$PKGS_DIR/id-layout/package.roc"     "$PKGS_DIR/id-qr/package.roc"     "$PKGS_DIR/id-pdf/package.roc"     "$SCRIPT_DIR/../roc-web-wasm/web/renderer.mjs"     "$SCRIPT_DIR/../roc-web-wasm/web/runtime.mjs"; do
    if [ ! -f "$req_file" ]; then
        printf 'test-platform-pure.sh: missing required input file: %s\n' "$req_file" >&2
        exit 1
    fi
done

if [ ! -f "$SCRIPT_DIR/targets/wasm32/host.wasm" ]; then
    echo "Building targets/wasm32/host.wasm..."
    bash "$SCRIPT_DIR/build-host.sh"
fi

SCRATCH="$(mktemp -d)"
if [ -z "$SCRATCH" ] || [ ! -d "$SCRATCH" ]; then
    echo "test-platform-pure.sh: mktemp -d failed" >&2
    exit 1
fi
trap 'rm -rf "$SCRATCH"' EXIT

mkdir -p "$SCRATCH/pos" "$SCRATCH/neg_cap" "$SCRATCH/neg_wants"

REL_PF_POS="$(realpath --relative-to="$SCRATCH/pos" "$SCRIPT_DIR/platform-pure.roc")"
REL_LAYOUT="$(realpath --relative-to="$SCRATCH/pos" "$PKGS_DIR/id-layout/package.roc")"
REL_QR="$(realpath --relative-to="$SCRATCH/pos" "$PKGS_DIR/id-qr/package.roc")"
REL_PDF="$(realpath --relative-to="$SCRATCH/pos" "$PKGS_DIR/id-pdf/package.roc")"

# ---------------------------------------------------------------------------
# 1. Positive pure app
# ---------------------------------------------------------------------------
cat > "$SCRATCH/pos/main.roc" <<ROC
app [program] {
    pf: platform "$REL_PF_POS",
    layout: "$REL_LAYOUT",
    qr: "$REL_QR",
    pdf: "$REL_PDF",
}

import pf.Screen
import pf.Ui
import pf.Line
import pf.RocJson
import pf.Term
import layout.Layout
import qr.Qr
import pdf.Pdf

Model := { count : U64, last_cmd : Str }

program = { init, update, view, layout, records, snapshot, restore }

init : U64 -> Model
init = |seed| { count: seed, last_cmd: "" }

update : Model, U64, Str -> Model
update = |model, _pid, ev| {
    parsed = Line.parse_line(ev)
    { count: model.count + 1, last_cmd: parsed.command }
}

view : Model -> Str
view = |model| {
    d = Ui.doc(
        "Pure Demo",
        Ui.page("Home", [
            Ui.heading(2, "Count \${U64.to_str(model.count)}"),
            Ui.rich_text([Ui.inline("Last: "), Ui.strong(model.last_cmd)]),
            Ui.embed_slot({
                kind: "wasm",
                app_id: "chess",
                slot: "main",
                mode: "embed",
                src: "./chess-web.wasm",
                caps: [],
                fallback: "Chess fallback",
            }),
        ]),
        [Ui.action("ping", "ping", "Ping")],
    )
    Ui.render_json(d)
}

layout : Model, U64, U64 -> Str
layout = |model, width, height| {
    match width {
        1 => Line.render_text_json(80, ["count=\${U64.to_str(model.count)}", "\u(1b)[31mclean\u(1b)[0m"])
        2 => {
            slots = Layout.solve(Layout.preset_id_default_home, { x: 0.U32, y: 0.U32, width: 1280.U32, height: 800.U32 })
            encoded = Layout.encode(Layout.preset_id_default_home)
            "{\"slots\":\${U64.to_str(List.len(slots))},\"tree\":\${encoded}}"
        }
        3 => {
            uri = "id://any/graph/v2/obj/raw-blake3-256.000102030405060708090a0b0c0d0e0f101112131415161718191a1b1c1d1e1f"
            match Qr.encode_d1_uri(uri) {
                Ok(code) => {
                    decoded = match Qr.decode_matrix(code.modules, code.size) {
                        Ok(s) => s
                        Err(_) => "DECODE_ERR"
                    }
                    "{\"ver\":\${U8.to_str(code.version)},\"decoded\":\${Line.json_quote(decoded)},\"svg\":\${Line.json_quote(Qr.to_svg(code))}}"
                }
                Err(_) => "{\"err\":true}"
            }
        }
        4 => {
            doc_pdf = Pdf.doc("Wasm PDF", [
                Pdf.heading(2, "Pure Section"),
                Pdf.paragraph("Generated inside wasm32 with zero host imports."),
                Pdf.table(["K", "V"], [["count", U64.to_str(model.count)]]),
            ])
            Pdf.render_str(doc_pdf)
        }
        5 => {
            c = U64.to_str(model.count)
            is_err = |r| match r {
                Err(InvalidJson) => "true"
                Ok(_) => "false"
            }
            is_ok = |r| match r {
                Ok(_) => "true"
                Err(_) => "false"
            }
            ov_pos = is_err(Layout.decode("{\"kind\":\"leaf\",\"slot_id\":\"x\",\"min_w\":9999999999999999999\${c}}"))
            min_neg = is_err(Layout.decode("{\"kind\":\"leaf\",\"slot_id\":\"x\",\"min_w\":-922337203685477580\${c}}"))
            min_extra = is_ok(Layout.decode("{\"kind\":\"leaf\",\"slot_id\":\"x\",\"extra\":-922337203685477580\${c}}"))
            ov_neg = is_err(Layout.decode("{\"kind\":\"leaf\",\"slot_id\":\"x\",\"extra\":-9999999999999999999\${c}}"))
            trail_obj = is_err(Layout.decode("{\"kind\":\"leaf\",\"slot_id\":\"x\${c}\",}"))
            trail_arr = is_err(Layout.decode("{\"kind\":\"split\",\"dir\":\"h\",\"weights\":[1,\${c},],\"children\":[]}"))
            wrap_u16 = is_err(Layout.decode("{\"kind\":\"side_panel\",\"sides\":[{\"pos\":\"left\",\"weight\":65536,\"collapsible\":false,\"node\":{\"kind\":\"leaf\",\"slot_id\":\"l\${c}\"}}],\"center\":{\"kind\":\"leaf\",\"slot_id\":\"c\"}}"))
            wrap_u32 = is_err(Layout.decode("{\"kind\":\"leaf\",\"slot_id\":\"x\${c}\",\"min_w\":4294967296}"))
            lone_surr = is_err(Layout.decode("{\"kind\":\"leaf\",\"slot_id\":\"\\\\uD800\${c}\"}"))
            pair_surr = match Layout.decode("{\"kind\":\"leaf\",\"slot_id\":\"\\\\uD83D\\\\uDE80\${c}\"}") {
                Ok(Leaf(l)) => if l.slot_id == "🚀\${c}" { "true" } else { "false" }
                _ => "false"
            }
            "{\"ov_pos\":\${ov_pos},\"min_neg\":\${min_neg},\"min_extra\":\${min_extra},\"ov_neg\":\${ov_neg},\"trail_obj\":\${trail_obj},\"trail_arr\":\${trail_arr},\"wrap_u16\":\${wrap_u16},\"wrap_u32\":\${wrap_u32},\"lone_surr\":\${lone_surr},\"pair_surr\":\${pair_surr}}"
        }
        6 => Ui.render_json(regression_doc(model))
        7 => Ui.text_projection(regression_doc(model))
        _ => {
            scr = Screen.put_text(Screen.new(width, height), 0, 0, "pure:\${U64.to_str(model.count)}", { fg: 0, bg: 0, bold: Bool.False })
            Str.join_with(Term.text_lines(scr), "\n")
        }
    }
}

regression_doc = |model| {
    dyn = "DynamicHeapPayload_\${model.last_cmd}_\${U64.to_str(model.count)}"
    Ui.doc(
        "Regression",
        Ui.page("Sec", [
            Ui.preference("toggle", "Sound", "pref.sound", "false"),
            Ui.preference("toggle", "Compact", "pref.compact", "true"),
            Ui.field("checkbox", "Agree", "form.agree", "false"),
            Ui.field("checkbox", "OptIn", "form.optin", "YES"),
            Ui.with_attr(Ui.heading(1, "NegHeading"), "level", IntVal(-1)),
            Ui.with_attr(Ui.heading(1, "BigHeading"), "level", IntVal(999999)),
            Ui.with_attr(Ui.link("/safe", "SafeLink"), "to", StrVal("javascript:alert(\${dyn})")),
            Ui.with_attr(Ui.image("/ok.png", "Alt"), "SRC", StrVal("data:text/html,\${dyn}")),
            Ui.with_attr(Ui.text("hi"), "href", StrVal("javascript:alert(2)")),
            Ui.with_attr(Ui.link("/old", "UpdLink"), "to", StrVal("https://example.com/\${dyn}")),
        ]),
        [],
    )
}

records : Model -> Str
records = |model| {
    # Touch RocJson with dynamic input to verify it is usable under platform-pure
    ok = match RocJson.decode("{\"n\":\${U64.to_str(model.count)}}") {
        Ok(_) => "true"
        Err(_) => "false"
    }
    "{\"count\":\${U64.to_str(model.count)},\"json_ok\":\${ok}}"
}

snapshot : Model -> Str
snapshot = |model| U64.to_str(model.count)

restore : Str -> Model
restore = |s| match U64.from_str(s) {
    Ok(n) => { count: n, last_cmd: "" }
    Err(_) => { count: 0, last_cmd: "" }
}

expect U64.to_str(init(5).count) == "5"
ROC

echo "[1/4] Positive: roc check + roc test against platform-pure.roc..."
"$ROC" check "$SCRATCH/pos/main.roc"
"$ROC" test "$SCRATCH/pos/main.roc"

echo "[2/4] Positive: roc build --target=wasm32 + wasm-opt + wasm-tools strip/validate..."
"$ROC" build "$SCRATCH/pos/main.roc" --target=wasm32 --wasm-memory=8454144 --output="$SCRATCH/pos/pure-raw.wasm"
"$WASM_OPT" -Os --all-features "$SCRATCH/pos/pure-raw.wasm" -o "$SCRATCH/pos/pure-opt.wasm"
"$WASM_TOOLS" strip "$SCRATCH/pos/pure-opt.wasm" -o "$SCRATCH/pos/pure.wasm"
"$WASM_TOOLS" validate "$SCRATCH/pos/pure.wasm"

WAT="$("$WASM_TOOLS" print "$SCRATCH/pos/pure.wasm")"
if printf '%s\n' "$WAT" | grep -q '(import '; then
    echo "FAIL: pure wasm module unexpectedly has host imports!" >&2
    exit 1
fi
if printf '%s\n' "$WAT" | grep -q '"plaza_wants"'; then
    echo "FAIL: pure wasm module unexpectedly exports plaza_wants!" >&2
    exit 1
fi
echo "  Verified: ZERO imports, NO plaza_wants export, valid wasm32."

echo "[3/4] Positive: Node WebAssembly runtime check across Ui, Line, Layout, Qr, Pdf..."
"$NODE" - "$SCRATCH/pos/pure.wasm" "$SCRIPT_DIR/../roc-web-wasm/web/renderer.mjs" "$SCRIPT_DIR/../roc-web-wasm/web/runtime.mjs" <<'JS'
const fs = require("fs");
const assert = require("assert");
const { pathToFileURL } = require("url");

(async () => {
  const bytes = fs.readFileSync(process.argv[2]);
  const { instance } = await WebAssembly.instantiate(bytes, {});
  const ex = instance.exports;

  assert.strictEqual(ex.plaza_wants, undefined, "plaza_wants must not be exported");
  assert.strictEqual(ex.plaza_abi_version(), 1);
  assert.strictEqual(ex.plaza_compiler_dialect_version(), 1);
  assert.strictEqual(ex.plaza_state_codec_version(), 1);

  const readOut = (ptr) => {
    const len = ex.plaza_out_len();
    return Buffer.from(ex.memory.buffer, ptr, len).toString("utf8");
  };

  let model = ex.plaza_init(7n);
  const cmd = Buffer.from("/ping mode=ok\n", "utf8");
  const inPtr = ex.plaza_alloc(cmd.length);
  new Uint8Array(ex.memory.buffer, inPtr, cmd.length).set(cmd);
  model = ex.plaza_update(model, 1, inPtr, cmd.length);
  ex.plaza_free(inPtr, cmd.length);

  // 1. Ui.render_json via plaza_view
  const uiStr = readOut(ex.plaza_view(model));
  const uiDoc = JSON.parse(uiStr);
  assert.strictEqual(uiDoc.kind, "semantic");
  assert.strictEqual(uiDoc.version, 1);
  assert.strictEqual(uiDoc.title, "Pure Demo");
  assert.strictEqual(uiDoc.root.kind, "page");
  assert.strictEqual(uiDoc.root.children[0].text, "Count 8");
  assert.strictEqual(uiDoc.root.children[2].kind, "embed-slot");
  assert.strictEqual(uiDoc.root.children[2].attrs.kind, "wasm");
  assert(!uiStr.includes("\x1b"), "Ui JSON must have zero ESC bytes");

  // 2. Line.render_text_json via plaza_layout(1, 0)
  const lineStr = readOut(ex.plaza_layout(model, 1n, 0n));
  const lineDoc = JSON.parse(lineStr);
  assert.strictEqual(lineDoc.kind, "text");
  assert.strictEqual(lineDoc.version, 1);
  assert.deepStrictEqual(lineDoc.lines, ["count=8", "clean"]);
  assert(!lineStr.includes("\x1b"), "Line JSON must have zero ESC bytes");

  // 3. Layout.solve + Layout.encode via plaza_layout(2, 0)
  const layoutDoc = JSON.parse(readOut(ex.plaza_layout(model, 2n, 0n)));
  assert.strictEqual(layoutDoc.slots, 5);
  assert.strictEqual(layoutDoc.tree.kind, "side_panel");
  assert.strictEqual(layoutDoc.tree.center.slot_id, "explore_graph");

  // 4. Qr.encode_d1_uri + Qr.decode_matrix + Qr.to_svg via plaza_layout(3, 0)
  const qrDoc = JSON.parse(readOut(ex.plaza_layout(model, 3n, 0n)));
  assert.strictEqual(qrDoc.ver, 5);
  assert.strictEqual(
    qrDoc.decoded,
    "ID://ANY/GRAPH/V2/OBJ/RAW-BLAKE3-256.000102030405060708090A0B0C0D0E0F101112131415161718191A1B1C1D1E1F"
  );
  assert(qrDoc.svg.startsWith('<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 45 45"'));

  // 5. Pdf.render_str via plaza_layout(4, 0) — independently verify every xref byte offset!
  const pdfStr = readOut(ex.plaza_layout(model, 4n, 0n));
  const pdfBuf = Buffer.from(pdfStr, "utf8");
  assert(pdfStr.startsWith("%PDF-1.4\n"));
  assert(pdfStr.endsWith("%%EOF\n"));
  const xrefPos = pdfBuf.indexOf(Buffer.from("xref\n"));
  assert(xrefPos > 0);
  const m = pdfStr.match(/startxref\n(\d+)\n%%EOF\n$/);
  assert(m, "missing startxref");
  assert.strictEqual(Number(m[1]), xrefPos, "startxref byte offset mismatch");
  const xrefSection = pdfStr.slice(xrefPos).split("\n");
  // xrefSection[0]="xref", [1]="0 8", [2]="0000000000 65535 f ", [3..9]=objects 1..7
  assert.strictEqual(xrefSection[2], "0000000000 65535 f ");
  for (let objId = 1; objId <= 7; objId++) {
    const entry = xrefSection[2 + objId];
    assert.strictEqual(entry.length, 19, `xref line length + \\n must be 20 for obj ${objId}`);
    const recorded = Number(entry.slice(0, 10));
    const actual = pdfBuf.indexOf(Buffer.from(`${objId} 0 obj\n`));
    assert.strictEqual(recorded, actual, `xref offset mismatch for obj ${objId}`);
  }

  // 6. Screen + Term via plaza_layout(20, 2) and records/snapshot
  const screenOut = readOut(ex.plaza_layout(model, 20n, 2n));
  assert(screenOut.startsWith("pure:8"));
  const rec = JSON.parse(readOut(ex.plaza_records(model)));
  assert.strictEqual(rec.count, 8);
  assert.strictEqual(rec.json_ok, true);
  assert.strictEqual(readOut(ex.plaza_snapshot(model)), "8");

  // 7. BLOCKING-1 WASM32 runtime check: Layout.decode integer overflow, trailing commas, u16/u32 bounds, surrogates
  const decCheck = JSON.parse(readOut(ex.plaza_layout(model, 5n, 0n)));
  for (const [k, v] of Object.entries(decCheck)) {
    assert.strictEqual(v, true, `Layout.decode WASM32 check '${k}' failed`);
  }

  // 8. BLOCKING-2 & BLOCKING-3 WASM32 runtime check: toggle/checkbox booleans -> renderer.mjs, heading clamp, with_attr URL blocking
  const secUiStr = readOut(ex.plaza_layout(model, 6n, 0n));
  const secUiDoc = JSON.parse(secUiStr);
  assert(!secUiStr.includes("javascript:"), "with_attr must block javascript: URLs in Ui.render_json");
  assert(!secUiStr.includes("data:text/html"), "with_attr must block data: URLs in Ui.render_json");
  assert(secUiStr.includes('"to":"/safe"'), "safe link to must remain intact after rejected unsafe override");
  assert(secUiStr.includes('"src":"/ok.png"'), "safe image src must remain intact after rejected unsafe override");
  assert(secUiStr.includes('"to":"https://example.com/DynamicHeapPayload_ping_8"'), "safe dynamic URL override must succeed");

  const children = secUiDoc.root.children;
  assert.strictEqual(children[0].attrs.value, false, "toggle 'false' must emit JSON boolean false");
  assert.strictEqual(children[1].attrs.value, true, "toggle 'true' must emit JSON boolean true");
  assert.strictEqual(children[2].attrs.value, false, "checkbox 'false' must emit JSON boolean false");
  assert.strictEqual(children[3].attrs.value, true, "checkbox 'YES' must emit JSON boolean true");
  assert.strictEqual(children[4].attrs.level, 1, "negative heading level must clamp to 1");
  assert.strictEqual(children[5].attrs.level, 6, "huge heading level must clamp to 6");

  // Feed live WASM32 Ui.render_json directly into renderer.mjs::renderSurface to prove input.checked === false
  const { renderSurface } = await import(pathToFileURL(process.argv[3]).href);
  const { parseView } = await import(pathToFileURL(process.argv[4]).href);
  class MiniText {
    constructor(doc, data) { this.ownerDocument = doc; this.nodeType = 3; this.data = String(data); }
    get textContent() { return this.data; }
  }
  class MiniEl {
    constructor(doc, tag) {
      this.ownerDocument = doc; this.nodeType = 1; this.tagName = String(tag).toUpperCase();
      this.attrs = new Map(); this.childNodes = []; this.dataset = {}; this.checked = false;
      this.style = { setProperty() {} }; this.className = "";
      this.classList = { add() {}, remove() {} };
    }
    append(...ns) { for (const n of ns) this.childNodes.push(typeof n === "string" ? new MiniText(this.ownerDocument, n) : n); }
    replaceChildren(...ns) { this.childNodes = []; this.append(...ns); }
    setAttribute(k, v) { this.attrs.set(k, String(v)); }
    getAttribute(k) { return this.attrs.has(k) ? this.attrs.get(k) : null; }
    addEventListener() {}
    get textContent() { return this.childNodes.map((c) => c.textContent).join(""); }
    set textContent(v) { this.childNodes = v ? [new MiniText(this.ownerDocument, v)] : []; }
  }
  const miniDoc = {
    createElement: (t) => new MiniEl(miniDoc, t),
    createTextNode: (s) => new MiniText(miniDoc, s),
  };
  const container = miniDoc.createElement("div");
  renderSurface(container, parseView(secUiStr), { doc: miniDoc });
  const inputsByName = new Map();
  const walk = (n) => {
    if (n.nodeType === 1) {
      if (n.tagName === "INPUT") inputsByName.set(n.getAttribute("name"), n);
      for (const c of n.childNodes) walk(c);
    }
  };
  walk(container);
  assert.strictEqual(inputsByName.get("pref.sound").getAttribute("type"), "checkbox");
  assert.strictEqual(inputsByName.get("pref.sound").checked, false, "pref.sound must render unchecked");
  assert.strictEqual(inputsByName.get("pref.compact").checked, true, "pref.compact must render checked");
  assert.strictEqual(inputsByName.get("form.agree").checked, false, "form.agree must render unchecked");
  assert.strictEqual(inputsByName.get("form.optin").checked, true, "form.optin must render checked");

  // 9. Ui.text_projection via plaza_layout(7, 0) must not trap on heading level=-1 / 999999 and formats bools cleanly
  const secProj = readOut(ex.plaza_layout(model, 7n, 0n));
  assert(secProj.includes("Sound (toggle): false"), "text_projection must format false toggle");
  assert(secProj.includes("Compact (toggle): true"), "text_projection must format true toggle");
  assert(secProj.includes("Agree [checkbox]: false"), "text_projection must format false checkbox");
  assert(secProj.includes("OptIn [checkbox]: true"), "text_projection must format true checkbox");
  assert(secProj.includes("# NegHeading"), "negative heading must project as H1");
  assert(secProj.includes("###### BigHeading"), "huge heading must project as H6");
  assert(!secProj.includes("javascript:"), "text_projection must not contain javascript:");
  assert(!secProj.includes("data:text/html"), "text_projection must not contain data:text/html");
  assert(!secProj.includes("\x1b"), "text_projection must have zero ESC bytes");

  console.log("  Verified: Node wasm32 runtime execution passed across Ui, Line, Layout, Qr, Pdf, Screen, Term, RocJson, and renderer.mjs!");
})();
JS

# ---------------------------------------------------------------------------
# 2. Negative Test 1: importing pf.RocCap must fail compile-time
# ---------------------------------------------------------------------------
echo "[4/4] Negative compile-time tests (pf.RocCap import & wants field)..."
REL_PF_NEG1="$(realpath --relative-to="$SCRATCH/neg_cap" "$SCRIPT_DIR/platform-pure.roc")"
cat > "$SCRATCH/neg_cap/main.roc" <<ROC
app [program] { pf: platform "$REL_PF_NEG1" }

import pf.RocCap

Model := { n : U64 }
program = { init, update, view, layout, records, snapshot, restore }
init = |seed| { n: seed }
update = |m, _p, _e| m
view = |_m| {
    _c = RocCap.empty
    "bad"
}
layout = |_m, _w, _h| ""
records = |_m| "{}"
snapshot = |_m| "0"
restore = |_s| { n: 0 }
ROC

if "$ROC" check "$SCRATCH/neg_cap/main.roc" >"$SCRATCH/neg1.out" 2>"$SCRATCH/neg1.err"; then
    echo "FAIL: app importing pf.RocCap unexpectedly passed roc check!" >&2
    exit 1
fi
NEG1_ALL="$(cat "$SCRATCH/neg1.out" "$SCRATCH/neg1.err")"
if ! printf '%s\n' "$NEG1_ALL" | grep -q "pf.RocCap"; then
    echo "FAIL: negative test 1 diagnostic did not mention pf.RocCap:" >&2
    printf '%s\n' "$NEG1_ALL" >&2
    exit 1
fi
if ! printf '%s\n' "$NEG1_ALL" | grep -q "does not exist"; then
    echo "FAIL: negative test 1 diagnostic did not mention 'does not exist':" >&2
    printf '%s\n' "$NEG1_ALL" >&2
    exit 1
fi
echo "  Verified: importing pf.RocCap fails compile-time with expected diagnostic."

# ---------------------------------------------------------------------------
# 3. Negative Test 2: adding `wants` field to `program` must fail compile-time
# ---------------------------------------------------------------------------
REL_PF_NEG2="$(realpath --relative-to="$SCRATCH/neg_wants" "$SCRIPT_DIR/platform-pure.roc")"
cat > "$SCRATCH/neg_wants/main.roc" <<ROC
app [program] { pf: platform "$REL_PF_NEG2" }

Model := { n : U64 }
program = { init, update, view, layout, records, wants, snapshot, restore }
init = |seed| { n: seed }
update = |m, _p, _e| m
view = |_m| "hi"
layout = |_m, _w, _h| ""
records = |_m| "{}"
wants = |_m| "{}"
snapshot = |_m| "0"
restore = |_s| { n: 0 }
ROC

if "$ROC" check "$SCRATCH/neg_wants/main.roc" >"$SCRATCH/neg2.out" 2>"$SCRATCH/neg2.err"; then
    echo "FAIL: app supplying wants field unexpectedly passed roc check!" >&2
    exit 1
fi
NEG2_ALL="$(cat "$SCRATCH/neg2.out" "$SCRATCH/neg2.err")"
if ! printf '%s\n' "$NEG2_ALL" | grep -qi "type mismatch"; then
    echo "FAIL: negative test 2 diagnostic did not report closed-record type mismatch:" >&2
    printf '%s\n' "$NEG2_ALL" >&2
    exit 1
fi
echo "  Verified: adding wants field to program fails compile-time with closed-record type mismatch."

echo "PASS: platform-pure.roc compile-time and wasm32 runtime verification complete!"
