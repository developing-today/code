// Aurora Reach · Iroh gossip. Importing this module opens no connections.
// The transport runs in a dedicated worker after an explicit user action.
export const maxNeighbors = 8;
const zoneCount = 4096, maxBatch = 32, maxFrame = 4096;
const uint = (n, max) => Number.isSafeInteger(n) && n >= 0 && n < max;

export function validTicket(value) {
  return typeof value === "string" && value.length === 103 &&
    /^ar1\.[a-f0-9]{32}\.[a-f0-9]{64}\.[0-4]$/.test(value);
}

// Rebuild the message. Never forward other fields, like a name or account ID.
function clean(data) {
  if (!data || typeof data !== "object") return null;
  const {t,id,x,y,h,c,seq,z,mask} = data;
  if (t === "pose" && typeof id === "string" && /^[a-f0-9]{16}$/.test(id) &&
      uint(x,4096) && uint(y,4096) && uint(h,4) && uint(c,6) &&
      Number.isSafeInteger(seq) && seq >= 0) return {t,id,x,y,h,c,seq};
  if (!uint(z,zoneCount)) return null;
  if (t === "ask") return {t,z};
  if (t === "lights" && uint(mask,65536)) return {t,z,mask};
  return null;
}

function remember(map,key,value,max) {
  map.delete(key);
  map.set(key,value);
  if (map.size > max) map.delete(map.keys().next().value);
}

// A stalled link gets at most one dirty mask per zone and the latest
// position per nearby boat. Chatting with a slow peer can't stall the
// simulation. Each tick gives both ephemeral and permanent state a turn.
function outbox() {
  const lights = new Map(), nearby = new Map();
  return {
    enqueue(data,hops) {
      if (data.t === "lights") lights.set(data.z,data.mask);
      else remember(nearby,data.id ?? data.z,[hops,data],96);
    },
    drain() {
      const batch = [];
      for (const [key,entry] of nearby) {
        batch.push(entry);
        nearby.delete(key);
        if (batch.length === maxBatch/2) break;
      }
      for (const [z,mask] of lights) {
        batch.push([0,{t:"lights",z,mask}]);
        lights.delete(z);
        if (batch.length === maxBatch) break;
      }
      return batch;
    },
  };
}

// The only world-wide data are the 4096 grow-only light masks (8 KiB).
// Unlimited path length is safe for these: each bit can be learned once.
// Positions and lookups travel at most two edges, so a thousand distant
// boats do not produce a thousand updates on one player's phone.
export function gossip(deliver) {
  const neighbors = new Set(), known = new Uint16Array(zoneCount);
  const latest = new Map(), asked = new Map();
  let own, request;
  function route(from,data,hops,now) {
    if (data.t === "lights") {
      const merged = known[data.z] | data.mask;
      if (known[data.z] === merged) return;
      known[data.z] = merged;
      data = {t:"lights",z:data.z,mask:merged};
    } else if (data.t === "pose") {
      if (from && own?.id === data.id) return;
      if ((latest.get(data.id) ?? -1) >= data.seq) return;
      remember(latest,data.id,data.seq,256);
      if (!from) own = data;
    } else {
      if (!from) request = data;
      if (from && known[data.z]) {
        from.enqueue({t:"lights",z:data.z,mask:known[data.z]},0);
      }
      if (now-(asked.get(data.z) ?? -Infinity) < 1000) return;
      remember(asked,data.z,now,256);
    }
    if (from) deliver(data);
    if (data.t !== "lights" && !hops) return;
    for (const link of neighbors) {
      if (link !== from) link.enqueue(data,data.t === "lights" ? 0 : hops-1);
    }
  }
  return {
    get size() { return neighbors.size; },
    join() {
      if (neighbors.size >= maxNeighbors) return null;
      const link = outbox();
      neighbors.add(link);
      for (let z=0; z<known.length; z++) {
        if (known[z]) link.enqueue({t:"lights",z,mask:known[z]},0);
      }
      if (own) link.enqueue(own,1);
      if (request) link.enqueue(request,1);
      return link;
    },
    leave(link) { neighbors.delete(link); },
    send(value,now=Date.now()) {
      const data = clean(value);
      if (!data) return false;
      route(null,data,2,now);
      return true;
    },
    receive(link,batch,now=Date.now()) {
      if (!neighbors.has(link) || !Array.isArray(batch) || !batch.length || batch.length>maxBatch) return false;
      const ready=[];
      for (const item of batch) {
        if (!Array.isArray(item) || item.length !== 2 || !uint(item[0],2)) return false;
        const data = clean(item[1]);
        if (!data) return false;
        ready.push([data,item[0]]);
      }
      // No partial light changes, deliveries or forwards on a bad tail.
      for (const [data,hops] of ready) route(link,data,hops,now);
      return true;
    },
  };
}

