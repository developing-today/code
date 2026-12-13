import { everyday } from "./everyday.mjs";
import apps from "./packaged.json" with {type:"json"};
import { platforms } from "../platforms/listings.mjs";
import { classics, gardenListing } from "../player/club/classics.mjs";

// The Everyday calculators retain their specialized forms and joint offline package.
export const bundled = [
  ...apps.filter(x=>!everyday.includes(x.id)).map(x=>{
    const asset = x.service ? null : "/try/player/apps/"+x.id+"-web.wasm";
    const game = classics.get(x.id);
    // Reach uses the same pure WASM guest in its own sailing client.
    // All sectors belong to one ocean, with no launch-time shard choice.
    const reach = x.id === "aurora-reach";
    return {
      ...x, namespace:"id", name:x.id, kind:"app", featured:false,
      description:game?.description ?? x.description,
      asset, filename:asset?.split("/").pop() ?? null,
      launch:x.id==="sprite-studio" ? "/try/sprites/" : reach ? "/try/reach/" : x.id==="sky-courier" ? "/try/haven/" : x.service ? "/try/services/"+x.id+"/" : "/try/player/?app="+x.id,
      topology:reach ? "global" : "local", shards:1, capacity:null, audience:reach ? "Solo sailors and shared crews" : "", image:"", video:"",
      required:x.id==="sprite-studio" ? ["Canvas"] : reach ? ["WebAssembly","Canvas"] : x.service ? [] : ["WebAssembly"],
      optional:x.id==="sprite-studio" || reach || x.id==="sky-courier" ? ["Network","Local storage"] : x.permissions, pages:[],
      degraded:x.id==="sprite-studio" ? "Draw and save on this device. Sign in to publish a shareable sprite." : reach ? "Sail solo without a connection after loading. Cloudflare and Iroh voyages require a network." :
        x.id==="sky-courier" ? "Fly solo without signing in. Visit Drift Haven on Launchpad to trade with neighbors." : x.service ? "Local browser edition. No private service connection." :
        ["phpbb","irc"].includes(x.id) ? "The public room and local demo have separate forms. Local changes stay on this device unless you share a save." :
        x.permissions.length ? "Local session. Network, execution and private workspace capabilities are unavailable." : "",
    };
  }),
  // This world lives on the public service. No WASM download, local
  // snapshot or room picker can stand in for the shared garden.
  {
    id:"garden", namespace:"id", name:"garden", title:gardenListing.name,
    description:gardenListing.description, launch:"/try/player/?app=garden",
    kind:"app", platforms:["Web"], version:"1", featured:false,
    required:["Canvas","Network"], optional:[], pages:[], image:"", video:"",
    topology:"global", shards:1, capacity:null, audience:"One shared garden",
    degraded:"Connect to the public garden to plant flowers and see other players’ changes.",
    asset:null, filename:null,
  },
  ...platforms,
];
