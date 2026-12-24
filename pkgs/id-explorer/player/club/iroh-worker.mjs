// Loaded only after a player opts in. All relay traffic lives in this
// worker, which has a narrower set of destinations than a generic URL dialer.
import { Endpoint, EndpointAddr } from "./iroh-web.mjs";
import { relayHosts } from "./iroh-relays.mjs?v=public1";
import { peerMode, publicSeat } from "./peers.mjs?v=public1";

const relayUrls = relayHosts.map(name => "https://"+name+"/");
const encoder = new TextEncoder();
const hello = "id-midway-1";
let started = false, closed = false, endpoint, connection, writer, pulse;
let problem = "Could not connect to Iroh. Check your connection and try again.";

async function finish(reason) {
  if (closed) return;
  closed = true;
  clearInterval(pulse);
  self.postMessage({type:"close",reason});
  try { connection?.close(); } catch { /* already closed */ }
  try { await endpoint?.close(); } finally { self.close(); }
}

function write(line) {
  return writer.write(encoder.encode(line+"\n"));
}

// QUIC streams have no message boundaries. Count bytes before decoding
// so a fragmented multi-byte character is always read in a single frame.
async function* frames(stream) {
  const reader = stream.getReader();
  const decoder = new TextDecoder("utf-8",{fatal:true});
  const buffer = new Uint8Array(16384);
  let filled = 0;
  try {
    while (!closed) {
      const {value,done} = await reader.read();
      if (done) return;
      let offset = 0;
      while (offset < value.length) {
        const newline = value.indexOf(10,offset);
        const end = newline === -1 ? value.length : newline;
        if (filled + end-offset > buffer.length) throw new RangeError("Oversize peer frame");
        buffer.set(value.subarray(offset,end),filled);
        filled += end-offset;
        if (newline === -1) break;
        yield decoder.decode(buffer.subarray(0,filled));
        filled = 0;
        offset = end+1;
      }
    }
  } finally {
    reader.releaseLock();
  }
}

async function run({game,invite,nonce,listed}) {
  // The random invite label selects this single game session. Endpoints
  // are ephemeral and the ticket only names a fixed relay and a public ID.
  // Distinct protocol prevents relabeling an existing private seat as public.
  const alpn = (listed ? "id/midway/public/1/" : "id/midway/1/")+game+"/"+nonce;
  if (invite && (listed ? !publicSeat(invite,game) : peerMode(invite) !== "iroh")) return finish("Invalid invite.");
  const slot = invite ? Number(invite.split(".")[4]) : 4;
  const ep = await Endpoint.bind({alpns:invite ? [] : [alpn],relayUrls:[relayUrls[slot]]});
  if (closed) return ep.close();
  endpoint = ep;
  if (invite) {
    problem = "Could not join that Iroh game. Check that the host still has the table open.";
    const [,,,id,relay] = invite.split(".");
    const addr = new EndpointAddr(id,[relayUrls[Number(relay)]]);
    connection = await ep.connect(addr,alpn);
  } else {
    await ep.online();
    if (closed) return;
    const relay = relayUrls.findIndex(url => ep.addr.relayUrls.includes(url));
    if (relay < 0) return finish("Iroh has not found a home relay. Try again.");
    self.postMessage({type:"invite",code:[listed ? "p1" : "i1",game,nonce,ep.id,relay].join(".")});
    connection = await ep.accept();
  }
  if (closed || !connection) return finish("The Iroh connection closed.");
  problem = "The Iroh connection ended. Create a new invite to continue.";
  connection.closed.then(() => finish("The other player left or lost connection."));
  const stream = invite ? await connection.openBi() : await connection.acceptBi();
  if (closed) return;
  writer = stream.writable.getWriter();
  // Opening a QUIC stream alone is invisible to the peer until first write.
  if (invite) await write(hello);
  let ready = false;
  let last = Date.now();
  for await (const line of frames(stream.readable)) {
    if (closed) return;
    last = Date.now();
    if (!ready) {
      if (line !== hello) return finish("Incompatible game protocol.");
      if (!invite) await write(hello);
      ready = true;
      self.postMessage({type:"open"});
      pulse = setInterval(() => {
        if (Date.now()-last > 45000) return finish("The other player stopped responding.");
        write("").catch(() => finish(problem));
      },8000);
    } else if (line) self.postMessage({type:"data",line});
  }
  await finish(problem);
}

self.onmessage = ({data}) => {
  if (closed) return;
  if (data.type === "close") return finish("Disconnected.");
  if (data.type === "start" && !started) {
    started = true;
    run(data).catch(() => finish(problem));
  } else if (data.type === "data" && writer) {
    write(data.line).then(() => self.postMessage({type:"sent"}), () => finish(problem));
  }
};
self.postMessage({type:"ready"});
