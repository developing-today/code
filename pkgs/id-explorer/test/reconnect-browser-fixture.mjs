// Isolated loopback proof. A trusted fixture supplies its account key
// separately to the page and worker, never through the pending record.
import { browserReconnect } from "../graph/reconnect-browser.mjs";
import { listenReconnect, startReconnect } from "../graph/reconnect-client.mjs";
import { receiveUpload } from "../graph/reconnect.mjs";
import { storeChunkedObject } from "../graph/chunks.mjs";
import { partialStore } from "../graph/partial.mjs";

const owner = "browser-private-user", policy = "account-history";
export const newKey = ()=>crypto.subtle.generateKey({ name:"AES-GCM",length:256 },false,["encrypt","decrypt"]);

export async function device(key,actor) {
  const state = { account:owner, events:[], spans:[] };
  const access = { owner, policy, key, account:()=>state.account,
    authorize:()=>state.account===owner, report:()=>{ throw Error("unexpected quarantine"); } };
  const { store,checkpoints,close } = await browserReconnect(access);
  const host = {
    ...access, store, checkpoints,
    reconnectTrace: { observe: row => state.spans.push(row) },
    async closeReconnect() {
      close();
      if (actor==="worker") {
        const windows = await self.clients.matchAll({ includeUncontrolled:true,type:"window" });
        for (const client of windows) client.postMessage({ type:"drained",status:state.events.at(-1),spans:state.spans });
      }
    },
    background:actor==="foreground" ? { register(tag) {
      state.registration = window.registration.sync.register(tag);
      return state.registration;
    } } : undefined,
    observe:status=>{
      state.events.push(status);
      // Simulate the foreground disappearing after the server committed
      // but before the first acknowledgement reached the client.
      if (actor==="foreground" && status.state==="retry") state.client.close();
    },
    async upload(request,pull,signal) {
      const server = { ...access, signal, job:request.job, store:new Map(),
        async commit({ id,object,bytes }) {
          const response = await fetch("/commit",{ method:"POST",signal,
            headers:{ "x-operation":id, "x-client":actor }, body:bytes });
          if (!response.ok) throw Error("acknowledgement lost");
          return { ok:true, head:object, history:[{ id:object }] };
        } };
      return receiveUpload(server,request,pull);
    },
  };
  async function stage(job,text) {
    const bytes = new TextEncoder().encode(text);
    const { id,file } = await storeChunkedObject([bytes],partialStore(store),{ maxBytes:1<<20 });
    await state.client.queue(job,{ outgoing:[{ object:id,file,base:null }] });
  }
  const pending = ()=>checkpoints.pending(owner,policy,0);
  const start = ()=>{ state.client = startReconnect(host); return state.client.started; };
  return { host, state, store, close, stage, pending, start };
}

export function installWorker() {
  let current;
  self.addEventListener("install",event=>event.waitUntil(self.skipWaiting()));
  self.addEventListener("activate",event=>event.waitUntil(self.clients.claim()));
  self.addEventListener("message",event=>{
    if (event.origin!==self.location.origin || !(event.data instanceof CryptoKey)) return;
    current = event.data;
    event.ports[0].postMessage("ready");
  });
  listenReconnect(self,async ()=>current && (await device(current,"worker")).host);
}
