// Usage: node stage-flight.mjs TRY_DIR. Build the hosted camera and its
// self-contained download from the same source. Only explicit assets ship.
import {build} from "esbuild";
import {createHash} from "node:crypto";
import {mkdir,copyFile,readFile,writeFile} from "node:fs/promises";
import {join,resolve} from "node:path";
import {fileURLToPath} from "node:url";

if(process.argv.length!==3 || !process.argv[2] || process.argv[2].startsWith("-")) {
  throw Error("Usage: node stage-flight.mjs TRY_DIR");
}
const source=fileURLToPath(new URL("../id/examples/flock-view/",import.meta.url));
const sim=join(source,"simulator"), root=resolve(process.argv[2]), dest=join(root,"flight");
const read=file=>readFile(join(sim,file),"utf8");
async function bundle(file) {
  const {outputFiles}=await build({entryPoints:[join(sim,file)],bundle:true,write:false,
    format:"esm",target:"es2022",minify:true,legalComments:"none"});
  return outputFiles[0].text;
}
const [shell,css,app,worker]=await Promise.all([read("index.html"),read("sim.css"),bundle("sim.mjs"),bundle("thread.mjs")]);
if(/<\/script/i.test(app+worker) || /<\/style/i.test(css)) throw Error("Unexpected closing tag");
const hash=s=>"'sha256-"+createHash("sha256").update(s).digest("base64")+"'";
const policy="default-src 'none'; script-src "+hash(app)+"; worker-src blob:; style-src "+hash(css)+"; base-uri 'none'";
const html=shell.replace('<link rel="stylesheet" href="sim.css">',()=>
  '<meta http-equiv="Content-Security-Policy" content="'+policy+'"><style>'+css+'</style>')
  .replace('<script type="module" src="sim.mjs"></script>',()=>
    '<script type="application/octet-stream" id="worker-code">'+worker+'</script><script type="module">'+app+'</script>')
  .replace(/<a id="archive"[^>]*>[^<]*<\/a>/,"<span>Offline edition</span>");
if(html.includes('src="sim.mjs"') || !html.includes('id="worker-code"')) throw Error("Offline packaging failed");
await mkdir(join(dest,"recordings"),{recursive:true});
for(const f of ["index.html","flight.js","flight.css"]) await copyFile(join(source,f),join(dest,"recordings",f));
for(const f of ["index.html","sim.css","sim.mjs","landscape.mjs","engine.mjs","render.mjs","thread.mjs","saves.mjs"]) {
  await copyFile(join(sim,f),join(dest,f));
}
await writeFile(join(root,"flight.download"),html);

