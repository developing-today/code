// Client-side package inspector for Launchpad publishers.
// Validates WASM magic bytes, exports/imports, Roc-Web-WASM ABI markers, and SHA-256 digest before upload.
const WASM_MAGIC = [0x00, 0x61, 0x73, 0x6d];
const ROC_ABI_EXPORTS = ["web_init", "web_view", "web_update", "web_abi_version", "web_records", "web_wants"];

function toHex(bytes) {
  return Array.from(new Uint8Array(bytes), (b) => b.toString(16).padStart(2, "0")).join("");
}

function hasWasmMagic(view) {
  return view.length >= 8 && WASM_MAGIC.every((byte, idx) => view[idx] === byte);
}

export async function inspectPackageFile(file) {
  const buffer = await file.arrayBuffer();
  const bytes = new Uint8Array(buffer);
  const sha256 = toHex(await crypto.subtle.digest("SHA-256", buffer));
  const looksWasm = /\.wasm$/i.test(file.name) || hasWasmMagic(bytes);

  if (!looksWasm) {
    const htmlLike = /\.html?$/i.test(file.name);
    let label = `${file.name} · ${file.size.toLocaleString()} bytes`;
    if (htmlLike) {
      const sample = new TextDecoder("utf-8", { fatal: false }).decode(bytes.subarray(0, 4096));
      label = /<!doctype html|<html/i.test(sample)
        ? `HTML app bundle verified (${file.size.toLocaleString()} bytes)`
        : "File has .html extension without HTML header";
    }
    return { kind: htmlLike ? "html" : "file", valid: bytes.length > 0, sha256, size: bytes.length, summary: label, exports: [], imports: [] };
  }

  if (!hasWasmMagic(bytes)) {
    return {
      kind: "wasm",
      valid: false,
      sha256,
      size: bytes.length,
      summary: "Invalid WebAssembly binary (missing \\0asm magic header).",
      exports: [],
      imports: [],
    };
  }

  let mod;
  try {
    mod = await WebAssembly.compile(buffer);
  } catch (error) {
    return {
      kind: "wasm",
      valid: false,
      sha256,
      size: bytes.length,
      summary: "WebAssembly compilation failed: " + (error?.message || "invalid module"),
      exports: [],
      imports: [],
    };
  }

  const exports = WebAssembly.Module.exports(mod).map((entry) => entry.name);
  const imports = WebAssembly.Module.imports(mod).map((entry) => `${entry.module}.${entry.name}`);
  const abiMatches = ROC_ABI_EXPORTS.filter((name) => exports.includes(name));
  let summary = `Valid WASM (${bytes.length.toLocaleString()} bytes) · ${exports.length} exports`;
  if (abiMatches.length >= 2) {
    summary += ` · Roc/Web ABI (${abiMatches.join(", ")})`;
  } else if (exports.length) {
    summary += ` (${exports.slice(0, 6).join(", ")}${exports.length > 6 ? "…" : ""})`;
  }
  if (imports.length) {
    summary += ` · ${imports.length} host import${imports.length === 1 ? "" : "s"}`;
  }
  return { kind: "wasm", valid: true, sha256, size: bytes.length, summary, exports, imports };
}
