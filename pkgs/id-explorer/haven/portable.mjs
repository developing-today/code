// Build the three offline pages from the same staged assets as Launchpad.
// Usage: node haven/portable.mjs ./starter-stage.<id>/try
import { readFile, writeFile } from "node:fs/promises";
import { join } from "node:path";
import { build } from "esbuild";
const dir=process.argv[2];
if (process.argv.length!==3 || !/^\.\/starter-stage\.[a-zA-Z0-9]+\/try$/.test(dir)) {
  throw Error("usage: node haven/portable.mjs ./starter-stage.<id>/try");
}
const site="https://id-launchpad.developing-today.workers.dev";
const policy=`<meta http-equiv="Content-Security-Policy" content="default-src 'none'; script-src 'unsafe-inline' 'wasm-unsafe-eval'; style-src 'unsafe-inline'; form-action 'none'; base-uri 'none'">`;
for (const name of ["haven","crew","signal"]) {
  const page=join(dir,name);
  const define={OFFLINE_SITE:JSON.stringify(site)};
  if (name==="haven") {
    const bytes=await readFile(join(dir,"player/apps/sky-courier-web.wasm"),"base64");
    define.SKY_COURIER_BYTES=JSON.stringify(bytes);
  }
  const result=await build({
    entryPoints:[join(page,"app.mjs")],format:"iife",bundle:true,write:false,minify:true,define,
  });
  const css=await readFile(join(page,"style.css"),"utf8");
  const script=result.outputFiles[0].text;
  const html=(await readFile(join(page,"index.html"),"utf8"))
    .replace(/<link rel="stylesheet" href="\.\/style\.css"\s*\/?>/,()=>policy+"<style>"+css+"</style>")
    .replace('<script type="module" src="./app.mjs"></script>',"")
    .replace(/<a\s+data-copy\s+[^>]*>[^<]*<\/a\s*>/,"<small>Offline edition · Shared links open Launchpad online.</small>")
    .replaceAll('href="/try/','href="'+site+'/try/')
    .replace("</body>",()=>"<script>"+script+"</script></body>");
  if (script.includes("/try/store/auth") || script.includes("/try/store/google.mjs")) throw Error("Sign-in dependency in offline edition");
  if (!html.includes(policy) || /<a\s+data-copy\b/.test(html) || /<\/script/i.test(script) ||
      /<script[^>]+src=|<link[^>]+stylesheet/.test(html)) throw Error("Incomplete offline edition: "+name);
  await writeFile(join(dir,name+".download"),html);
}