// QUIC stream chunks can split UTF-8 characters or include several frames.
// Limit bytes before decoding. Empty frames serve as heartbeats.
export async function* frames(stream) {
  const reader = stream.getReader(), bytes = new Uint8Array(maxFrame);
  const decoder = new TextDecoder("utf-8",{fatal:true});
  let count = 0;
  try {
    for (;;) {
      const {value,done} = await reader.read();
      if (done) {
        if (count) throw new Error("Incomplete Iroh frame");
        return;
      }
      for (let offset=0; offset<value.length;) {
        const end = value.indexOf(10,offset);
        const chunk = value.subarray(offset,end<0 ? value.length : end);
        if (count + chunk.length > bytes.length) throw new Error("Oversized Iroh frame");
        bytes.set(chunk,count);
        count += chunk.length;
        if (end < 0) break;
        yield decoder.decode(bytes.subarray(0,count));
        count = 0;
        offset = end+1;
      }
    }
  } finally { reader.releaseLock(); }
}

export function mesh({invite,onTicket=()=>{},onMessage=()=>{},onStatus=()=>{},onPeers=()=>{}} = {}) {
  let workerURL;
  function releaseURL() {
    if(workerURL) URL.revokeObjectURL(workerURL);
    workerURL=null;
  }
  let worker, stopped=false, ready=false, pending=0;
  const before = new Map();
  const deadline = setTimeout(()=>stop("Iroh could not reach a relay. Try again."),45000);
  function stop(reason) {
    if (stopped) return;
    stopped=true;
    releaseURL();
    clearTimeout(deadline);
    before.clear();
    if (worker) {
      worker.postMessage({type:"close"});
      setTimeout(()=>worker.terminate(),1000);
    }
    onPeers(0);
    onStatus(reason);
  }
  function send(value) {
    const data=clean(value);
    if (stopped || !data || pending>=128) return false;
    if (!ready) {
      const key=data.t==="lights" ? data.z : data.t;
      if (data.t==="lights") data.mask |= before.get(key)?.mask ?? 0;
      if (!before.has(key) && before.size>=128) return false;
      before.set(key,data);
    } else {
      worker.postMessage({type:"send",data});
      pending++;
    }
    return true;
  }
  queueMicrotask(()=>{
    if (stopped) return;
    if (invite && !validTicket(invite)) return stop("Invalid Aurora Reach invite.");
    onStatus("Iroh · Opening relay");
    try {
      const embedded=import.meta.reachWorker;
      if(embedded) {
        // File origins can be opaque. Use a self-contained classic blob,
        // keeping the URL alive until the worker acknowledges startup.
        workerURL=URL.createObjectURL(new Blob([embedded],{type:"text/javascript"}));
        worker=new Worker(workerURL);
      } else {
        worker=new Worker(new URL("./iroh.mjs",import.meta.url),{type:"module"});
      }
      worker.onerror=()=>stop("Iroh could not start. Check your browser and connection.");
      worker.onmessage=({data})=>{
        if (stopped) return;
        switch (data.type) {
          case "ready":
            releaseURL();
            if (ready) break;
            ready=true;
            worker.postMessage({type:"start",invite:invite || null});
            for (const value of before.values()) send(value);
            before.clear();
            break;
          case "ticket":
            clearTimeout(deadline);
            onTicket(data.code);
            break;
          case "peers":
            onPeers(data.count);
            onStatus(data.count ? "Iroh · "+data.count+(data.count===1?" peer":" peers") : "Iroh · Waiting for crew");
            break;
          case "status": onStatus(data.message); break;
          case "data": onMessage(data.data); break;
          case "sent": pending--; break;
          case "close": stop(data.reason); break;
        }
      };
    } catch { stop("This browser cannot start Iroh."); }
  });
  return {send, close:()=>stop("Iroh disconnected.")};
}
