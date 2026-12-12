import apps from "./packaged.json" with {type:"json"};
import { platforms } from "../platforms/listings.mjs";

// The Everyday calculators retain their specialized forms and joint offline package.
export const bundled = [
  ...apps.filter(x=>!["bill-split","recipe-scaler","unit-price","savings-goal"].includes(x.id)).map(x=>{
    const asset = x.service ? null : "/try/player/apps/"+x.id+"-web.wasm";
    return {
      ...x, namespace:"id", name:x.id, kind:"app", featured:false,
      asset, filename:asset?.split("/").pop() ?? null,
      launch:x.service ? "/try/services/"+x.id+"/" : "/try/player/?app="+x.id,
      topology:"local", shards:1, capacity:null, audience:"", image:"", video:"",
      required:x.service ? [] : ["WebAssembly"], optional:x.permissions, pages:[],
      degraded:x.service ? "Local browser edition. No private service connection." :
        ["phpbb","irc"].includes(x.id) ? "The public room and local demo have separate forms. Local changes stay on this device unless you share a save." :
        x.permissions.length ? "Local session. Network, execution and private workspace capabilities are unavailable." : "",
    };
  }),
  ...platforms,
];
