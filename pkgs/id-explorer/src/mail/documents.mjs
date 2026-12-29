// #32560. Extract byte copies only. The original message remains authoritative.
// No filename, media type, address, HTML or external reference leaves this parser.
import { Buffer } from "node:buffer";

const limit = 4 * 1024 * 1024;
function check(ok) {
  if (!ok) throw Error("manual-review");
}

function headers(bytes) {
  const block = bytes.subarray(0, 65536).toString("latin1");
  const end = /^\r?\n|\r?\n\r?\n/.exec(block);
  check(end);
  const raw = block.slice(0, end.index).replace(/\r?\n[ \t]+/g, " ");
  const fields = new Map();
  for (const line of raw ? raw.split(/\r?\n/) : []) {
    const at = line.indexOf(":");
    check(at > 0 && /^[!-9;-~]+$/.test(line.slice(0, at)) && !/[\x00-\x08\x0a-\x1f\x7f]/.test(line));
    const key = line.slice(0, at).toLowerCase();
    if (key !== "content-type" && key !== "content-transfer-encoding") continue;
    check(!fields.has(key));
    fields.set(key, line.slice(at + 1).trim());
  }
  return { type: fields.get("content-type"), encoding: fields.get("content-transfer-encoding")?.toLowerCase(),
    body: bytes.subarray(end.index + end[0].length) };
}

function media(header) {
  const at = header.indexOf(";");
  const type = (at < 0 ? header : header.slice(0, at)).trim().toLowerCase();
  check(/^[a-z0-9!#$%&'*+.^_|~-]+\/[a-z0-9!#$%&'*+.^_|~-]+$/.test(type));
  let boundary;
  // Parse parameters in order so a quoted filename cannot invent a boundary.
  const param = /;[ \t]*([^=;\s]+)[ \t]*=[ \t]*(?:"((?:[^"\\]|\\.)*)"|([^" \t;]+))[ \t]*/y;
  for (let offset = at; offset >= 0 && offset < header.length;) {
    param.lastIndex = offset;
    const item = param.exec(header);
    check(item);
    offset = param.lastIndex;
    if (item[1].toLowerCase() !== "boundary") continue;
    check(boundary === undefined);
    boundary = item[2] === undefined ? item[3] : item[2].replace(/\\(.)/g, "$1");
    check(/^[a-z0-9'()+_,.\/:=? -]{1,70}$/i.test(boundary) && !boundary.endsWith(" "));
  }
  return { type, boundary };
}

function hex(n) {
  if (n >= 48 && n <= 57) return n - 48;
  if (n >= 65 && n <= 70) return n - 55;
  check(n >= 97 && n <= 102);
  return n - 87;
}

function decode(bytes, encoding) {
  if (encoding === undefined || encoding === "binary" || encoding === "8bit") return bytes;
  if (encoding === "7bit") {
    check(bytes.every(n => n > 0 && n < 128));
    return bytes;
  }
  if (encoding === "base64") {
    const raw = bytes.toString("latin1").replace(/[ \t\r\n]/g, "");
    const part = Buffer.from(raw, "base64");
    check(part.toString("base64") === raw);
    return part;
  }
  check(encoding === "quoted-printable");
  const part = Buffer.alloc(bytes.length);
  let n = 0;
  for (let i = 0; i < bytes.length; i++) {
    const b = bytes[i];
    if (b === 61) {
      if (bytes[i + 1] === 10) { i++; continue; }
      if (bytes[i + 1] === 13 && bytes[i + 2] === 10) { i += 2; continue; }
      part[n++] = (hex(bytes[i + 1]) << 4) | hex(bytes[i + 2]);
      i += 2;
    } else if (b === 32 || b === 9) {
      const start = i;
      while (bytes[i + 1] === 32 || bytes[i + 1] === 9) i++;
      if (i + 1 < bytes.length && bytes[i + 1] !== 13 && bytes[i + 1] !== 10) {
        part.set(bytes.subarray(start, i + 1), n);
        n += i + 1 - start;
      }
    } else {
      check((b >= 33 && b <= 126) || b === 10 || (b === 13 && bytes[i + 1] === 10));
      part[n++] = b;
    }
  }
  return part.subarray(0, n);
}

function multipart(body, boundary, visit) {
  check(boundary);
  const marker = Buffer.from("--" + boundary);
  let start;
  for (let pos = 0, hits = 0; pos < body.length;) {
    check(++hits <= 8192);
    const i = body.indexOf(marker, pos);
    check(i !== -1);
    pos = i + marker.length;
    if (i && body[i - 1] !== 10) continue;
    const last = body[pos] === 45 && body[pos + 1] === 45;
    if (last) pos += 2;
    while (body[pos] === 32 || body[pos] === 9) pos++;
    if (body[pos] === 13 && body[pos + 1] === 10) pos++;
    if (body[pos] !== 10 && pos !== body.length) continue;
    if (start !== undefined) visit(body.subarray(start, i));
    if (last) {
      check(start !== undefined);
      return;
    }
    start = ++pos;
  }
  check(false);
}

export function documents(bytes) {
  try {
    check(bytes instanceof Uint8Array && bytes.length <= limit);
    const parts = [];
    function walk(raw, depth, fallback, delimited) {
      check(depth <= 8 && parts.length < 32);
      const { type: header, encoding, body } = headers(raw);
      const { type, boundary } = media(header ?? fallback);
      // The newline introducing the parent delimiter is not part of the payload.
      // Strip it after header parsing so a zero-length part stays valid.
      const content = delimited && body.length ? body.subarray(0, body.length - (body.at(-2) === 13 ? 2 : 1)) : body;
      if (type.startsWith("multipart/")) {
        check(encoding === undefined || ["7bit", "8bit", "binary"].includes(encoding));
        const child = type === "multipart/digest" ? "message/rfc822" : "text/plain";
        multipart(content, boundary, part => walk(part, depth + 1, child, true));
      } else {
        check(type !== "message/partial" && type !== "message/external-body");
        const part = decode(content, encoding);
        if (type === "message/rfc822" || type === "message/global") walk(part, depth + 1, "text/plain", false);
        else parts.push(new Uint8Array(part));
      }
    }
    walk(Buffer.from(bytes.buffer, bytes.byteOffset, bytes.length), 0, "text/plain", false);
    return { complete: true, parts };
  } catch {
    // Never acknowledge a partial extraction, even if the first leaves were valid.
    return { complete: false, parts: [] };
  }
}
