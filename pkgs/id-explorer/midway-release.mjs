// Shared by the publisher and the isolated two-game release fixture.
import {readFile,writeFile} from "node:fs/promises";
import {gzipSync,gunzipSync} from "node:zlib";
import {createHash} from "node:crypto";
import {join} from "node:path";
import {build} from "esbuild";
import {withCartridges} from "./offline-machines.mjs";
import {offlinePlayer} from "./offline-player.mjs";

export async function writeMidway(dir,games,modules) {
  const read = (name,encoding)=>readFile(join(dir,name),encoding);
  const wasm = Object.create(null);
  for (const {id} of games) {
    const raw = Buffer.from(modules[id],"base64");
    const packed = gzipSync(raw,{level:9});
    if (!gunzipSync(packed).equals(raw)) throw Error("Midway compression mismatch: "+id);
    wasm[id] = packed.toString("base64");
  }
const arcade = await build({
  entryPoints:[join(dir,"player/player.mjs")], format:"iife", bundle:true, minify:true,
  write:false, define:{MIDWAY_EDITION:JSON.stringify({catalog:games,wasm,compression:"gzip"})},
});
const arcadeScript = await withCartridges(arcade.outputFiles[0].text);
const playerCss =
  await read("player/player.css","utf8")+"\n"+
  await read("player/boards.css","utf8")+"\n"+
  await read("community/audio.css","utf8");
const shell = offlinePlayer(await read("player/index.html","utf8"))
  .replace("</head>",()=>`<meta http-equiv="Content-Security-Policy" content="default-src 'none'; script-src 'unsafe-inline' 'wasm-unsafe-eval'; style-src 'unsafe-inline'; form-action 'none'; base-uri 'none'">
    <style>*{box-sizing:border-box}body{margin:0;background:var(--bg);color:var(--text);font:16px system-ui}
    ${playerCss}</style></head>`)
  .replace("</body>",()=>"<script>"+arcadeScript+"</script></body>");
if (/\b(?:href|src)="/.test(shell.split("<script>")[0])) throw new Error("External Midway resource");
const size = Buffer.byteLength(shell);
if (size > 25*1024*1024) throw Error("Midway exceeds the 25 MiB asset limit: "+size+" bytes");
console.log("Offline Midway:",games.length,"games,",size,"bytes");
await writeFile(join(dir,"midway.download"),shell);
// Lock the worker to exactly the reviewed games and bytes in this build.
const release = {
  games:games.map(game=>game.id),
  digest:Array.from(createHash("sha256").update(shell).digest()),
  script:createHash("sha256").update(arcadeScript).digest("base64"),
};
const worker = await readFile("player/cabinet-sw.js","utf8");
await writeFile(join(dir,"player/cabinet-sw.js"),worker+"\nconst release = "+JSON.stringify(release)+";\n");
}
