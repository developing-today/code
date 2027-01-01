// Shared disk parser for compiler admission, browser, Worker and packaged hosts.
// Keep the complete uncompressed headers in sync with liko12_core.zig.
// C:none is protocol syntax only in this position, never in free-form metadata.
const DISK_GAME_HEADERS = new Set([
  "LK12;OSData;DiskOS;DiskGame;V2;192x128;C:none;CLvl:0;",
  "LK12;OSData;DiskOS;DiskGame;V3;192x128;C:none;CLvl:0;",
  "LK12;OSData;DiskOS;DiskGame;V4;API_2;192x128;C:none;CLvl:0;",
]);
const MAX_ROM_BYTES = 1_048_576;
const MAX_SECTIONS = 32;
const MAX_SPRITESHEET_DIM = 256;
// Keep U+FEFF visible. The core checks the literal magic at byte zero.
const _utf8Dec = new TextDecoder("utf-8", { fatal: true, ignoreBOM: true });

function trimSheetRow(row) {
  // Match the core's ASCII row delimiters without Unicode whitespace folding.
  let first = 0;
  let end = row.length;
  while (first < end && " \t\r".includes(row[first])) first++;
  while (end > first && " \t\r".includes(row[end - 1])) end--;
  return row.slice(first, end);
}

function hasUnsafePath(val) {
  if (typeof val !== "string") return true;
  if (/[\x00-\x1f\x7f]/.test(val)) return true;
  if (val.includes("..") || val.includes("/") || val.includes("\\")) return true;
  if (/^[a-zA-Z]:/.test(val)) return true;
  return false;
}

/**
 * Strictly parse a LIKO-12 .lk12 virtual disk.
 * Exported for standalone validation & cartridge-compiler.test.mjs.
 */
