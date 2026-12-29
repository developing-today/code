// Run with Node after web/build.sh. Reason phrases are from the IANA
// HTTP Status Code Registry, typed separately from core/App.roc.
import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { WebWasmApp } from "../../examples/roc-web-wasm/web/runtime.mjs";
const file = new URL("./web/http-status-ref-web.wasm", import.meta.url);
const app = await WebWasmApp.instantiate(await readFile(file));
const iana = {
  100: "Continue", 101: "Switching Protocols", 103: "Early Hints",
  200: "OK", 201: "Created", 202: "Accepted", 203: "Non-Authoritative Information", 204: "No Content",
  205: "Reset Content", 206: "Partial Content", 207: "Multi-Status",
  300: "Multiple Choices", 301: "Moved Permanently", 302: "Found", 303: "See Other", 304: "Not Modified",
  307: "Temporary Redirect", 308: "Permanent Redirect",
  400: "Bad Request", 401: "Unauthorized", 402: "Payment Required", 403: "Forbidden", 404: "Not Found",
  405: "Method Not Allowed", 406: "Not Acceptable", 407: "Proxy Authentication Required", 408: "Request Timeout",
  409: "Conflict", 410: "Gone", 411: "Length Required", 412: "Precondition Failed", 413: "Content Too Large",
  414: "URI Too Long", 415: "Unsupported Media Type", 416: "Range Not Satisfiable", 417: "Expectation Failed",
  421: "Misdirected Request", 422: "Unprocessable Content", 423: "Locked", 424: "Failed Dependency",
  425: "Too Early", 426: "Upgrade Required", 428: "Precondition Required", 429: "Too Many Requests",
  431: "Request Header Fields Too Large", 451: "Unavailable For Legal Reasons",
  500: "Internal Server Error", 501: "Not Implemented", 502: "Bad Gateway", 503: "Service Unavailable",
  504: "Gateway Timeout", 505: "HTTP Version Not Supported", 507: "Insufficient Storage", 508: "Loop Detected",
  511: "Network Authentication Required",
};
const classes = { 1: "informational", 2: "success", 3: "redirection", 4: "client error", 5: "server error" };
// RFC 9110 section 15.1.
const heuristic = new Set([200, 203, 204, 206, 300, 301, 308, 404, 405, 410, 414, 501]);
app.update(1, "example");
assert.equal(app.records().lines[0], "404 Not Found, client error, retrying unchanged is pointless");
app.update(1, "header Cache-Control: max-age=60");
assert.equal(app.records().lines[2], "max-age=60: a 60-second (1m) freshness lifetime");
let tested = 0;
for (let code = 100; code <= 599; code++) {
  app.update(1, "reset");
  app.update(1, "status " + code);
  const { ok, lines } = app.records();
  if (!(code in iana)) {
    assert.equal(ok, false, code);
    continue;
  }
  const reason = iana[code];
  assert.ok(lines[0].startsWith(`${code} ${reason}, ${classes[Math.floor(code / 100)]}, `), lines[0]);
  assert.equal(lines[3], `Example: HTTP/1.1 ${code} ${reason}`);
  assert.equal(lines[2].startsWith("Caching: cacheable by default"), heuristic.has(code), code);
  const snap = app.snapshot();
  app.update(1, "reset");
  app.restore(snap);
  assert.deepEqual(app.records().lines, lines, snap);
  tested++;
}
for (const digit of [1, 2, 3, 4, 5]) {
  app.update(1, `codes ${digit}xx`);
  const want = Object.keys(iana).filter(c => Math.floor(c / 100) === digit).map(c => `${c} ${iana[c]}`);
  assert.deepEqual(app.records().lines, want);
  tested++;
}
assert.equal(tested, Object.keys(iana).length + 5);
console.log("Verified", tested, "codes and classes");
