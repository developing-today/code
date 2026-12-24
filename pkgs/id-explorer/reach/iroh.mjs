// This module runs only in an explicitly started browser worker. Its CSP
// permits the same fixed relays as the Midway invitation transport.
import {Endpoint, EndpointAddr} from "../player/club/iroh-web.mjs";
import {relayHosts} from "../player/club/iroh-relays.mjs";
import {frames, gossip, maxNeighbors, validTicket} from "./mesh.mjs";

const relayUrls=relayHosts.map(host=>"https://"+host+"/");
const hello="aurora-reach-1";
const protocol=nonce=>"id/reach/1/"+nonce;
const encoder=new TextEncoder();
const router=gossip(data=>self.postMessage({type:"data",data}));
const channels=new Map();
const peers=()=>self.postMessage({type:"peers",count:router.size});
const status=message=>self.postMessage({type:"status",message});
let started=false, stopped=false, endpoint;

async function stop(reason) {
  if (stopped) return;
  stopped=true;
  self.postMessage({type:"close",reason});
  for (const connection of channels.values()) connection.close();
  try { await endpoint?.close(); } finally { self.close(); }
}

// Handle each connection independently. Open and accept are both allowed
// on every endpoint, so losing the original host leaves other links alive.
async function attach(connection,outgoing) {
  const remote=connection.remoteId;
  if (stopped || channels.size>=maxNeighbors || channels.has(remote)) {
    connection.close();
    return;
  }
  channels.set(remote,connection);
  let writer, link, pulse, pending=false, ended=false;
  let lastRead=Date.now(), lastWrite=lastRead;
  const deadline=setTimeout(()=>disconnect(),20000);
  function disconnect() {
    if (ended) return;
    ended=true;
    clearTimeout(deadline);
    clearInterval(pulse);
    channels.delete(remote);
    if (link) { router.leave(link); peers(); }
    else if (outgoing && !stopped) status("Iroh · Could not join. Try a fresh invite.");
    connection.close();
  }
  function write(line) {
    lastWrite=Date.now();
    return writer.write(encoder.encode(line+"\n"));
  }
  // Only one outstanding write per connection. The next tick sends
  // coalesced values, even if a previous write took several ticks.
  function tick() {
    const now=Date.now();
    if (now-lastRead>45000 || (pending && now-lastWrite>15000)) return disconnect();
    if (ended || pending) return;
    const batch=link.drain();
    if (!batch.length && now-lastWrite<8000) return;
    pending=true;
    write(batch.length ? JSON.stringify(batch) : "").then(()=>{ pending=false; },disconnect);
  }
  connection.closed.then(disconnect);
  try {
    const stream=outgoing ? await connection.openBi() : await connection.acceptBi();
    if (ended) return;
    writer=stream.writable.getWriter();
    if (outgoing) await write(hello);
    let since=Date.now(), count=0;
    for await (const line of frames(stream.readable)) {
      if (ended) return;
      lastRead=Date.now();
      if (lastRead-since>=1000) { count=0; since=lastRead; }
      if (++count>40) break;
      if (!link) {
        if (line!==hello) break;
        if (!outgoing) await write(hello);
        if (ended) return;
        clearTimeout(deadline);
        link=router.join();
        if (!link) break;
        peers();
        pulse=setInterval(tick,100);
        tick();
      } else if (line && !router.receive(link,JSON.parse(line))) break;
    }
  } catch {
    // A reset or malformed frame ends this link only.
  } finally { disconnect(); }
}

async function dial(invite) {
  const [,nonce,id,index]=invite.split(".");
  const target=new EndpointAddr(id,[relayUrls[Number(index)]]);
  let expired=false;
  const deadline=setTimeout(()=>{
    expired=true;
    status("Iroh · Host unreachable. Check the invite and try again.");
  },45000);
  try {
    const connection=await endpoint.connect(target,protocol(nonce));
    if (expired || stopped) connection.close();
    else void attach(connection,true);
  } catch {
    if (!stopped && !expired) status("Iroh · Could not reach host. Try a fresh invite.");
  } finally { clearTimeout(deadline); }
}

async function listen(invite) {
  if (invite && !validTicket(invite)) return stop("Invalid Aurora Reach invite.");
  const nonce=Array.from(crypto.getRandomValues(new Uint8Array(16)),
    n=>n.toString(16).padStart(2,"0")).join("");
  const slot=invite ? Number(invite.split(".")[3]) : 4;
  endpoint=await Endpoint.bind({alpns:[protocol(nonce)],relayUrls:[relayUrls[slot]]});
  if (stopped) return endpoint.close();
  await endpoint.online();
  if (stopped) return;
  const index=relayUrls.findIndex(url=>endpoint.addr.relayUrls.includes(url));
  if (index<0) return stop("Iroh is offline. Check your connection.");
  self.postMessage({type:"ticket",code:["ar1",nonce,endpoint.id,index].join(".")});
  peers();
  if (invite) {
    status("Iroh · Joining crew");
    void dial(invite);
  }
  while (!stopped) {
    const connection=await endpoint.accept();
    if (!connection) break;
    void attach(connection,false);
  }
  if (!stopped) await stop("Iroh stopped listening.");
}

self.onmessage=({data})=>{
  if (stopped) return;
  if (data.type==="close") void stop("Iroh disconnected.");
  if (data.type==="start" && !started) {
    started=true;
    listen(data.invite).catch(()=>stop("Iroh could not start a relay connection."));
  }
  if (data.type==="send") {
    router.send(data.data);
    self.postMessage({type:"sent"});
  }
};
self.postMessage({type:"ready"});
