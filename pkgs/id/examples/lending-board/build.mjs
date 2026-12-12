// Usage: bun build.mjs NEW_FILE.html
import { readFileSync, writeFileSync } from "node:fs";
const out = process.argv[2];
if (process.argv.length !== 3 || !out.endsWith(".html")) throw Error("Expected new HTML path");
const read = file => readFileSync(new URL(file, import.meta.url));
const bytes = read("../../apps/lending/web/lending-web.wasm");
if (bytes.length > 16 * 1024 * 1024 || !WebAssembly.validate(bytes)) throw Error("Invalid module");
const bundle = await Bun.build({ entrypoints: [import.meta.dir + "/desk.mjs"], minify: true, target: "browser" });
if (!bundle.success || bundle.outputs.length !== 1) throw Error("Cannot bundle desk");
const script = (await bundle.outputs[0].text()).replace(/<\/script/gi, "<\\/script");
const html = read("board.html").toString()
  .replace("WASM_DATA", () => bytes.toString("base64"))
  .replace("/* APP */", () => script);
writeFileSync(out, html, {flag: "wx"});
