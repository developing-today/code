import assert from "node:assert/strict";
import test from "node:test";
import { documents } from "../src/mail/documents.mjs";

const encode = value => new TextEncoder().encode(value);
const envelope = (encoding, data) => "Content-Transfer-Encoding: " + encoding + "\r\n\r\n" + data;
const mixed = (...parts) => "Content-Type: Multipart/Mixed;\r\n boundary=\"outer\"\r\n\r\n" +
  parts.map(part => "--outer\r\n" + part + "\r\n").join("") + "--outer--\r\n";
const pending = { complete: false, parts: [] };

test("oracle: mixed, folded and nested MIME yields leaf bytes in wire order only", () => {
  const html = '<img src="https://example.invalid/mail"><script>throw 1</script>';
  const input = mixed("From: a@example.invalid\r\nContent-Type: text/html\r\n\r\n" + html,
    "Content-Type: multipart/alternative; name=\"a; boundary=wrong\"; boundary=x\r\n\r\n" +
    "preamble\r\n--x \r\n" + envelope("Quoted-Printable", "caf=C3=A9=20=\r\nok=21") +
    "\r\n--x\r\nContent-Disposition: attachment; filename=\"../evil\"\r\n" +
    envelope("base64", "AP8B\r\nAg==") + "\r\n--x--\r\nepilogue",
    "Content-Type: message/rfc822\r\n\r\nSubject: nested\r\n\r\none\r\n--outermost\r\ntwo\r\n",
    "\r\n");
  const source = encode(input);
  const result = documents(source);
  assert.deepEqual(result, { complete: true, parts: [encode(html), encode("café ok!"),
    Uint8Array.of(0, 255, 1, 2), encode("one\r\n--outermost\r\ntwo\r\n"), new Uint8Array()] });
  result.parts[0].fill(0);
  assert.deepEqual(source, encode(input));
});

test("oracle: byte round trip with independent encoders, including embedded NUL and high bytes", () => {
  for (let n = 0; n <= 256; n++) {
    const bytes = Uint8Array.from({ length: n }, (_, i) => (i * 193 + n) & 255);
    const base64 = Buffer.from(bytes).toString("base64");
    const printable = Array.from(bytes, b => "=" + b.toString(16).padStart(2, "0")).join("");
    const raw = encode(mixed(envelope("base64", base64), envelope("quoted-printable", printable)));
    assert.deepEqual(documents(raw), { complete: true, parts: [bytes, bytes] });
  }
  const binary = Buffer.concat([Buffer.from(envelope("binary", "")), Buffer.from([0, 255, 10])]);
  assert.deepEqual(documents(binary), { complete: true, parts: [Uint8Array.of(0, 255, 10)] });
});

test("oracle: missing, ambiguous, truncated and unsupported evidence remains pending", () => {
  for (const data of ["not mail", "bad header\r\n\r\nx", "Content-Type: multipart/mixed\r\n\r\nx",
    "Content-Type: message/external-body\r\n\r\nurl", "Content-Type: a/b\nContent-Type: c/d\n\nbad",
    mixed("\r\none").replace("--outer--", "--outerX"), mixed("\r\none").replace("--outer--", ""),
    mixed("\r\none").replace("boundary=", "boundary=x; boundary="),
    mixed("\r\none", envelope("base64", "Zg")), mixed("\r\none", envelope("base64", "*Zg==")),
    envelope("base64", "Zh=="), envelope("base64", "Zg==YQ=="), envelope("quoted-printable", "broken="),
    envelope("quoted-printable", "=3Z"), envelope("x-unknown", "opaque")])
    assert.deepEqual(documents(encode(data)), pending);
});

test("oracle: size, depth and leaf limits reject the whole extraction without truncation", () => {
  const many = n => encode(mixed(...Array(n).fill("Subject: copy\r\n\r\nsame")));
  assert.equal(documents(many(32)).parts.length, 32);
  assert.deepEqual(documents(many(33)), pending);
  const nested = "Content-Type: message/rfc822\r\n\r\n";
  assert.deepEqual(documents(encode(nested.repeat(9) + "Subject: inner\r\n\r\ntext")), pending);
  const bytes = new Uint8Array(4 * 1024 * 1024 + 1);
  bytes.set(encode("Subject: size\r\n\r\n"));
  assert.equal(documents(bytes.subarray(0, -1)).complete, true);
  assert.deepEqual(documents(bytes), pending);
});
