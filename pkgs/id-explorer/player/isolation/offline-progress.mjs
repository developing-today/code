// Signed private progress only. No command log, view, replay or score is
// staged. The device keeps the owner's last local edit across restarts.
import { browserReconnect } from "../../graph/reconnect-browser.mjs";
import { startReconnect } from "../../graph/reconnect-client.mjs";
import { receiveUpload } from "../../graph/reconnect.mjs";
import { storeChunkedObject } from "../../graph/chunks.mjs";
import { partialStore } from "../../graph/partial.mjs";
import { digest } from "../../graph/pack.mjs";
import { maxBytes,validProgress } from "../saves.mjs";

const encode = value=>new TextEncoder().encode(JSON.stringify(value));
const parse = bytes=>new TextDecoder("utf-8",{ fatal:true }).decode(bytes);
const schema = "id.offline-progress/v1";
const priority = ["idle","paused","offline","retry","blocked","unresolved"];

export function syncNotices() {
  const states = new Map();
  let notify;
  function show() {
    const state = priority.findLast(value=>[...states.values()].includes(value));
    if (state) notify?.({ state });
  }
  return { observe(id,{ state }) { states.set(id,state); show(); },
    attach(listener) { notify = listener; show(); } };
}

// Use the same per-owner opt-out as community/private-saves.mjs. The
// public shell has no personalized body attribute or backup session.
function enabled(owner) {
  try {
    const suffix = localStorage.getItem("id-save-primary/v1")===owner ? "" : "/"+owner;
    return localStorage.getItem("id-save-paused/v1"+suffix)!=="yes";
  } catch { return false; }
}

export async function startOfflineProgress({ owner,account,key,plan,signal,submit,observe }) {
  const policy = digest(encode([schema,plan.id])).slice(-64);
  const allowed = ()=>!signal.aborted && account()===owner && enabled(owner);
  const { store,checkpoints } = await browserReconnect({ owner,account,policy,key,signal });
  const host = { owner,policy,account,signal,store,checkpoints,enabled:allowed,
    maxObjectBytes:maxBytes,authorize:allowed,observe,
    // The verified transfer requires a discrepancy reporter. The queue
    // quarantines the job. Only its aggregate state belongs in the UI.
    report:()=>observe({ state:"blocked" }),
    async upload(request,pull,abort) {
      return receiveUpload({ ...host,signal:abort,job:request.job,store:new Map(),
        async commit({ job,base,bytes }) {
          const payload = parse(bytes);
          const answer = await submit({ job,base,payload },abort,allowed);
          if (![200,409].includes(answer.status)) throw Error("Progress unavailable");
          const { head } = await answer.json();
          if (answer.ok && head!==digest(encode([schema,owner,plan.id,job,base,payload])))
            throw Error("Unexpected progress acknowledgement");
          return { ok:answer.ok,head,history:[{ id:head }] };
        } },request,pull);
    },
  };
  const client = startReconnect(host);
  function changed() {
    if (!allowed()) observe({ state:"paused" });
    void client.wake();
  }
  if (!allowed()) observe({ state:"paused" });
  addEventListener("id-backup-preference",changed,{ signal });
  addEventListener("storage",event=>{
    if (!event.key || event.key.startsWith("id-save-")) changed();
  },{ signal });
  async function latest() {
    const bytes = await store.get("latest");
    return bytes ? JSON.parse(parse(bytes)) : { revision:null,head:null };
  }
  return function session() {
    let revision;
    return {
      async read() {
        const saved = await latest();
        revision = saved.revision;
        return saved.snapshot;
      },
      async save(snapshot,lifetime) {
        const payload = JSON.stringify({ state:snapshot });
        if (!validProgress(plan.variant.appId,payload)) throw Error("Invalid progress");
        const live = AbortSignal.any([signal,lifetime]);
        await navigator.locks.request(client.tag+":edit",{ signal:live },async()=>{
          const prev = await latest();
          if (prev.revision!==revision) throw Error("Another tab changed this save");
          const job = crypto.randomUUID(), base = prev.head;
          let head = base;
          if (allowed()) {
            const { id,file } = await storeChunkedObject([new TextEncoder().encode(payload)],
              partialStore(store),{ maxBytes,signal:live });
            live.throwIfAborted();
            await client.queue(job,{ outgoing:[{ object:id,file,base }] });
            head = digest(encode([schema,owner,plan.id,job,base,payload]));
          }
          await store.set("latest",encode({ revision:job,head,snapshot }));
          revision = job;
        });
      },
    };
  };
}
