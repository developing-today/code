import { everyday } from "./everyday.mjs";
import apps from "./packaged.json" with {type:"json"};
import { platforms } from "../platforms/listings.mjs";
import { profiles } from "../platforms/profiles.mjs";
import { classics, gardenListing } from "../player/club/classics.mjs";

const REPO_BASE_URL = "https://github.com/developing-today/code";
const SHA40_RE = /^[0-9a-f]{40}$/;
const FALLBACK_SOURCE_COMMIT = "cf1e57b238dff7da2bb4ef33a8fcd92c9882cfd2";

export const REPO_SOURCE_COMMIT = SHA40_RE.test(apps[0]?.sourceCommit || "")
  ? apps[0].sourceCommit
  : FALLBACK_SOURCE_COMMIT;
export const REPO_DEFAULT_LICENSE = "MIT OR Apache-2.0";
export const REPO_DEFAULT_AUTHOR = "developing.today LLC & contributors";
export const REPO_DEFAULT_COPYRIGHT = "Copyright developing.today LLC & contributors to the project.";

export function buildRepoSourceUrl(sourcePath, commit = REPO_SOURCE_COMMIT) {
  if (typeof commit !== "string" || !SHA40_RE.test(commit)) {
    throw new TypeError(`buildRepoSourceUrl requires a 40-char lowercase hex commit SHA, got ${String(commit)}`);
  }
  const cleanPath = String(sourcePath || "").replace(/^\/+|\/+$/g, "");
  if (!cleanPath) {
    throw new TypeError("buildRepoSourceUrl requires a non-empty sourcePath");
  }
  return `${REPO_BASE_URL}/tree/${commit}/${cleanPath}`;
}

function repoProvenance(sourcePath) {
  return {
    license: REPO_DEFAULT_LICENSE,
    licenseSource: "repo-default",
    author: REPO_DEFAULT_AUTHOR,
    copyright: REPO_DEFAULT_COPYRIGHT,
    sourcePath,
    sourceCommit: REPO_SOURCE_COMMIT,
    sourceUrl: buildRepoSourceUrl(sourcePath, REPO_SOURCE_COMMIT),
  };
}

const profilePathById = new Map(profiles.map(p => [p.id, p.path]));

// The Everyday calculators retain their specialized forms and joint offline package.
export const bundled = [
  ...apps.filter(x=>!everyday.includes(x.id)).map(x=>{
    const asset = x.service ? null : "/try/player/apps/"+x.id+"-web.wasm";
    const game = classics.get(x.id);
    // Reach uses the same pure WASM guest in its own sailing client.
    // All sectors belong to one ocean, with no launch-time shard choice.
    const reach = x.id === "aurora-reach";
    const studio = x.id === "sprite-studio";
    const notebook = x.id === "notebook";
    return {
      ...x, namespace:"id", name:x.id, kind:"app", featured:false,
      description:notebook ? "Mix notes and calculations. Edit cells, run them in order or by dependency, and save a Jupyter notebook file." :
        game?.description ?? x.description,
      asset, filename:asset?.split("/").pop() ?? null,
      launch:studio ? "/try/sprites/" : reach ? "/try/reach/" : x.id==="sky-courier" ? "/try/haven/" : x.service ? "/try/services/"+x.id+"/" : "/try/player/?app="+x.id,
      topology:reach ? "global" : "local", shards:1, capacity:null, audience:reach ? "Solo sailors and shared crews" : "", image:"", video:"",
      required:studio ? ["Canvas"] : reach ? ["WebAssembly","Canvas"] : x.service ? [] : ["WebAssembly"],
      optional:notebook ? ["Local storage"] :
        studio || reach || x.id==="sky-courier" ? ["Network","Local storage"] : x.permissions, pages:[],
      degraded:studio ? "Draw and save on this device. Sign in to publish a shareable sprite." :
        notebook ? "The browser runs Roclet expressions locally. Python kernels and rich outputs are unavailable." :
        reach ? "Sail solo without a connection after loading. Cloudflare and Iroh voyages require a network." :
        x.id==="sky-courier" ? "Fly solo without signing in. Visit Drift Haven on Launchpad to trade with neighbors." : x.service ? "Local browser edition. No private service connection." :
        ["phpbb","irc"].includes(x.id) ? "Connect to the public room to read and send posts. Offline changes stay separate from the room." :
        x.permissions.length ? "Runs on this device without access to network services, code execution or private workspaces." : "",
    };
  }),
  // This world lives on the public service. No WASM download, local
  // snapshot or room picker can stand in for the shared garden.
  {
    id:"garden", namespace:"id", name:"garden", title:gardenListing.name,
    description:gardenListing.description, launch:"/try/player/?app=garden",
    kind:"app", platforms:["Web"], version:"1", featured:false,
    category:"game", primaryGenre:"social", genres:["social","sandbox","simulation"],
    topics:["simulations","garden"], hosts:["canvas-screen"],
    tags:["social","sandbox","simulation","cozy","multiplayer","garden"],
    cabinetIcon:"/try/store/cabinet-icons/garden.svg",
    required:["Canvas","Network"], optional:[], pages:[], image:"", video:"",
    topology:"global", shards:1, capacity:null, audience:"One shared garden",
    degraded:"Connect to the public garden to plant flowers and see other players’ changes.",
    asset:null, filename:null,
    ...repoProvenance("pkgs/id-explorer/player/club"),
  },
  {
    id:"driftline", namespace:"id", name:"driftline", title:"Driftline",
    description:"Skim a moonlit river in real time. Chase gold, dodge rocks and dash through three currents solo or with a friend.",
    launch:"/try/live/", kind:"app", platforms:["Web"], version:"1", featured:false,
    category:"game", primaryGenre:"arcade", genres:["arcade","action"],
    topics:["arcade"], hosts:["canvas-screen","wasm"],
    tags:["arcade","action","game","racing","real-time","multiplayer","co-op"],
    cabinetIcon:"/try/store/cabinet-icons/driftline.svg",
    required:["WebAssembly","Canvas"], optional:["Network","Local storage"], pages:[], image:"", video:"",
    topology:"local", shards:1, capacity:2, audience:"One or two pilots",
    degraded:"Solo runs offline. Choose a Cloudflare room on Launchpad, a browser Iroh invite or a second tab for co-op.",
    asset:"/try/driftline.download", filename:"ID-Driftline.html",
    ...repoProvenance("pkgs/id-explorer/live"),
  },
  {
    id:"super", namespace:"id", name:"super", title:"Super",
    description:"Meet up at the hotel, catch a match on the pitch or take a turn at the arcade.",
    launch:"/try/super/", kind:"app", platforms:["Web"], version:"1", featured:true,
    category:"social", primaryGenre:"social", genres:["social","arcade","sandbox"],
    topics:["communication","arcade"], hosts:["canvas-screen"],
    tags:["social","arcade","sandbox","multiplayer","hotel"],
    cabinetIcon:"/try/store/cabinet-icons/super.svg",
    required:["Canvas"], optional:["Network","Local storage"], pages:[], image:"", video:"",
    topology:"global", shards:1, capacity:96, audience:"Shared hotel",
    degraded:"Offline play is local. Reconnect to chat and share the room.",
    asset:null, filename:null,
    ...repoProvenance("pkgs/id-explorer/super"),
  },
  ...platforms.map(p => {
    const rawPath = profilePathById.get(p.id);
    const sourcePath = rawPath
      ? `pkgs/id/${String(rawPath).replace(/^\/+|\/+$/g, "")}`
      : "pkgs/id-explorer/platforms";
    return {
      ...p,
      ...repoProvenance(sourcePath),
    };
  }),
];
