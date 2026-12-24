// Usage: node --experimental-transform-types test/iroh-browser.mjs
// Run separately in a network-enabled Fleet job with playwright-core installed.
// Oracle: two separate browser contexts exchange ordered moves and UTF-8 game
// data over a real relayed connection under the hosted page and worker CSPs.
import assert from "node:assert/strict";
import { createServer } from "node:http";
import { execFileSync } from "node:child_process";
import { mkdir, mkdtemp, readFile, copyFile, writeFile, rm } from "node:fs/promises";
import { chromium } from "playwright-core";
import { starterResponse } from "../src/starter.ts";

if (process.argv.length !== 2) throw new Error("usage: node --experimental-transform-types test/iroh-browser.mjs");
const stage = await mkdtemp("./starter-stage.");
const dir = stage+"/try/player";
let browser, server;
try {
  await mkdir(dir+"/club",{recursive:true});
  await copyFile("player/club/peers.mjs",dir+"/club/peers.mjs");
  execFileSync(process.execPath,["stage-iroh.mjs",stage+"/try"],{stdio:"inherit"});
  // Only instrument this disposable test worker. Do not log invite codes,
  // peer identifiers, frame contents or relay query parameters.
  const worker = dir+"/club/iroh-worker.mjs";
  const source = await readFile(worker,"utf8");
  await writeFile(worker,[
    'import { initLogging } from "./iroh-web.mjs";',
    'initLogging("warn");',
    'self.addEventListener("securitypolicyviolation",e=>console.error("Worker policy",e.violatedDirective,e.blockedURI.split("?")[0]));',
    'self.addEventListener("unhandledrejection",e=>console.error("Worker promise",String(e.reason).slice(0,250)));',
    'console.log("Iroh worker ready");',
    'const fetchResource=self.fetch.bind(self);',
    'self.fetch=async (...args)=>{const u=new URL(args[0]?.url??args[0],location.href);try{const res=await fetchResource(...args);console.log("Worker response",u.host,u.pathname,res.status);return res;}catch(e){console.error("Worker fetch",u.host,u.pathname,e.message);throw e}};',
    'self.WebSocket=class extends WebSocket {constructor(...args){super(...args);const host=new URL(args[0]).host;console.log("Worker relay",host);for(const kind of ["open","error","close"])this.addEventListener(kind,e=>console.log("Worker socket",host,e.type,e.code))}};',
    source.replace('run(data).catch(() => finish(problem));','console.log("Iroh starting"); run(data).catch(e => { console.error("Worker error", e.code, e.message); finish(problem); });')
      .replace("const ep = await Endpoint.bind",'console.log("Iroh binding"); const ep = await Endpoint.bind')
      .replace("endpoint = ep;",'endpoint = ep; console.log("Iroh bound");')
      .replace("await ep.online();",'await ep.online(); console.log("Iroh online");'),
  ].join("\n"));
  await writeFile(dir+"/index.html",'<script type="module" src="./fixture.mjs"></script>');
  await writeFile(dir+"/fixture.mjs",[
    'import { peerLink } from "./club/peers.mjs";',
    'window.peerLink = peerLink;',
  ].join("\n"));
  const requests = [];
  server = createServer(async (req,res) => {
    const path = new URL(req.url,"http://localhost").pathname;
    if (path==="/favicon.ico") return res.writeHead(204).end();
    if (!/^\/try\/player\/(?:(?:club\/)?[a-z-]+\.(?:mjs|wasm))?$/.test(path)) return res.writeHead(404).end();
    console.log("Serving",path);
    requests.push(path);
    try {
      const result = await starterResponse(new Request("http://localhost"+path),{
        fetch:async () => new Response(await readFile(stage+path+(path.endsWith("/")?"index.html":"")),{
          headers:{"Content-Type":"text/html"},
        }),
      });
      res.writeHead(result.status,Object.fromEntries(result.headers));
      res.end(Buffer.from(await result.arrayBuffer()));
    } catch { res.writeHead(404).end(); }
  });
  await new Promise(resolve => server.listen(0,"127.0.0.1",resolve));
  const address = "http://127.0.0.1:"+server.address().port+"/try/player/";
  browser = await chromium.launch({executablePath:process.env.CHROME_BIN});
  const host = await browser.newPage();
  const guest = await browser.newPage();
  for (const page of [host,guest]) {
    page.on("pageerror",err => console.error(err.message));
    page.on("console",msg => console.log("Peer log",msg.text().slice(0,420)));
    page.on("requestfailed",req=>console.error("Failed request",new URL(req.url()).pathname,req.failure()?.errorText));
    page.setDefaultTimeout(52000);
    await page.goto(address);
    await page.waitForFunction(() => !!window.peerLink);
  }
  assert.equal(requests.some(url => url.includes("iroh")),false);
  const start = code => {
    window.result = {messages:[]};
    window.link = window.peerLink({
      game:"lantern-boxes",mode:"iroh",invite:code,
      onInvite:value => window.result.invite=value,
      onOpen:() => window.result.open=true,
      onMessage:msg => window.result.messages.push(msg),
      onClose:reason => window.result.closed=reason,
    });
  };
  async function expectReady(page,field) {
    await page.waitForFunction(f => window.result[f] || window.result.closed,field);
    const closed = await page.evaluate(() => window.result.closed);
    assert.ok(!closed,closed);
  }
  await host.evaluate(start,null);
  await expectReady(host,"invite");
  const invite = await host.evaluate(() => window.result.invite);
  assert.ok(invite.startsWith("i1.lantern-boxes."));
  assert.equal(invite.split(".")[4],"4");
  console.log("Iroh host connected to operator relay");
  await guest.evaluate(start,invite);
  await Promise.all([expectReady(guest,"open"),expectReady(host,"open")]);
  const state = {snapshot:"🌕".repeat(3950)};
  assert.equal(await host.evaluate(data => window.link.send(data),state),true);
  await guest.waitForFunction(() => window.result.messages.length === 1);
  assert.deepEqual(await guest.evaluate(() => window.result.messages[0]),state);
  const moves = Array.from("xxxdxxxxxxxxx",(key,i)=>({i,key}));
  assert.equal(await guest.evaluate(list => list.every(move => window.link.send(move)),moves),true);
  await host.waitForFunction(n => window.result.messages.length === n,moves.length);
  assert.deepEqual(await host.evaluate(() => window.result.messages),moves);
  assert.equal(requests.filter(url => url.endsWith("/iroh-web.wasm")).length,2);
  await guest.evaluate(() => window.link.close());
  await host.waitForFunction(() => !!window.result.closed);
  console.log("Iroh browser relay OK · two independent contexts, 13 moves, 15.8 KB UTF-8 state, disconnect");
} finally {
  await browser?.close();
  server?.close();
  await rm(stage,{recursive:true,force:true});
}
