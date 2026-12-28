// Reopen an installation from local signed material. Admission roots,
// account, current publication, eligibility, policy, clearance and keys
// are supplied independently by the trusted host on every new lifetime.
import { bootHistory } from "../graph/boot-cache.mjs";
import { digest } from "../graph/pack.mjs";
import { requireRead as check } from "../graph/read-pull.mjs";

const schema = "id.boot-history/v1";
const pin = plan=>digest(new TextEncoder().encode(JSON.stringify(["id.boot/v1",plan])));

export async function keepOfflineHistory({ cache,plan,title,host,pack,signal,active,release }) {
  function current() {
    active();
    check(release.current(),"offline-denied");
  }
  current();
  const binding = await host.resolve(plan.query);
  current();
  const manifest = await host.read(release.manifest);
  current();
  const signed = await host.admission(release.artifact);
  current();
  check(binding?.id===release.binding && manifest?.bytes instanceof Uint8Array &&
    manifest.bytes.length<=65536 && signed?.signature instanceof Uint8Array &&
    signed.signature.length===64 && typeof signed.record==="string","offline-plan");
  const plans = {};
  for (const id of [plan.boot,...plan.late]) {
    const source = await pack(id,signal);
    current();
    check(pin(source.plan)===id,"offline-plan");
    plans[id] = source.plan;
  }
  await bootHistory(cache,plan.id,{ schema,plan,title,plans,
    binding:{ id:binding.id,signed:binding.signed,receipt:binding.receipt,chain:binding.chain },
    manifest:{ file:manifest.file,bytes:[...manifest.bytes] },artifact:release.artifact,
    admission:{ record:signed.record,signature:[...signed.signature] } });
  current();
}

export function useOfflineHistory(runtime) {
  return { ...runtime,history:true,keepHistory:false,selection:undefined,forListing:undefined,
    async lookup(id,signal) {
      signal?.throwIfAborted();
      const row = await bootHistory(runtime.cache,id);
      signal?.throwIfAborted();
      check(row?.schema===schema && row.plan.id===id,"offline-incomplete");
      return { ...row.plan,title:row.title };
    } };
}

export async function readOfflineHistory(cache,id,host,pack) {
  const row = await bootHistory(cache,id);
  check(row?.schema===schema && row.plan.id===id,"offline-incomplete");
  return {
    host:{ ...host,
      resolve:query=>query.pin?.binding===row.binding.id ? row.binding : null,
      read:key=>key===row.plan.query.pin.target ?
        { file:row.manifest.file,bytes:new Uint8Array(row.manifest.bytes) } : null,
      admission:key=>key===row.artifact ?
        { record:row.admission.record,signature:new Uint8Array(row.admission.signature) } : null,
    },
    async pack(key,signal) {
      const plan = row.plans[key];
      check(plan && pin(plan)===key,"offline-plan");
      const authority = await pack(key,signal);
      return { ...authority,request:undefined,plan };
    },
  };
}
