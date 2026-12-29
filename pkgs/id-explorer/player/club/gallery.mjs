import { midway } from "../midway.mjs";
import { makeTiles } from "../tiles.mjs";
import { drawLoom } from "../loomdeep.mjs";
import { clubBoard } from "./view.mjs";

import { canPair } from "./pair.mjs";
import { hasOverride } from "../../community/target.mjs";
import { classics, gardenListing } from "./classics.mjs";
import { atlas } from "./atlas.mjs";
import { gardenPreview } from "./garden.mjs";
import { createGridCanvas, drawCoverFallback } from "./grid-canvas.mjs";

export const hasInvite = id=>canPair(id,midway.get(id));
const groups = new Map([
  ["boards","Board games"],["cards","Cards"],["dice","Dice"],
  ["casino","Casino"],["arcade","Arcade"],["console","16-bit adventures"],
  ["sports","Sports"],["strategy","Strategy"],["puzzles","Puzzles"],
]);
const rules = {
  "ribbon-rush": "Fruit & ribbon chase",
  "orbit-sweep": "Falling star sprint",
  "domino-docks": "Cargo dominoes",
  "ice-crown": "Last skater standing",
  "brass-darts": "101 double out",
  "vault-dice": "Six dice contracts",
  "lantern-lanes": "Ten-pin bowling",
  "tide-merge": "Sliding tiles",
  "rune-caverns": "Dungeon crawler",

  "euchre-table": "Partnership Euchre",
  "quarry-four": "Four-way alignment",
  "compass-flip": "Disc capture",
  "citadel-race": "Four-way pawn race",
  "coral-casino": "Twenty-One tournament",
  "summit-bluff": "Liar’s dice",
  "harbor-auction": "Sealed bids",
  "burrow-bell": "Tunnel chase",
  "volt-vault": "Platform adventure",
  "comet-rally": "Circuit racing",

  "morris-mill": "Three men's morris",
  "pebble-sow": "Sowing & capture",
  "lantern-boxes": "Dots and boxes",
  "crown-crossing": "Pawn race",
  "orchard-eights": "Crazy eights",
  "pyramid-sun": "Pyramid solitaire",
  "pairs-parlor": "Memory pairs",
  "crest-tricks": "Trick-taking",
  "shutter-nine": "Shut the box",
  "pig-picnic": "Pig",
  "summit-dice": "Route climbing",
  "fleet-five": "Ship, captain & crew",
  "velvet-twenty-one": "Blackjack",
  "moon-wheel": "Roulette",
  "twin-banco": "Baccarat",
  "gilded-draw": "Draw poker",
  "honey-run": "Pollen chase",
  "pinwheel-pier": "Twin-ball pinball",
  "rain-diver": "Vertical dive",
  "paper-comet": "Thermal gliding",
  "crank-castle": "Co-op platformer",
  "glimmer-otter": "River exploration"
};
const original = {
  "night-ferryman":"arcade", "dockyard-dash":"arcade", "lantern-karts":"arcade",
  switchback:"arcade", "drift-salvage":"arcade", faultline:"arcade",
  "bellhop-peak":"console","tidal-abbey":"console", "glass-orchard":"boards",
  "tide-lines":"boards", cairn:"boards","prism-quay":"puzzles","delta-works":"puzzles",
  "cistern-keep":"strategy", emberhold:"strategy", loomdeep:"strategy",
};
const family = (id,game)=>game.family || original[id] || "arcade";
const library = new Map([...midway,...classics]);
const grouped = [...groups].map(([key,label])=>[key,label,
  [...library].filter(([id,game])=>family(id,game)===key)]);

export function modeOf(id,game) {
  if (game.mode) return game.mode;
  if (game.seats) return id==="loomdeep" ? "Solo or duel" : "Hotseat or paired";
  if (id==="cairn") return "Hotseat";
  if (id==="dockyard-dash" || id==="lantern-karts") return "Simultaneous";
  return "Solo";
}

export function populatePicker(picker) {
  for (const [,label,games] of grouped) {
    if (!games.length) continue;
    const group=document.createElement("optgroup");
    group.label=label;
    for(const [id,{name}] of games) group.append(new Option(name,id));
    picker.append(group);
  }
}

function elem(tag,cls,content) {
  const node=document.createElement(tag);
  if (cls) node.className=cls;
  if (content) node.textContent=content;
  return node;
}
function button(cls,text,click) {
  const el=elem("button",cls,text);
  el.type="button";
  el.addEventListener("click",click);
  return el;
}