export function parseLk12Disk(inputBytes) {
  if (!(inputBytes instanceof Uint8Array) && !(inputBytes instanceof ArrayBuffer)) {
    return { ok: false, code: "invalid_input", reason: "expected Uint8Array or ArrayBuffer" };
  }
  if (inputBytes.byteLength === 0) {
    return { ok: false, code: "empty_cartridge", reason: "LIKO-12 disk is empty" };
  }
  if (inputBytes.byteLength > MAX_ROM_BYTES) {
    return { ok: false, code: "oversized_cartridge", reason: `LIKO-12 disk exceeds ${MAX_ROM_BYTES} bytes` };
  }
  const bytes = inputBytes instanceof Uint8Array ? new Uint8Array(inputBytes) : new Uint8Array(inputBytes.slice(0));
  for (let i = 0; i + 2 < bytes.length; i++) {
    if (bytes[i] === 0x1b && (
      (bytes[i + 1] === 0x4c && bytes[i + 2] === 0x4a) ||
      (i + 3 < bytes.length && bytes[i + 1] === 0x4c && bytes[i + 2] === 0x75 && bytes[i + 3] === 0x61)
    )) {
      return { ok: false, code: "bytecode_forbidden", reason: "binary Lua/LuaJIT bytecode is forbidden" };
    }
    if (bytes[i] === 0x00) {
      return { ok: false, code: "binary_or_null", reason: "LIKO-12 disk contains null byte" };
    }
  }
  if (bytes[bytes.length - 1] === 0x00 || (bytes.length >= 2 && bytes[bytes.length - 2] === 0x00)) {
    return { ok: false, code: "binary_or_null", reason: "LIKO-12 disk contains null byte" };
  }

  let text;
  try {
    text = _utf8Dec.decode(bytes);
  } catch {
    return { ok: false, code: "invalid_utf8", reason: "LIKO-12 disk is not valid UTF-8" };
  }

  // Split only on LF. A lone CR must never create a new section.
  const lines = text.split("\n").map((line) => {
    let end = line.length;
    while (end > 0 && line[end - 1] === "\r") end--;
    return line.slice(0, end);
  });
  const headerLine = lines[0] || "";
  const headerMatch = headerLine.match(/^LK12;(OSData|OSGame);([\s\S]*)$/);
  if (!headerMatch) {
    return { ok: false, code: "invalid_magic", reason: "missing LK12;OSData; or LK12;OSGame; header" };
  }
  const diskKind = headerMatch[1];
  const diskGame = DISK_GAME_HEADERS.has(headerLine);
  const headerParts = diskGame ? [] : headerMatch[2].split(";").filter((p) => p.length > 0);
  const metadata = new Map();
  for (const part of headerParts) {
    const eq = part.indexOf("=");
    if (eq > 0) {
      const k = part.slice(0, eq).trim();
      const v = part.slice(eq + 1).trim();
      if (/[\x00-\x1f\x7f]/.test(part) || hasUnsafePath(k) || hasUnsafePath(v)) {
        return { ok: false, code: "path_traversal", reason: `unsafe metadata '${k}=${v}' in LK12 header` };
      }
      metadata.set(k, v);
    } else if (/[\x00-\x1f\x7f]/.test(part)) {
      return { ok: false, code: "corrupt_header", reason: "control character in LK12 header" };
    } else if (hasUnsafePath(part.trim())) {
      return { ok: false, code: "path_traversal", reason: `unsafe header field '${part}'` };
    }
  }

  if (!diskGame && headerLine.startsWith("LK12;OSData;DiskOS;DiskGame;")) {
    return { ok: false, code: "invalid_magic", reason: "unsupported or incomplete DiskGame header" };
  }

  const sections = new Map();
  let curSection = null;
  let curLines = [];
  for (let i = 1; i < lines.length; i++) {
    const line = lines[i];
    const secMatch = line.match(/^___(.*)___([ \t]*)$/);
    if (secMatch) {
      const name = secMatch[1];
      const trailing = secMatch[2];
      if (hasUnsafePath(name)) {
        return { ok: false, code: "path_traversal", reason: `unsafe section name '${name}'` };
      }
      if (trailing.length > 0 || !/^[a-zA-Z0-9_-]{1,64}$/.test(name)) {
        return { ok: false, code: "invalid_section", reason: `invalid section name '${name}'` };
      }
      if (curSection !== null) sections.set(curSection, curLines.join("\n"));
      if (sections.has(name) || curSection === name) {
        return { ok: false, code: "duplicate_section", reason: `duplicate section '${name}' in LIKO-12 disk` };
      }
      if (sections.size >= MAX_SECTIONS) {
        return { ok: false, code: "too_many_sections", reason: `LIKO-12 disk exceeds ${MAX_SECTIONS} sections` };
      }
      curSection = name;
      curLines = [];
      continue;
    }
    if (curSection !== null) curLines.push(line);
  }
  if (curSection !== null) sections.set(curSection, curLines.join("\n"));

  const code = sections.get("luacode") ?? "";
  if (!code.trim()) {
    return { ok: false, code: "missing_luacode", reason: "LIKO-12 disk missing ___luacode___ section" };
  }

  let spriteW = 0;
  let spriteH = 0;
  let sprites = new Uint8Array(0);
  let spriteFlags = new Uint8Array(0);
  if (sections.has("spritesheet")) {
    const sheetLines = sections.get("spritesheet").split("\n").map(trimSheetRow).filter(Boolean);
    if (sheetLines.length || diskGame) {
      let startIdx = 0;
      const dimMatch = sheetLines[0]?.match(/^(\d+)x(\d+)$/i);
      if (diskGame) {
        if (sheetLines[0] !== "LK12;GPUIMG;192x128;" || sheetLines.length !== 130) {
          return { ok: false, code: "invalid_spritesheet", reason: "expected DiskGame 192x128 GPUIMG" };
        }
        // A 24x16 grid of 8x8 sprites has 384 hexadecimal flag bytes.
        const flags = sheetLines.pop();
        if (flags.length < 768 || flags.length > 1152 || !flags.startsWith(";")) {
          return { ok: false, code: "invalid_spritesheet", reason: "missing or truncated DiskGame sprite flags" };
        }
        const values = flags.slice(1).split(";");
        if (values.length !== 384 || values.some((v) => !/^[a-fA-F0-9]{1,2}$/.test(v))) {
          return { ok: false, code: "invalid_spritesheet", reason: "expected 384 hexadecimal sprite flags" };
        }
        spriteFlags = Uint8Array.from(values, (v) => Number.parseInt(v, 16));
        spriteW = 192;
        spriteH = 128;
        startIdx = 1;
      } else if (dimMatch) {
        spriteW = parseInt(dimMatch[1], 10);
        spriteH = parseInt(dimMatch[2], 10);
        startIdx = 1;
      } else {
        spriteW = sheetLines[0].length;
        spriteH = sheetLines.length;
      }
      if (spriteW < 1 || spriteH < 1 || spriteW > MAX_SPRITESHEET_DIM || spriteH > MAX_SPRITESHEET_DIM) {
        return {
          ok: false,
          code: "invalid_spritesheet",
          reason: `spritesheet dimensions ${spriteW}x${spriteH} exceed ${MAX_SPRITESHEET_DIM}x${MAX_SPRITESHEET_DIM}`,
        };
      }
      const dataLines = sheetLines.slice(startIdx);
      if (dataLines.length !== spriteH) {
        return { ok: false, code: "invalid_spritesheet", reason: "wrong spritesheet height" };
      }
      sprites = new Uint8Array(spriteW * spriteH);
      for (let y = 0; y < spriteH; y++) {
        const row = dataLines[y];
        if (row.length !== spriteW) {
          return { ok: false, code: "invalid_spritesheet", reason: `wrong spritesheet width at row ${y}` };
        }
        for (let x = 0; x < spriteW; x++) {
          const nib = parseInt(row[x], 16);
          if (!Number.isInteger(nib) || nib < 0 || nib > 15) {
            return { ok: false, code: "invalid_spritesheet", reason: `invalid hex pixel '${row[x]}' at (${x},${y})` };
          }
          sprites[y * spriteW + x] = nib;
        }
      }
    }
  }

  return {
    ok: true,
    diskKind,
    metadata,
    code,
    sectionCount: sections.size,
    spriteW,
    spriteH,
    sprites,
    spriteFlags,
  };
}
