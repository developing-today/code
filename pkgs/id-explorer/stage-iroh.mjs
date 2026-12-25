// Usage: node stage-iroh.mjs ./starter-stage.<id>/try
// Prepare the browser-only transport for a staged player. A pin avoids
// running third-party package scripts, including when rebuilding offline HTML.
import { createHash } from "node:crypto";
import { execFileSync } from "node:child_process";
import { copyFile, mkdtemp, readFile, rm, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join, dirname } from "node:path";
import { build } from "esbuild";

if (process.argv.length !== 3 || !/^\.\/starter-stage\.[a-zA-Z0-9]+\/try$/.test(process.argv[2])) {
  console.error("usage: node stage-iroh.mjs ./starter-stage.<id>/try");
  process.exit(2);
}
const dest = join(process.argv[2], "player/club");
const url = "https://registry.npmjs.org/@daviroo/iroh-web/-/iroh-web-0.1.2.tgz";
const integrity = "t2CkcjDgO5DIVC0A9dEX8s88BD3KayT8WA1Z0X587bn4aaSYA+K5yI7mVKT2JXVpsjI+ryL6475EWVbdfsedGw==";

async function download() {
  for (let attempt = 0; ; attempt++) {
    try {
      const response = await fetch(url, {signal: AbortSignal.timeout(30000)});
      if (!response.ok) throw new Error("Iroh package returned HTTP " + response.status);
      return new Uint8Array(await response.arrayBuffer());
    } catch (err) {
      if (attempt >= 2) throw err;
      await new Promise(resolve => setTimeout(resolve, 1000 << attempt));
    }
  }
}

const bytes = await download();
if (createHash("sha512").update(bytes).digest("base64") !== integrity) {
  throw new Error("Iroh package digest mismatch");
}
const stage = await mkdtemp(join(tmpdir(), "id-iroh-"));
try {
  execFileSync("tar", ["-xzf", "-", "-C", stage], {input: bytes});
  const pkg = join(stage, "package");
  for (const file of ["iroh-worker.mjs", "iroh-relays.mjs"]) {
    await copyFile(join("player/club",file), join(dest,file));
  }
  const license = "Contains @daviroo/iroh-web 0.1.2 from https://github.com/daviroo/iroh-web (MIT OR Apache-2.0).\n\n";
  await writeFile(join(dest, "iroh-notices.txt"), license +
    await readFile(join(pkg, "LICENSE-MIT"), "utf8") + "\n\n" +
    await readFile(join(pkg, "LICENSE-APACHE"), "utf8"));

  // wasm-pack's bundler target statically imports a WASM module. Supply
  // its actual import namespaces and obtain a separate fetch-on-use asset.
  let staged = false;
  await build({
    entryPoints: [join(pkg,"dist/index.js")],
    outfile: join(dest,"iroh-web.mjs"), format: "esm", bundle: true, minify: true,
    banner: {js:"/*! @daviroo/iroh-web v0.1.2, MIT OR Apache-2.0, see iroh-notices.txt */"},
    plugins: [{
      name:"iroh-wasm",
      setup(builder) {
        builder.onLoad({filter:/iroh_web_wasm_bg\.wasm$/}, async ({path}) => {
          const wasm = await readFile(path);
          const mod = await WebAssembly.compile(wasm);
          const modules = [...new Set(WebAssembly.Module.imports(mod).map(i => i.module))];
          const imports = modules.map((name,i) => "import * as m"+i+" from "+JSON.stringify(name)+";");
          const table = modules.map((name,i) => JSON.stringify(name)+":m"+i);
          const bindings = WebAssembly.Module.exports(mod).map(({name},i) =>
            "const x"+i+"=instance.exports["+JSON.stringify(name)+"]; export { x"+i+" as "+JSON.stringify(name)+" };");
          await writeFile(join(dest,"iroh-web.wasm"),wasm);
          staged = true;
          return {loader:"js",resolveDir:dirname(path),contents:[
            ...imports,
            'const result = await fetch(new URL("./iroh-web.wasm", import.meta.url));',
            'if (!result.ok) throw new Error("Iroh WASM unavailable");',
            "const {instance} = await WebAssembly.instantiate(await result.arrayBuffer(),{"+table.join(",")+"});",
            ...bindings,
          ].join("\n")};
        });
      },
    }],
  });
  if (!staged) throw new Error("Missing Iroh browser WASM");
} finally {
  await rm(stage, {recursive:true,force:true});
}