// Opening boards are data baked into the release. Rendering these small
// thumbnails needs no second instance of a game or extra requests for WASM.
export function thumbnail(id,game,opening,width=240) {
  const safeWidth=Number.isFinite(width) && width>0 ? Math.max(1,Math.round(width)) : 240;
  const safeHeight=Math.max(1,Math.round(safeWidth*.6));
  const scale=Math.max(1,Math.min(3,Math.ceil(safeWidth/480)));
  const holder=elem("div","shelf-cover");
  holder.setAttribute("aria-hidden","true");
  const info=game||classics.get(id);
  const pre=elem("pre");
  pre.dataset.scale=String(scale);
  if (id==="garden") {
    const art=elem("canvas");
    art.width=safeWidth; art.height=safeHeight;
    gardenPreview(art);
    pre.append(art);
  } else if (classics.has(id) && opening) {
    const art=atlas(id)(opening.view,opening.state,scale);
    if (art) pre.append(art);
  } else if (id==="loomdeep" && opening && typeof opening==="object") {
    try { drawLoom(pre,opening,1,()=>{}); } catch { /* Fall through to stylized cover. */ }
  } else if (opening) {
    pre.textContent=opening;
    if (game?.family) clubBoard()(pre,id,game.family,true);
    else makeTiles(()=>{})(pre,id,true);
  }
  if (!pre.querySelector("canvas") && typeof opening==="string" && opening.length>0) {
    try { createGridCanvas(id,null)?.(pre,opening,null,true); } catch { /* Fall through to stylized cover. */ }
  }
  const source=pre.querySelector("canvas");
  const image=elem("canvas");
  image.width=safeWidth;
  image.height=safeHeight;
  const ctx=image.getContext("2d");
  if (ctx) {
    if (source && source.width>0 && source.height>0) {
      // No game events, interactive elements or listeners in the cover.
      const scale=Math.min(image.width/source.width,image.height/source.height);
      const w=Math.round(source.width*scale), h=Math.round(source.height*scale);
      ctx.drawImage(source,Math.floor((image.width-w)/2),Math.floor((image.height-h)/2),w,h);
    } else {
      drawCoverFallback(ctx,image.width,image.height,id,info,opening);
    }
    holder.append(image);
  }
  return holder;
}

export async function gallery(host,{choose,current,close,download}) {
  const title=elem("h1","shelf-title","Midway");
  const top=elem("div","shelf-top");
  top.append(title,elem("span","shelf-mark",(library.size+(download?1:0))+" GAMES"));
  if (close) top.append(button("shelf-return","Back to game",close));
  if (download) {
    const link=elem("a","shelf-download",library.size+" games offline ↓");
    link.href="/try/midway.download";
    link.download="ID-Midway.html";
    top.append(link);
  }
  const publicLinks=download && !hasOverride(new URL(location.href).searchParams);
  const search=elem("input","shelf-search");
  search.type="search";
  search.setAttribute("aria-label","Search games");
  search.placeholder="Search by game or rule";
  const duo=button("shelf-duo","Two players",()=>{
    duo.setAttribute("aria-pressed",String(duo.getAttribute("aria-pressed")!=="true"));
    filter();
  });
  duo.setAttribute("aria-pressed","false");
  const invites=button("shelf-invites","Friend links",()=>{
    invites.setAttribute("aria-pressed",String(invites.getAttribute("aria-pressed")!=="true"));
    filter();
  });
  invites.setAttribute("aria-pressed","false");
  invites.hidden=!publicLinks;
  const four=button("shelf-four","Four players",()=>{
    four.setAttribute("aria-pressed",String(four.getAttribute("aria-pressed")!=="true"));
    filter();
  });
  four.setAttribute("aria-pressed","false");
  const tools=elem("div","shelf-tools");
  tools.append(search,duo,four,invites);
  const tabs=elem("nav","shelf-tabs");
  tabs.setAttribute("aria-label","Game categories");
  let selected="";
  for(const [key,label] of [["","All"],...groups]){
    const tab=button("",label,()=>{
      selected=key;
      filter();
    });
    tab.dataset.family=key;
    tabs.append(tab);
  }
  const count=elem("p","shelf-count");
  count.setAttribute("role","status");
  const grid=elem("div","shelf-grid");
  const entries=[];
  function filter() {
    const term=search.value.trim().toLowerCase();
    const friends=invites.getAttribute("aria-pressed")==="true";
    const quartet=four.getAttribute("aria-pressed")==="true";
    const multiplayer=duo.getAttribute("aria-pressed")==="true";
    for(const tab of tabs.children) tab.setAttribute("aria-pressed",String(tab.dataset.family===selected));
    let found=0;
    for (const row of entries) {
      const match=(!selected || selected===row.key) && (!friends || row.invite) &&
        (!quartet || row.mode==="1–4 players") &&
        (!multiplayer || !["Solo","Sandbox"].includes(row.mode)) && row.index.includes(term);
      row.btn.hidden=!match;
      if(match) found++;
    }
    count.textContent=found
      ? found+(found===1?" game":" games")+(selected==="casino"?" · Fictional chips only. No cash value.":friends?" · Open a game, then choose Play with a friend.":" · Choose a game to play")
      : "No games match. Try a shorter search or a different category.";
  }
  search.oninput=filter;
  host.replaceChildren(top,tools,tabs,count,grid);
  let openings={};
  try { openings=(await import("./openings.mjs")).default; }
  catch { /* A catalog still works if a thumbnail module is unavailable. */ }
  for(const [key,label,games] of grouped) {
    for(const [id,game] of (download && key==="strategy" ? [["garden",gardenListing],...games] : games)) {
      const mode=modeOf(id,game);
      const invite=publicLinks && hasInvite(id);
      const btn=button("shelf-card","",()=>choose(id));
      btn.dataset.game=id;
      btn.dataset.family=key;
      btn.title=game.hint||game.description;
      if(id===current) btn.setAttribute("aria-current","true");
      const names=elem("span","shelf-label");
      names.append(elem("span","shelf-family",rules[id] || label),elem("strong","",game.name),
        elem("span","shelf-mode",mode+(game.caps?.includes("time.tick")?" · Live":"")+(invite?" · Invite":"")));
      btn.append(thumbnail(id,game,openings[id]),names);
      grid.append(btn);
      entries.push({key,btn,mode,invite,index:[id,game.name,label,rules[id],game.description,game.hint,mode].join(" ").toLowerCase()});
    }
  }
  filter();
}
