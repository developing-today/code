// Usage: bun standalone.mjs NEW_FILE.html (after building the Roc guest)
// Embeds the wasm32 build of ../flock-roc/web/main.roc (../roc-web-wasm/platform.roc)
// with ../roc-web-wasm/web/runtime.mjs; see ../roc-web-wasm/ABI.md for web_* ABI v1.
import { createHash } from "node:crypto";
import { readFileSync, writeFileSync } from "node:fs";

const output = process.argv[2];
if (process.argv.length !== 3 || !output.endsWith(".html")) {
  throw new Error("Usage: bun standalone.mjs NEW_FILE.html");
}
const read = path => readFileSync(new URL(path, import.meta.url), "utf8");
const guest = readFileSync(new URL("../flock-roc/web/flock.wasm", import.meta.url));
if (guest.length > 16 * 1024 * 1024 || !WebAssembly.validate(guest)) throw new Error("Invalid Wasm guest");
const bundle = await Bun.build({
  entrypoints: [import.meta.dir + "/live.mjs"],
  target: "browser", format: "esm", minify: true,
});
if (!bundle.success || bundle.outputs.length !== 1) throw new AggregateError(bundle.logs, "Bundle failed");

function body(path) {
  return read(path).split("<body>")[1].split("</body>")[0];
}
const live = body("live.html")
  .replace('href="index.html"', 'href="?player"')
  .replace(" Serve this example over HTTP after building flock.wasm.", "");
const player = body("index.html")
  .replace("</header>", '<a href="?live">Fly live</a></header>');
const style = read("flight.css") + "\nbody:not(.player) {\n" + read("live.css") +
  "\n}\nbody.player header { flex-wrap: wrap } body.player a { color: var(--aqua) }";

// Separate block scopes preserve each entry point's DOM references and listeners.
const script = `
if (location.search === "?player") {
  document.title = "Flight recorder · ID";
  document.body.className = "player";
  document.querySelector("main").replaceWith(document.querySelector("template").content);
  ${read("flight.js")}
} else {
  ${await bundle.outputs[0].text()}
}
`;
if (/<\/script/i.test(script) || /<\/style/i.test(style)) throw new Error("Unexpected closing tag");
const hash = value => "'sha256-" + createHash("sha256").update(value).digest("base64") + "'";
const html = `<!doctype html>
<html lang="en">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<meta http-equiv="Content-Security-Policy" content="default-src 'none'; script-src ${hash(script)} 'wasm-unsafe-eval'; style-src ${hash(style)}">
<title>Live flight · ID</title>
<style>${style}</style>
</head>
<body>
${live}
<template>${player}</template>
<script type="application/octet-stream" id="guest">${guest.toString("base64")}</script>
<script type="module">${script}</script>
</body>
</html>
`;
writeFileSync(output, html, { flag: "wx" });
console.log("Wrote", output, Buffer.byteLength(html), "bytes");
