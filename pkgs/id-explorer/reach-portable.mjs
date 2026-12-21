// Usage: node reach-portable.mjs after staging the browser game.
// Bundle the pinned relay runtime as a separate module worker so solo
// startup never contacts a server or instantiates the network guest.
import {build} from "esbuild";
import {createHash} from "node:crypto";
import {mkdir,readFile,writeFile} from "node:fs/promises";
import {relayHosts} from "./player/club/iroh-relays.mjs";

if(process.argv.length!==2) throw new Error("Usage: node reach-portable.mjs");
const base="built/try/";
const read=path=>readFile(base+path,"utf8");
const encoded=async path=>JSON.stringify((await readFile(base+path)).toString("base64"));
async function bundle(entry,options) {
  const result=await build({entryPoints:[base+"reach/"+entry+".mjs"],format:"esm",platform:"browser",
    bundle:true,write:false,minify:true,target:"es2022",...options});
  return result.outputFiles[0].text;
}
const worker=await bundle("iroh",{plugins:[{
  name:"embedded-relay",
  setup(esbuild) {
    esbuild.onLoad({filter:/iroh-web\.mjs$/},async ()=>{
      const source=await read("player/club/iroh-web.mjs");
      const pattern=/fetch\(\s*new URL\("\.\/iroh-web\.wasm",\s*import\.meta\.url\)\s*\)/;
      if(!pattern.test(source)) throw new Error("Expected the staged Iroh WASM loader");
      const wasm=await encoded("player/club/iroh-web.wasm");
      return {contents:source.replace(pattern,()=>
        "new Response(Uint8Array.from(atob("+wasm+"),c=>c.charCodeAt(0)))")};
    });
  },
}]});
const wrapped='"use strict";(async()=>{\n'+worker+
  '\n})().catch(e=>{console.error("Iroh initialization",e.name,e.message);self.postMessage({type:"close",reason:"Iroh initialization failed."})});';
const app=await bundle("app",{define:{
  "import.meta.reachGuest":await encoded("player/apps/aurora-reach-web.wasm"),
  "import.meta.reachWorker":JSON.stringify(wrapped),
}});
const hash=createHash("sha256").update(app).digest("base64");
const sources=relayHosts.map(host=>"https://"+host+"/ping wss://"+host+"/relay");
const policy=["default-src 'none'","script-src 'sha256-"+hash+"' 'wasm-unsafe-eval'",
  "style-src 'unsafe-inline'","worker-src blob:","connect-src "+sources.join(" "),
  "form-action 'none'","base-uri 'none'"].join("; ");
const css=await read("reach/reach.css");
const notices=await read("player/club/iroh-notices.txt");
const html=(await read("reach/index.html"))
  .replace(/<link rel="stylesheet" href="\.\/reach\.css"\s*\/?>/,()=>
    '<meta http-equiv="Content-Security-Policy" content="'+policy+'"><style>'+css+'</style>')
  .replace('<script type="module" src="./app.mjs"></script>',()=>'<script type="module">'+app+'</script>')
  .replace("Share invitations only", "Cloudflare opens the hosted game. Share invitations only")
  .replace("</body>",()=>"<template id=licenses>"+notices.replaceAll("&","&amp;").replaceAll("<","&lt;")+"</template></body>");
if(html.includes('src="./') || html.includes('href="./') || /<\/script/i.test(app)) throw new Error("Unbundled asset");
await mkdir("../../fleet-output",{recursive:true});
await writeFile("../../fleet-output/ID-Wake-Rush.html",html);
console.log("Aurora Reach file edition",Buffer.byteLength(html),"bytes");
