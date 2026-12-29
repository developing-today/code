// Bloom Commons. The network supplies bounded plot data, never commands,
// images or executable content. Only an acknowledged revision is durable.
const API = "/try/garden/api";
const SIDE = 32, SIZE = SIDE * SIDE, BATCH = 24;
const regions = [
  "Mill Meadow", "Cider Ridge", "Sea Glass Bay", "Firefly Fen",
  "Larkspur Vale", "Apricot Mesa", "Rainbell Coast", "Starling Wood",
  "Thistle Downs", "Copper Orchard", "Mistfall Lake", "Moonflower Moor",
  "Willow Fields", "Honeycomb Hill", "Bluebell Isles", "Lantern Hollow",
];
const tiles = [4, 8, 16, 32];
const tools = ["Poppy", "Sunny", "Iris", "Lily", "Water", "Nectar"];
const help = [
  "Plant in empty tiles. Drag to make a trail.",
  "Plant in empty tiles. Drag to make a trail.",
  "Plant in empty tiles. Drag to make a trail.",
  "Plant in empty tiles. Drag to make a trail.",
  "Tap or drag across buds to open their flowers.",
  "Visit sparkling flowers to collect today’s nectar."
];
const ink = "#102c36";
const petals = [
  ["#ffdcbe","#ff706d","#af3549"],
  ["#fff9ac","#ffca3d","#cd6029"],
  ["#fce3ff","#bb94ff","#7545b6"],
  ["#fcfff2","#8de9f1","#3999ca"],
];
const stages = ["Bare earth","Bud","In bloom","Nectar collected"];
const flowers = [
  [
    "..aaa...aaa..",
    ".abbbbaabbba.",
    "abbbbbbbbbbba",
    "abbbbcbbcbbba",
    "cbbbkyyykbbbc",
    "cbbkywwyykbbc",
    ".cbkyyyookbc.",
    ".abbkoookbbc.",
    "abbbbkkkbbbba",
    "cbbbbbcbbbbbc",
    ".ccbbc.cbbcc.",
    "...cc...cc..."
  ], [
    "..a...a...a..",
    "..ba.aba.ab..",
    "a.bbabbbabba.",
    "bbbkkoookkbbb",
    ".bkooyyoookb.",
    "abkoyoyoyokba",
    "cbkooyoyookbc",
    ".bkooyooookb.",
    "abbkkoookkbba",
    "c.bbbkkkbbbc.",
    ".cbb.cbc.bbc.",
    "..c...c...c.."
  ], [
    ".....aaa.....",
    "a...abbba...a",
    "ab..abbbba.ba",
    "abba.bbbbabba",
    "abbcbbybbcbbc",
    ".abccyyyccbc.",
    ".cbbbywybbbc.",
    "abbbbyyybbbba",
    "abcbbcccbbcba",
    "cc.abbbbbb.cc",
    "...cbbaabbc..",
    "....ccbbcc...",
    "......cc....."
  ], [
    "......a......",
    ".....aaa.....",
    "a...aabaa...a",
    "aa.aabbbaa.aa",
    "abaabbcbbabba",
    "aabbcyyycbbaa",
    "aabcywywycbaa",
    "caabcyyycbaac",
    "caabbbcbbbaac",
    ".caaabbbaaac.",
    "...ccaaacc...",
    ".....ccc....."
  ]
];
const sprout = [
  "...aaa...",
  "..abbba..",
  ".abbbbaa.",
  ".abbbbbb.",
  ".cbbbbbc.",
  "..gcbcg..",
  "...ggg..."
];
const stalk = [
  "......gk.......",
  "......gk....gg.",
  "......gk..gglg.",
  "gg....gk.glgg..",
  ".lgg..gkglgg...",
  ".glgg.gkgg.....",
  "..glgggk.......",
  "....glgk.......",
  "......gk......."
];
const drop = [
  "......a......",
  ".....awa.....",
  "....awaba....",
  "....awbba....",
  "...awbbbba...",
  "..awbbbbbba..",
  ".awbbbbbbbba.",
  ".awbbbbbbbba.",
  ".awbbbbbbbba.",
  ".abbbbbbbbca.",
  ".acbbbbbbcca.",
  "..accccccca..",
  "....aaaaa...."
];
const bee = [
  "...a.....a...",
  "..awa...awa..",
  "..awba.abwa..",
  "...abaaaba...",
  "....kkkkk....",
  "..kkyoyoakk..",
  ".kyykyokyyyk.",
  "koyokyokykok.",
  ".kooyookyyok.",
  "..kkkookkkk..",
  ".....kk......"
];
function sprite(c, x, y, rows, kind=1) {
  const [a,b,dark] = petals[kind-1];
  const colors = {a,b,c:dark,k:ink,y:"#ffe861",o:"#a65d2e",w:"#fffcec",g:"#99da45",l:"#4ca34e"};
  rows.forEach((line,j)=>{
    for(let i=0;i<line.length;) {
      let end=i+1;
      while(line[end]===line[i]) end++;
      if(line[i]!==".") {
        c.fillStyle=colors[line[i]];
        c.fillRect(x+i,y+j,end-i,1);
      }
      i=end;
    }
  });
}
function box(c,x,y,w,h,color) {
  c.fillStyle=color;
  c.fillRect(x,y,w,h);
}
function sparkle(c,x,y) {
  box(c,x-2,y,5,1,"#fff3a3");
  box(c,x,y-2,1,5,"#ffec6e");
  box(c,x,y,1,1,"#fff");
}
function plant(c,x,y,value,picked) {
  if(!value) return;
  const kind=(value-1)%4+1;
  box(c,x+6,y+19,12,2,"#23514a");
  box(c,x+8,y+21,8,1,"#23514a");
  sprite(c,x+5,y+11,stalk);
  if(value>4) {
    sprite(c,x+6,y+2,flowers[kind-1],kind);
    if(!picked) sparkle(c,x+20,y+4);
  } else {
    sprite(c,x+8,y+7,sprout,kind);
  }
}
function turf(c,x,y,n) {
  box(c,x,y,24,24,"#19493e");
  box(c,x+1,y+1,23,23,n%2 ? "#307355" : "#2e6d53");
  box(c,x+1,y+1,23,1,n%2 ? "#468861" : "#3d805a");
  box(c,x+1,y+23,23,1,"#275d4c");
  for(let k=0;k<8;k++) {
    const px=x+2+(n*9+k*13)%20;
    const py=y+3+(n*5+k*7)%18;
    box(c,px,py,2,1,k%3 ? "#38835a" : "#2a6047");
    if(k===0 || k===5) box(c,px,py-1,1,2,"#529559");
  }
  box(c,x+8,y+11,9,3,"#285549");
  box(c,x+10,y+10,5,5,"#285549");
  box(c,x+10,y+10,5,2,"#203d36");
  box(c,x+11,y+14,3,1,"#63964e");
}
function horizon(c,zone=0) {
  const skies=[
    ["#5683ce","#6dacf0","#99d7e6","#ffdfa1","#ffa77e"],
    ["#90588c","#e37872","#ffa970","#ffdb86","#ffd499"],
    ["#377893","#60aeae","#82d9c6","#bde4dc","#ffe3b7"],
    ["#21254d","#494388","#8b62a3","#ca87ac","#faa580"],
  ];
  for(const [row,color] of skies[zone%4].entries()) {
    box(c,0,row*10,240,10,color);
  }
  const dusk=zone%4===3;
  if(dusk) for(let k=0;k<12;k++) sparkle(c,(k*67+zone*13)%240,3+(k*11)%17);
  for(let y=-14;y<=14;y++) {
    const r=Math.round(Math.sqrt(14*14-y*y));
    box(c,168-Math.floor(zone/4)*15-r,23+y,2*r+1,1,dusk?"#dbf0ff":"#fff5b8");
  }
  for(const [x,y,w] of [[24,10,24],[72,23,37],[151,27,24],[187,11,32],[119,7,13]]) {
    box(c,x,y,w,2,"#ffe7bf");
    box(c,x+5,y-2,w/2|0,2,"#fff6d8");
  }
  for(let x=0;x<240;x++) {
    const y=Math.floor(29+7*Math.sin(x*.07)+4*Math.cos(x*.12));
    box(c,x,y,1,47-y,"#587990");
    const near=Math.floor(36+5*Math.cos(x*.08));
    box(c,x,near,1,47-near,"#305f60");
    box(c,x,near,1,2,"#71a469");
    const foreground=Math.floor(41+3*Math.sin(x*.06)+Math.sin(x*.17));
    box(c,x,foreground,1,48-foreground,"#193d47");
  }
  for(const [x,y] of [[41,28],[46,24],[58,27],[131,20],[220,29]]) {
    box(c,x,y,2,12,"#274349");
    for(let j=0;j<14;j++) {
      const r=1+(j*.32|0);
      box(c,x-r,y+j-5,r*2+1,1,"#245055");
      box(c,x-r,y+j-5,1,1,"#59a26f");
    }
  }
  // A little watering mill, with four contrasting blades.
  box(c,81,24,11,15,"#fff2c0");
  box(c,88,24,4,15,"#ec966a");
  box(c,84,31,3,8,ink);
  for(let j=0;j<9;j++) box(c,86-j,16+j,1+2*j,1,j===8?"#813e41":"#d75455");
  for(let i=0;i<4;i++) {
    c.save(); c.translate(86,23); c.rotate(i*Math.PI/2);
    for(let d=1;d<=10;d++) {
      box(c,d,-d,2,2,ink);
      if(d>=4) box(c,d-1,-d-2,2,2,"#fff3d2");
    }
    c.restore();
  }
  box(c,85,22,3,3,"#ffcd5a");
  sprite(c,193,17,bee,4);
}

export function gardenPreview(canvas, frame=0) {
  const c=canvas.getContext("2d");
  if(!c) return;
  c.save();
  c.scale(canvas.width/240,canvas.height/144);
  horizon(c);
  for(let j=0;j<4;j++) for(let i=0;i<10;i++) {
    const x=i*24, y=48+j*24, kind=1+(i+3*j)%4;
    const blooming=(i+j*2)%6 < 3+frame;
    turf(c,x,y,i+j);
    if(i!==7 || j!==1) plant(c,x,y,blooming?kind+4:kind,frame===2);
  }
  c.strokeStyle="#fff5ab"; c.lineWidth=2; c.strokeRect(169,73,22,22);
  sprite(c,174,77,frame===2?bee:drop,4);
  c.restore();
}

function icon(canvas, kind) {
  const c=canvas.getContext("2d");
  if(!c) return;
  if(kind<=4) plant(c,0,0,kind+4,true);
  else sprite(c,6,5,kind===5?drop:bee,4);
}
const clamp=(v,a,b)=>Math.min(b,Math.max(a,v));
const count=n=>n.toLocaleString();
const natural=n=>Number.isSafeInteger(n) && n>=0;
function checked(data,plot) {
  if(!data || data.plot!==plot || !natural(data.revision) ||
      !natural(data.planted) || !natural(data.bloomed) || data.planted>SIZE || data.bloomed>data.planted ||
      typeof data.cells!=="string" || data.cells.length!==SIZE || /[^0-8]/.test(data.cells) ||
      typeof data.harvested!=="string" || data.harvested.length!==SIZE || /[^01]/.test(data.harvested) ||
      !natural(data.nectar) || !/^\d{4}-\d{2}-\d{2}$/.test(data.day)) {
    throw Error("Incomplete plot");
  }
  return data;
}
export function freshPlot(incoming,old) {
  return !old || incoming.revision>old.revision ||
    (incoming.revision===old.revision && incoming.day>=old.day);
}

// Project only local intent onto the latest accepted server tile. Applying a
// move twice or racing another visitor can never overwrite a chosen species.
export function gardenMove(value,kind) {
  if(value===0 && Number.isInteger(kind) && kind>=1 && kind<=4) return kind;
  if(kind===5 && value>=1 && value<=4) return value+4;
  if(kind===6 && value>=5 && value<=8) return value+4;
  return value;
}

function projection(snapshot,pending) {
  const values=new Uint8Array(SIZE);
  for(let i=0;i<SIZE;i++) values[i]=Number(snapshot.cells[i])+4*Number(snapshot.harvested[i]);
  for(const [index,kind] of pending) values[index]=gardenMove(values[index],kind);
  return values;
}

function item(tag,cls,text) {
  const node=document.createElement(tag);
  if(cls) node.className=cls;
  if(text!=null) node.textContent=text;
  return node;
}
function button(id,text,action,label=text) {
  const b=item("button","",text);
  b.type="button";
  b.id=id;
  b.title=label;
  b.setAttribute("aria-label",label);
  b.onclick=action;
  return b;
}
function canvas(id,w,h) {
  const el=item("canvas");
  if(id) el.id=id;
  el.width=w;
  el.height=h;
  return el;
}

// Pre-render a bounded texture atlas. No canvas or object per world tile.
function atlas() {
  const el=canvas("",24*13,24*8), c=el.getContext("2d");
  for(let row=0;row<8;row++) for(let v=0;v<=12;v++) {
    turf(c,v*24,row*24,row);
    plant(c,v*24,row*24,v>8?v-4:v,v>8);
  }
  return el;
}

// Validators belong to an accepted response, never just the current URL.
// A slow GET must not attach its tag to a newer write or a different plot.
const tags=new WeakMap();
async function request(zone,plot,moves,day,previous) {
  const ctrl=new AbortController();
  const timer=setTimeout(()=>ctrl.abort(),12000);
  try {
    const isWorld=plot===undefined;
    const tag=tags.get(previous);
    const query=new URLSearchParams();
    if(!isWorld && !moves) query.set("plot",plot);
    if(zone) query.set("zone",zone);
    const params=query.toString();
    const res=await fetch(API+(params?"?"+params:""),{
      method:moves?"POST":"GET",cache:"no-store",redirect:"error",
      credentials:moves?"same-origin":"omit",signal:ctrl.signal,
      headers:moves?{"content-type":"application/json"}:tag?{"If-None-Match":tag}:{},
      body:moves?JSON.stringify({plot,moves,day}):undefined,
    });
    if(tag && res.status===304) return previous;
    if(!res.ok) {
      const error=Error("Garden not reachable");
      error.status=res.status;
      error.delay=Number(res.headers.get("retry-after"));
      throw error;
    }
    const data=await res.json();
    if(data?.zone!==zone && (zone!==0 || data?.zone!==undefined)) throw Error("Unexpected garden region");
    const etag=res.headers.get("etag");
    if(!moves && etag && data && typeof data==="object") tags.set(data,etag);
    return isWorld ? data : checked(data,plot);
  } finally { clearTimeout(timer); }
}

// Each 8 × 8 patch has one silhouette. The server's UTC day, not the
// visitor's clock, turns the page. Shared progress is entirely derived
// from today's harvest mask. No per-player log or second score counter.
const trails=[
  ["Heart",     ["........",".##..##.","#..##..#","#......#",".#....#.","..#..#..","...##...","........"]],
  ["Kite",      ["...#....","..#.#...",".#...#..","..#.#...","...#....","....#...","...#....","....##.."]],
  ["Crown",     ["........","...##...","#..##..#",".##..##.",".#....#.",".######.","........","........"]],
  ["Crescent",  ["...###..","..#.#...",".#.#....",".#.#....",".#..#...","..#..##.","...###..","........"]],
  ["Sailboat",  ["....#...","...##...","..#.#...",".####...","....#...","########",".#....#.","..####.."]],
  ["Swan",      ["....##..","...#..#.","...#..##","#...#...","##...#..","#.#..#..",".####...","........"]],
  ["Tulip",     ["........",".#.#.#..",".#####..","..###...","...#..#.",".#.#.#..","..###...","...#...."]],
  ["Gem",       ["........","..####..",".#....#.","########",".#....#.","..#..#..","...##...","........"]],
  ["Pine",      ["...#....","..#.#...",".#...#..","..#.#...",".#...#..","#######.","...#....","...#...."]],
  ["Mushroom",  ["..###...",".#...#..","#.#.#.#.","#######.","..#.#...","..#.#...","..###...","........"]],
  ["Ribbon",    ["........","##....##","#.#..#.#","#..##..#","###..###","..#..#..",".#....#.","........"]],
  ["Shell",     ["........","..####..",".#....#.","#..##..#","#.#..#.#",".#.##.#.","..####..","........"]],
  ["Lantern",   ["...##...","..####..",".#....#.",".#....#.",".#....#.","..####..","...##...","........"]],
  ["Butterfly", ["........","##....##","#.#..#.#",".#.##.#.","..####..",".#.##.#.",".##..##.","........"]],
  ["Leaf",      [".....##.","...##.#.","..#..##.",".#..#.#.",".#.#.#..",".##.#...","####....","........"]],
  ["Sunrise",   ["........","...#....",".#...#..","...#....","..#.#...",".#...#..","#######.","........"]]
];
const dayNumber=day=>Math.floor(Date.parse(day+"T00:00:00Z")/86400000);
export function meetupPlot(day,zone=0) {
  // Odd step visits all 1,024 plots before repeating.
  return (dayNumber(day)*397+71+zone*37)&1023;
}
export function beeTrails(plot,day,zone=0) {
  // The meetup advances by an odd stride. An even plot coefficient
  // keeps its first pattern cycling through all sixteen shapes, too.
  const rotation=(dayNumber(day)+plot*6+zone*3)&15;
  return trails.map((_,index)=>{
    const [name,rows]=trails[(index+rotation)&15];
    const left=index%4*8, top=(index>>2)*8;
    const cells=new Set();
    rows.forEach((line,y)=>{
      for(let x=0;x<8;x++) if(line[x]==="#") cells.add((top+y)*SIDE+left+x);
    });
    return {name,left,top,cells};
  });
}
export function trailCount(trail,snapshot) {
  let n=0;
  for(const i of trail.cells) if(snapshot.harvested[i]==="1") n++;
  return n;
}

// Prefer a single brush for a whole pass. Guidance moves the cursor and
// suggests a tool. Only a deliberate tap, stroke or keypress makes a move.
export function trailStep(trail,values,seed) {
  for(const [limit,tool] of [[0,seed],[4,5],[8,6]]) {
    for(const cell of trail.cells) if(values[cell]<=limit) return {cell,tool};
  }
  return null;
}

// Each crossing has two gates on opposite edges, at different heights.
// They move with the server day. Both crossings share the same flowers.
export function runGates(plot,day,axis,zone=0) {
  const turn=(71*dayNumber(day)+127*plot+53*zone+(axis==="ns"?83:0))&255;
  let a=2+turn%10, b=20+Math.floor(turn/10)%10;
  if(turn&128) [a,b]=[b,a];
  return axis==="we"?[a*SIDE,b*SIDE+SIDE-1]:[a,(SIDE-1)*SIDE+b];
}

// Dial's shortest-path queue, measured in actual remaining garden moves.
// Entering a tile costs the same from every neighbour, so the first
// predecessor to reach it has minimum cost. Each tile queues at most once.
// Harvested flowers cost zero and extend the current bucket in place.
export function nectarRun(snapshot,axis) {
  const [start,end]=runGates(snapshot.plot,snapshot.day,axis,snapshot.zone);
  const from=new Int16Array(SIZE).fill(-1), buckets=[];
  function reach(i,parent,cost) {
    if(from[i]!==-1) return;
    from[i]=parent;
    const value=Number(snapshot.cells[i]);
    const remaining=snapshot.harvested[i]==="1"?0:value>4?1:value?2:3;
    (buckets[cost+remaining]??=[]).push(i);
  }
  reach(start,start,0);
  for(let cost=0;cost<buckets.length;cost++) {
    if(!buckets[cost]) continue;
    for(const i of buckets[cost]) {
      if(i===end) {
        const path=[end];
        while(path.at(-1)!==start) path.push(from[path.at(-1)]);
        const reverse=new Set(path);
        return {start,end,moves:cost,cells:new Set(path.reverse()),reverse};
      }
      if(i%SIDE<SIDE-1) reach(i+1,i,cost);
      if(i%SIDE) reach(i-1,i,cost);
      if(i>=SIDE) reach(i-SIDE,i,cost);
      if(i<SIZE-SIDE) reach(i+SIDE,i,cost);
    }
  }
}

function coords(id) { return (id%SIDE+1)+", "+(Math.floor(id/SIDE)+1); }
function describe(value) {
  return value ? tools[(value-1)%4]+" · "+stages[Math.ceil(value/4)] : stages[0];
}

export async function mountGarden(host) {
  if(!document.querySelector('link[href$="/club/garden.css"]')) {
    const style=document.createElement("link");
    style.rel="stylesheet";
    style.href="./club/garden.css";
    document.head.append(style);
  }
  const url=new URL(location.href);
  const back=item("a","bc-back","‹ Games");
  const returnUrl=new URL(url);
  returnUrl.searchParams.set("app","midway");
  returnUrl.searchParams.delete("plot");
  returnUrl.searchParams.delete("trail");
  returnUrl.searchParams.delete("run");
  returnUrl.searchParams.delete("zone");
  back.href=returnUrl.href;
  host.classList.add("bc");
  document.title="Bloom Commons · Midway";
  const title=item("h1","","Bloom Commons");
  const header=item("header");
  header.append(back,title);
  host.replaceChildren(header);
  // Never silently reroute an explicit peer or private destination.
  const inCabinet=document.body.dataset.cabinet==="play" && url.searchParams.get("cabinet")==="1";
  if([...url.searchParams.keys()].some(key=>!(inCabinet && key==="cabinet") &&
      !["app","plot","trail","run","zone"].includes(key))) {
    host.append(item("p","","This garden lives on the public Launchpad. Open it without a peer destination to join."));
    document.body.dataset.state="unavailable";
    return;
  }
  const zones=url.searchParams.getAll("zone");
  if(zones.length>1 || (zones.length && !/^(?:[0-9]|1[0-5])$/.test(zones[0]))) {
    host.append(item("p","","This garden region is unavailable. Choose another garden link."));
    document.body.dataset.state="unavailable";
    return;
  }
  const zone=Number(zones[0] || 0), region=regions[zone];
  document.title=region+" · Bloom Commons";
  let plot=Number(url.searchParams.get("plot"));
  if(!natural(plot) || plot>=SIZE) plot=0;
  const requested=url.searchParams.get("trail");
  let trail=/^(?:[0-9]|1[0-5])$/.test(requested)?Number(requested):null;
  const crossing=url.searchParams.get("run");
  let run=trail===null && (crossing==="we" || crossing==="ns")?crossing:null;
  let reverse=false, plans;
  let patches=[], patchDay="", seed=1, celebration=0;
  let snapshot=null, world=null, activeMap=false, mapCursor=plot, current=0, zoom=1;
  let left=0, top=0, currentTool=1, actionTime=0, frame=0, pointer=null;
  let viewing=new Uint8Array(SIZE), pending=[], sending=false;
  let nextWrite=0, timer, readTimer, writingError="", readingError="", session=0;
  let backoff=1000, lastMap=0, visits=0, loadingMap=false, mapError=false;
  const reduced=matchMedia("(prefers-reduced-motion: reduce)");
  const poster=canvas("",240,48);
  poster.className="bc-banner";
  poster.setAttribute("aria-hidden","true");
  const scene=poster.getContext("2d");
  if(!scene) {
    host.append(item("p","","This garden needs a browser with a 2D canvas."));
    document.body.dataset.state="unavailable";
    return;
  }
  horizon(scene,zone);
  const identity=item("span","bc-account","Public garden");
  header.append(identity);
  const work=item("section","bc-work");
  const side=item("section","bc-side");
  const toolsBar=item("div","bc-tools");
  toolsBar.setAttribute("role","group");
  toolsBar.setAttribute("aria-label","Gardening tools");
  const instructions=item("p","bc-hint");
  function choose(kind) {
    if(activeMap) toggleMap();
    currentTool=kind;
    if(kind<=4) seed=kind;
    for(const b of toolsBar.children) b.setAttribute("aria-pressed",String(Number(b.dataset.tool)===kind));
    instructions.textContent=help[kind-1];
    readCursor();
  }
  tools.forEach((name,i)=>{
    const key=i+1;
    const b=button("garden-tool-"+key,name,()=>choose(key),name+" ("+key+")");
    b.dataset.tool=key;
    const tile=canvas("",24,24);
    tile.setAttribute("aria-hidden","true");
    icon(tile,key);
    b.prepend(tile);
    toolsBar.append(b);
  });
  const board=canvas("garden-board",384,384);
  const pad=board.getContext("2d",{alpha:false}), sprites=atlas();
  board.tabIndex=0;
  board.setAttribute("role","application");
  board.setAttribute("aria-label","Garden plot. Arrows move, 1 to 6 choose a tool, space uses it.");
  board.setAttribute("aria-describedby","garden-cursor garden-how");
  const topBar=item("div","bc-strip");
  const position=item("strong");
  const mapButton=button("garden-world","World",toggleMap);
  const plus=button("garden-zoom-in","+",()=>scale(-1),"Zoom in");
  const minus=button("garden-zoom-out","−",()=>scale(1),"Zoom out");
  const fit=item("span");
  topBar.append(position,mapButton,minus,fit,plus);
  const status=item("div","bc-sync");
  status.setAttribute("role","status");
  const cursor=item("p","bc-cursor");
  cursor.id="garden-cursor";
  cursor.setAttribute("aria-live","polite");
  const mini=canvas("garden-overview",128,128);
  const overview=mini.getContext("2d");
  mini.setAttribute("aria-hidden","true");
  const locator=item("div","bc-locator");
  const locate=item("div");
  const stats=item("p","bc-stats");
  const jump=item("form","bc-jump");
  const number=item("input");
  number.setAttribute("aria-label","Plot number, 1 through 1024");
  number.type="number"; number.min=1; number.max=SIZE;
  number.inputMode="numeric"; number.required=true;
  number.value=plot+1;
  const go=item("button","","Go");
  go.type="submit";
  const link=button("garden-link","Copy link",async()=>{
    const dest=destination(zone);
    try {
      await navigator.clipboard.writeText(dest.href);
      link.textContent="Copied";
      setTimeout(()=>{ link.textContent="Copy link"; },1500);
    } catch {
      manual.value=dest.href; manual.hidden=false;
      manual.focus(); manual.select();
    }
  },"Copy link to this plot");
  const manual=item("input","bc-copy");
  manual.readOnly=true;
  manual.hidden=true;
  manual.setAttribute("aria-label","Plot link");
  jump.append(number,go,link);
  jump.onsubmit=e=>{e.preventDefault();openPlot(number.valueAsNumber-1);};
  locate.append(stats,jump);
  locator.append(mini,locate);
  const travel=item("form","bc-travel");
  const locationName=item("strong","",region);
  const visited=item("span","","16 regions");
  const chooser=item("select");
  chooser.id="garden-region";
  chooser.setAttribute("aria-label","Destination region");
  const visitKey=id=>"id.garden.visited.v1."+id;
  const known=new Set();
  for(const [id,name] of regions.entries()) {
    try { if(sessionStorage.getItem(visitKey(id))==="1") known.add(id); } catch {}
    const option=item("option","",name);
    option.value=String(id);
    option.selected=id===zone;
    chooser.append(option);
  }
  function discover() {
    known.add(zone);
    try { sessionStorage.setItem(visitKey(zone),"1"); } catch {}
    visited.textContent=known.size+" / 16 visited";
    for(const id of known) chooser.options[id].textContent=regions[id]+" ✓";
  }
  const depart=item("button","","Travel");
  depart.type="submit";
  depart.id="garden-travel";
  function travelControls() {
    chooser.disabled=Boolean(pending.length);
    depart.disabled=chooser.disabled || chooser.selectedIndex===zone;
  }
  chooser.onchange=travelControls;
  travel.onsubmit=e=>{
    e.preventDefault();
    const id=chooser.selectedIndex;
    if(!pending.length && id!==zone && regions[id]) location.assign(destination(id).href);
  };
  travel.append(locationName,visited,chooser,depart);
  const summary=item("p","bc-summary","Grow 1,048,576 flowers together in "+region+".");
  const meter=item("progress");
  meter.max=SIZE*SIZE;
  meter.setAttribute("aria-label",region+" flowers in bloom");
  const objective=item("section","bc-goal");
  objective.append(summary,meter);
  const quest=item("section","bc-trail");
  quest.id="garden-trail";
  quest.setAttribute("aria-labelledby","garden-trail-title");
  const emblem=canvas("",32,32);
  emblem.setAttribute("aria-hidden","true");
  const caption=item("div","bc-caption");
  const heading=item("strong","","Bee trails");
  heading.id="garden-trail-title";
  const fraction=item("span");
  fraction.id="garden-trail-count";
  const hint=item("p");
  hint.setAttribute("aria-live","polite");
  caption.append(heading," ",fraction,hint);
  const actions=item("div","bc-actions");
  const start=button("garden-start","Start here",()=>selectTrail(nextTrail(-1)));
  const meet=button("garden-meet","Daily meetup",()=>openPlot(meetupPlot(snapshot.day,zone),0));
  const cross=button("garden-run","Nectar run",()=>selectTrail(null,"we"),"Nectar run · connect the gates");
  const swap=button("garden-swap","",()=>selectTrail(null,run==="we"?"ns":"we"));
  const flip=button("garden-flip","",()=>{ reverse=!reverse; focusTrail(true); });
  const guideBee=button("garden-guide","Guide me",()=>focusTrail(true));
  const next=button("garden-next","Next trail",()=>selectTrail(nextTrail(trail)));
  const free=button("garden-free","Free play",()=>selectTrail(null));
  actions.append(start,meet,cross,guideBee,flip,next,swap,free);
  quest.append(emblem,caption,actions);
  const how=item("details");
  const guide=item("p","","Each public plot has 32 × 32 tiles. Tap or drag a flower to plant permanent buds. Use Water to bloom them, then Nectar to gather from sparkling flowers. Anyone can gather once per flower each day, shared by all. Nectar returns at midnight UTC.");
  guide.id="garden-how";
  how.append(item("summary","","How to play"),guide,
    item("p","","Choose Daily meetup to find today's community plot. Start here keeps your current plot. Follow the gold marks, planting first, watering buds and collecting nectar. Guide me selects a tool and tile. Tap or press Space to use it."),
    item("p","","Each plot has 16 trails. Marks turn mint when someone gathers the nectar. Copy link brings a friend to the same patch. Each midnight UTC brings new patterns and fresh nectar. Free play lets you tend any tile."),
    item("p","","In Nectar run, connect the two pink gates with flowers gathered today. Touching sides count, diagonals don’t. The gold route takes the fewest moves, but any path works. A friend can start from the other gate. Join both pairs before midnight UTC."),
    item("p","","Each bare tile takes three moves to gather. Buds take two, blooms take one, and mint tiles are free. After each save the route follows the best path through everyone’s work."),
    item("p","","Tap the small map to move your view. World shows the 1,024 plots in your region. Gold means flowers, green means buds. Regional totals can lag by about 30 seconds."),
    item("p","","Travel keeps your plot number in a different region. Each region has its own flowers, meetup and gates. A tick marks places you visited in this tab. Copy link takes a friend to your region and plot."),
    item("p","","Keyboard controls use arrows to move, Home and End to jump, 1–6 for tools, Space or Enter to act and + or − to zoom. G finds the next goal tile. R guides from the other gate. M toggles the world map."),
    item("p","","Changes are public. Wait for the saved signal before leaving. A move can be superseded if another gardener reaches a flower first."));
  const retry=button("garden-retry","Retry",()=>{ if(!snapshot || !pending.length) refresh(); else schedule(); });
  const discard=button("garden-discard","Discard unsent",()=>{
    if(sending || !pending.length || !confirm("Discard unsent moves? Changes already saved to the garden will stay.")) return;
    clearTimeout(timer); timer=null;
    pending=[]; writingError="";
    project(); refresh();
  });
  const failures=item("div","bc-errors");
  failures.append(retry,discard);
  const sceneFrame=item("div","bc-scene");
  sceneFrame.append(board);
  work.append(topBar,sceneFrame,cursor);
  side.append(toolsBar,instructions,status,failures,quest,locator,manual,travel,objective,how);
  host.append(poster,work,side);

  function nextTrail(index) {
    for(let offset=1;offset<=16;offset++) {
      const id=(index+offset)%16;
      if(trailCount(patches[id],snapshot)<patches[id].cells.size) return id;
    }
    return (index+1)%16;
  }
  function destination(id) {
    const dest=new URL(location.pathname,location.origin);
    dest.searchParams.set("app","garden");
    dest.searchParams.set("plot",plot);
    if(id) dest.searchParams.set("zone",id);
    if(trail!==null) dest.searchParams.set("trail",trail);
    if(run) dest.searchParams.set("run",run);
    return dest;
  }
  function setDestination() {
    const current=destination(zone);
    if (inCabinet) current.searchParams.set("cabinet","1");
    history.replaceState(null,"",current);
    manual.hidden=true;
    link.textContent="Copy link";
    link.setAttribute("aria-label",run?"Copy link to this nectar run":trail===null?"Copy link to this plot":"Copy link to this bee trail");
  }
  function selectTrail(id,axis=null) {
    if(pending.length || !snapshot) return;
    if(activeMap) toggleMap();
    pointer=null; celebration=0; actionTime=0;
    trail=id; run=axis; reverse=false;
    setDestination();
    if(id!==null || run) focusTrail(false);
    else instructions.textContent=help[currentTool-1];
    controls(); paintSoon();
  }
  // Only solve active crossings, once per confirmed plot. Pointer motion,
  // speculative strokes, animations and unchanged polls reuse the plan.
  function goal() {
    if(!run || !snapshot) return patches[trail];
    if(plans?.snapshot!==snapshot) plans={snapshot,we:nectarRun(snapshot,"we"),ns:nectarRun(snapshot,"ns")};
    return plans[run];
  }
  function nextStep(patch) {
    return trailStep(reverse?{cells:patch.reverse}:patch,viewing,seed);
  }
  function focusTrail(focus) {
    if(activeMap) toggleMap();
    const patch=goal();
    if(!patch) return;
    const step=nextStep(patch);
    current=step?.cell ?? patch.cells.values().next().value;
    if(step) choose(step.tool);
    if(run) {
      zoom=focus?1:tiles.length-1;
      center();
    } else {
      zoom=1; left=patch.left; top=patch.top;
    }
    actionTime=0;
    controls(); paintSoon();
    if(focus) board.focus();
  }
  function showTrail() {
    const patch=goal();
    const ctx=emblem.getContext("2d");
    ctx.clearRect(0,0,32,32);
    start.hidden=meet.hidden=cross.hidden=Boolean(patch);
    guideBee.hidden=free.hidden=!patch;
    next.hidden=!patch || Boolean(run);
    swap.hidden=flip.hidden=!patch || !run;
    actions.classList.toggle("bc-crossing",Boolean(patch && run));
    for(const button of [start,meet,cross,next,swap,free]) button.disabled=!snapshot || Boolean(pending.length);
    if(run && patch) {
      showRun(patch,ctx);
      return;
    }
    const total=snapshot?patches.filter(p=>trailCount(p,snapshot)===p.cells.size).length:0;
    if(!patch) {
      ctx.save(); ctx.scale(2,2); sprite(ctx,1,2,bee,4); ctx.restore();
      heading.textContent="Bee trails";
      fraction.textContent=total+" / 16";
      hint.textContent=total===16?"All trails complete! Try a Nectar run across this plot.":"Grow a pattern together or connect two gates in Nectar run.";
      quest.dataset.state="idle";
      return;
    }
    const collected=trailCount(patch,snapshot);
    const complete=collected===patch.cells.size;
    const step=trailStep(patch,viewing,seed);
    markGoal(complete);
    heading.textContent=patch.name+" · "+(trail+1);
    fraction.textContent=collected+" / "+patch.cells.size;
    hint.textContent=complete?"Trail complete! "+total+" of 16 finished here.":
      !step?"Saving the last flowers…":step.tool<=4?"Plant on the gold marks. Any flower works.":
      step.tool===5?"Water the marked buds.":"Collect nectar on the gold marks.";
    guideBee.disabled=!step;
    for(const i of patch.cells) {
      const x=i%8*4,y=(Math.floor(i/SIDE)%8)*4;
      box(ctx,x,y,3,3,snapshot.harvested[i]==="1"?"#82f6c5":"#ffda76");
    }
  }
  function markGoal(complete) {
    const key=plot+"/"+snapshot.day+"/"+(run || trail);
    if(complete && quest.dataset.state==="active" && quest.dataset.key===key && !reduced.matches)
      celebration=performance.now();
    quest.dataset.key=key;
    quest.dataset.state=complete?"complete":"active";
  }
  function showRun(patch,ctx) {
    const other=run==="we"?"ns":"we";
    const [first,last]=run==="we"?["west","east"]:["north","south"];
    const step=nextStep(patch);
    const complete=patch.moves===0;
    markGoal(complete);
    heading.textContent="Nectar run · "+(run==="we"?"West–east":"North–south");
    fraction.textContent=patch.moves===1?"1 move":patch.moves+" moves";
    hint.textContent=complete?(plans[other].moves===0?"Both crossings complete! New gates at midnight UTC.":"Gates connected! Join the other pair next."):
      !step?"Saving the crossing…":"Connect pink gates with collected flowers. No diagonals. "+
      (step.tool<=4?"Plant":step.tool===5?"Water":"Gather nectar")+" along the gold route or choose your own.";
    guideBee.disabled=flip.disabled=!step;
    flip.textContent="From "+(reverse?first:last);
    flip.setAttribute("aria-label",flip.title="Guide from the "+(reverse?first:last)+" gate");
    swap.textContent=(other==="we"?"West–east":"North–south")+(plans[other].moves===0?" ✓":"");
    swap.setAttribute("aria-label",swap.title="Switch to "+swap.textContent);
    for(const i of patch.cells) {
      box(ctx,i%SIDE,Math.floor(i/SIDE),1,1,snapshot.harvested[i]==="1"?"#82f6c5":"#ffda76");
    }
    for(const i of [patch.start,patch.end]) box(ctx,i%SIDE-1,Math.floor(i/SIDE)-1,3,3,"#ff92bb");
  }

  function readCursor() {
    if(activeMap) {
      const row=world?.plots[mapCursor];
      cursor.textContent="Plot "+(mapCursor+1)+(row ? " · "+count(row[1])+" in bloom · "+count(row[2])+" nectar":"");
    } else {
      const patch=goal();
      const mark=!patch?"":run ?
        (current===patch.start || current===patch.end?" · Gate":patch.cells.has(current)?" · Route":" · Off route"):
        !patch.cells.has(current)?" · Outside trail":
        snapshot.harvested[current]==="1"?" · Trail ✓":" · Trail target";
      cursor.textContent=snapshot ? coords(current)+" · "+describe(viewing[current])+mark+" · "+tools[currentTool-1] : "Opening plot…";
    }
  }
  function controls() {
    position.textContent=activeMap?region:"Plot "+(plot+1);
    mapButton.textContent=activeMap?"Return":"World";
    mapButton.setAttribute("aria-label",activeMap?"Return to plot":"Visit the world map of "+region);
    mapButton.setAttribute("aria-pressed",String(activeMap));
    fit.textContent=activeMap?"32²":tiles[zoom]+"²";
    minus.disabled=activeMap || zoom===tiles.length-1;
    plus.disabled=activeMap || zoom===0;
    number.disabled=go.disabled=Boolean(pending.length);
    travelControls();
    board.setAttribute("aria-busy",String(!snapshot));
    if(snapshot) board.dataset.revision=String(snapshot.revision);
    else delete board.dataset.revision;
    const problem=writingError || readingError;
    const queue=pending.length;
    status.classList.toggle("bc-warning",Boolean(problem));
    status.textContent=problem || (queue ? "Saving "+queue+(queue===1?" move…":" moves…") :
      snapshot ? (visits?"Saved · "+count(visits)+(visits===1?" move":" moves")+" this visit":"Shared plot · Up to date") : "Joining the garden…");
    failures.hidden=!problem;
    retry.disabled=sending;
    discard.hidden=!queue || sending;
    showTrail();
    if(!activeMap && quest.dataset.state==="complete")
      instructions.textContent=run?"Crossing complete. Choose another direction or return to Free play.":"Choose Next trail to keep exploring, or return to Free play.";
    readCursor();
  }
  function project() {
    if(!snapshot) return;
    viewing=projection(snapshot,pending);
    if(snapshot.day!==patchDay) {
      if(!patchDay) discover();
      patches=beeTrails(plot,snapshot.day,zone);
      patchDay=snapshot.day;
      celebration=0;
      if(trail!==null || run) focusTrail(false);
    }
    let planted=0,bloomed=0;
    for(const cell of viewing) {
      if(cell) planted++;
      if(cell>4) bloomed++;
    }
    stats.textContent=count(planted)+" planted · "+count(bloomed)+" in bloom · "+count(snapshot.nectar)+" nectar";
    controls();
    paintSoon();
  }
  // A projected stroke gets its own array. Cursor motion within the window,
  // map polls and each frame of a bee flight can reuse the same 1,024 tiles.
  let lastMini;
  function drawMini() {
    const patch=goal();
    if(lastMini && lastMini.viewing===viewing && lastMini.snapshot===snapshot &&
       lastMini.patch===patch && lastMini.left===left && lastMini.top===top && lastMini.zoom===zoom) return;
    lastMini={viewing,snapshot,patch,left,top,zoom};
    box(overview,0,0,128,128,ink);
    if(!snapshot) return;
    for(let i=0;i<SIZE;i++) {
      const n=viewing[i];
      box(overview,i%SIDE*4,Math.floor(i/SIDE)*4,4,4,n>4?petals[(n-1)%4][1]:n?"#9ed660":"#25624c");
    }
    if(patch) for(const i of patch.cells) {
      box(overview,i%SIDE*4,Math.floor(i/SIDE)*4,4,4,snapshot.harvested[i]==="1"?"#82f6c5":"#ffe078");
    }
    if(run && patch) for(const i of [patch.start,patch.end])
      box(overview,i%SIDE*4,Math.floor(i/SIDE)*4,4,4,"#ff92bb");
    overview.strokeStyle="#fff6bc"; overview.lineWidth=2;
    overview.strokeRect(left*4+1,top*4+1,tiles[zoom]*4-2,tiles[zoom]*4-2);
  }
  function center() {
    const size=tiles[zoom];
    left=clamp(current%SIDE-Math.floor(size/2),0,SIDE-size);
    top=clamp(Math.floor(current/SIDE)-Math.floor(size/2),0,SIDE-size);
    paintSoon(); readCursor();
  }
  function scale(by) {
    if(activeMap) return;
    zoom=clamp(zoom+by,0,tiles.length-1);
    center(); controls();
  }
  function toggleMap() {
    pointer=null;
    activeMap=!activeMap;
    mapCursor=plot;
    controls(); paintSoon();
    board.setAttribute("aria-label",activeMap ?
      region+". Arrows choose a plot, Enter visits it." :
      "Garden plot. Arrows move, 1 to 6 choose a tool, space uses it.");
    if(activeMap) updateMap();
    instructions.textContent=activeMap?"Choose a plot or type its number below.":help[currentTool-1];
  }
  function openPlot(id,desired=null) {
    if(pending.length || !natural(id) || id>=SIZE) return;
    if(activeMap) toggleMap();
    if(plot===id) { selectTrail(desired); return; }
    session++;
    plot=id; current=0; snapshot=null; viewing.fill(0);
    trail=desired; run=null; reverse=false; plans=null;
    patches=[]; patchDay=""; actionTime=celebration=0;
    stats.textContent=""; manual.hidden=true;
    readingError=writingError=""; pointer=null;
    number.value=plot+1;
    document.body.dataset.state="loading";
    setDestination();
    controls(); center(); refresh();
  }

  function paintSoon() {
    if(!frame) frame=requestAnimationFrame(paint);
  }
  function paint(now) {
    frame=0;
    drawMini();
    const size=activeMap?SIDE:tiles[zoom];
    const pitch=board.width/size;
    const id=activeMap?mapCursor:current;
    const col=activeMap?0:left, row=activeMap?0:top;
    const patch=goal();
    pad.imageSmoothingEnabled=false;
    if(!activeMap && !snapshot) {
      gardenPreview(board);
      box(pad,0,0,board.width,board.height,"#0a1328aa");
      pad.fillStyle="white"; pad.textAlign="center";
      pad.font="bold "+Math.round(board.width*.047)+"px system-ui";
      pad.fillText(readingError?"Plot unavailable":"Joining…",board.width/2,board.height/2);
      return;
    }
    for(let r=0;r<size;r++) for(let c=0;c<size;c++) {
      const pos=(row+r)*SIDE+col+c, x=c*pitch, y=r*pitch;
      if(activeMap) {
        const values=world?.plots[pos];
        const [buds,blooms]=values || [0,0];
        box(pad,x,y,pitch,pitch,"#143542");
        const color=blooms>=SIZE?"#fff9cc":blooms>256?"#ffa278":blooms?"#ffca62":buds?"#7ee388":values?"#286451":"#375369";
        box(pad,x+1,y+1,pitch-1,pitch-1,color);
        if(pos===plot) box(pad,x+pitch/3,y+pitch/3,pitch/3,pitch/3,"#fff");
      } else {
        const shift=(plot+row+r+3*(col+c))%8;
        pad.drawImage(sprites,viewing[pos]*24,shift*24,24,24,x,y,pitch,pitch);
        if(patch) {
          if(!patch.cells.has(pos)) {
            if(run && snapshot.harvested[pos]==="1") {
              box(pad,x+pitch/3,y+pitch*3/4,pitch/3,pitch/8,"#82f6c5");
            } else box(pad,x,y,pitch,pitch,run?"#0a192a55":"#0a192a80");
          }
          else {
            const done=snapshot.harvested[pos]==="1";
            const gate=run && (pos===patch.start || pos===patch.end);
            const w=Math.max(1,Math.floor(pitch/16));
            pad.lineWidth=w;
            pad.strokeStyle=gate?"#ff92bb":done?"#82f6c5":"#ffdb76";
            pad.strokeRect(x+w,y+w,pitch-2*w,pitch-2*w);
            if(gate) {
              box(pad,x+pitch/2-2*w,y+2*w,4*w,4*w,"#ff92bb");
              box(pad,x+pitch/2-w,y+3*w,2*w,2*w,"#651f44");
            }
            if(done) {
              box(pad,x+3*w,y+4*w,w,2*w,"#82f6c5");
              for(let j=0;j<3;j++) box(pad,x+(4+j)*w,y+(6-j)*w,w,w,"#82f6c5");
            }
          }
        }
      }
    }
    const x=(id%SIDE-col)*pitch, y=(Math.floor(id/SIDE)-row)*pitch;
    const weight=Math.max(2,board.width/220);
    pad.lineWidth=weight; pad.strokeStyle=ink;
    pad.strokeRect(x+weight,y+weight,pitch-2*weight,pitch-2*weight);
    pad.strokeStyle="#fff1a3";
    pad.strokeRect(x+weight/2,y+weight/2,pitch-weight,pitch-weight);
    const flight=(now-celebration)/1450;
    if(!activeMap && celebration && flight>=0 && flight<1 && !reduced.matches) {
      pad.save();
      pad.scale(board.width/192,board.height/192);
      pad.translate(Math.round(-14+218*flight),Math.round(90+26*Math.sin(flight*9)));
      sprite(pad,0,0,bee,4);
      for(let j=1;j<=4;j++) sparkle(pad,-8*j,4+Math.round(Math.sin(12*flight-j)*6));
      pad.restore();
      paintSoon();
    }
    const t=(now-actionTime)/380;
    if(!activeMap && actionTime && t>=0 && t<1 && !reduced.matches) {
      pad.save();
      pad.translate(x+pitch/2,y+pitch/2);
      pad.scale(pitch/24,pitch/24);
      pad.globalAlpha=1-t*t;
      if(currentTool===6) sprite(pad,-6,-7-t*19,bee,4);
      if(currentTool===5) sprite(pad,-6,-25+t*16,drop,4);
      for(const sign of [-1,1]) sparkle(pad,sign*(4+6*t),3-12*t);
      pad.restore();
      paintSoon();
    }
  }
  function resize() {
    // Size the backing buffer to an integer multiple of 32 for exact cells.
    const width=board.getBoundingClientRect().width;
    const pixels=clamp(Math.ceil(width*(devicePixelRatio||1)/32)*32,320,1536);
    if(board.width!==pixels) board.width=board.height=pixels;
    paintSoon();
  }
  const observer=typeof ResizeObserver==="function" ? new ResizeObserver(resize) : null;
  observer?.observe(board);
  window.addEventListener("resize",resize);

  function mapStats() {
    if(!world) {
      if(mapError) summary.textContent="Regional totals unavailable. Individual plots still work.";
      return;
    }
    let {bloomed,nectar}=world;
    if(snapshot) {
      const local=world.plots[plot];
      bloomed+=Math.max(0,snapshot.bloomed-local[1]);
      nectar+=Math.max(0,snapshot.nectar-local[2]);
    }
    summary.textContent=region+" · "+count(bloomed)+" of 1,048,576 in bloom · "+count(nectar)+" nectar"+(mapError?" · last known totals":"");
    meter.value=bloomed;
  }
  async function updateMap() {
    if(loadingMap || document.hidden || Date.now()-lastMap<30000) return;
    loadingMap=true;
    try {
      const data=await request(zone,undefined,undefined,undefined,world);
      if(data===world) { mapError=false; return; }
      if(!natural(data.bloomed) || !natural(data.nectar) ||
        !Array.isArray(data.plots) || data.plots.length!==SIZE ||
        !data.plots.every(row=>Array.isArray(row) && row.length===3 && row.every(natural))) throw Error("Incomplete map");
      world=data;
      mapError=false;
    } catch { mapError=true; }
    finally {
      lastMap=Date.now();
      loadingMap=false;
      mapStats();
      if(activeMap) { readCursor(); paintSoon(); }
    }
  }
  const reads=new Set();
  async function refresh() {
    clearTimeout(readTimer);
    const opened=session;
    if(reads.has(opened)) return;
    if(!document.hidden && host.isConnected && !pending.length) {
      reads.add(opened);
      try {
        const result=await request(zone,plot,undefined,undefined,snapshot);
        if(session!==opened) return;
        readingError="";
        // A stroke may have begun during this read. Its harvest actions
        // still belong to the day on which the player made them.
        if(result!==snapshot && !pending.length && freshPlot(result,snapshot)) {
          snapshot=result;
          document.body.dataset.state="ready";
          project(); mapStats();
        } else controls();
      } catch {
        if(session!==opened) return;
        readingError=snapshot?"Showing the last saved plot. Reconnecting…":"Can’t reach the shared garden. Retrying…";
        controls(); paintSoon();
      } finally { reads.delete(opened); }
    }
    if(!host.isConnected || session!==opened || document.hidden) return;
    updateMap();
    readTimer=setTimeout(refresh,8000+Math.floor(Math.random()*2000));
  }

  function schedule() {
    if(sending || timer || !pending.length) return;
    timer=setTimeout(send,Math.max(260,nextWrite-Date.now()));
  }
  async function send() {
    timer=null;
    if(!snapshot || sending || !pending.length) return;
    sending=true;
    const moves=pending.slice(0,BATCH);
    nextWrite=Date.now()+1000;
    controls();
    try {
      const data=await request(zone,plot,moves,snapshot.day);
      pending.splice(0,moves.length);
      // A seed-only batch may succeed on the next UTC day. Discard
      // harvests queued behind it before adopting the new day, just
      // as we would if the sent batch itself contained a stale harvest.
      if(data.day!==snapshot.day) pending=pending.filter(([,kind])=>kind!==6);
      if(freshPlot(data,snapshot)) snapshot=data;
      visits+=natural(data.changed)?data.changed:0;
      backoff=1000;
      identity.textContent=data.guest?"Guest · Public":"ID · Public";
      readingError=writingError="";
    } catch(error) {
      if(error.status===409) {
        // The server rejected a harvest for the previous UTC day. Never
        // replay those actions against newly replenished flowers.
        pending=pending.filter(([,kind])=>kind!==6);
        readingError="A new day has begun. Updating nectar…";
        writingError="";
      } else {
        const limited=error.status===429;
        const delay=limited ? clamp(error.delay||60,1,60)*1000 : backoff;
        nextWrite=Date.now()+delay;
        backoff=Math.min(backoff*2,30000);
        writingError=limited?"Taking a breather. Retrying in "+delay/1000+" seconds.":"Not saved yet. Retrying while this page is open.";
      }
    } finally {
      sending=false;
      project(); mapStats();
      if(pending.length) schedule();
      else if(readingError) refresh();
    }
  }
  function act() {
    if(activeMap) { openPlot(mapCursor); return; }
    if(!snapshot || pending.length>=4*BATCH) return;
    if(trail!==null && !patches[trail].cells.has(current)) {
      instructions.textContent="Follow the gold marks, or choose Free play to tend other tiles.";
      readCursor(); paintSoon();
      return;
    }
    const old=viewing[current];
    if(gardenMove(old,currentTool)===old) {
      instructions.textContent=!old ? "Choose a flower first to plant this tile." :
        old<=4 ? "This bud needs Water." :
        old<=8 ? "Choose Nectar to gather from this flower." :
        "Already gathered. Nectar returns at midnight UTC.";
      paintSoon(); readCursor();
      return;
    }
    instructions.textContent=help[currentTool-1];
    pending.push([current,currentTool]);
    actionTime=performance.now();
    project();
    schedule();
  }
  function point(el,e,size) {
    const rect=el.getBoundingClientRect();
    const x=Math.floor((e.clientX-rect.left)*size/rect.width);
    const y=Math.floor((e.clientY-rect.top)*size/rect.height);
    return x<0 || x>=size || y<0 || y>=size ? null : [x,y];
  }
  function drag(e,start) {
    if(pointer!==e.pointerId) return;
    const at=point(board,e,activeMap?SIDE:tiles[zoom]);
    if(!at) return;
    if(activeMap) {
      pointer=null;
      mapCursor=at[1]*SIDE+at[0];
      act(); return;
    }
    const next=(at[1]+top)*SIDE+at[0]+left;
    if(!start && next===current) return;
    // Pointer events may skip cells on a fast stroke. Fill the shortest
    // pixel line in order, within the same bounded write queue.
    if(!start) {
      const x=current%SIDE, y=Math.floor(current/SIDE);
      const dx=next%SIDE-x, dy=Math.floor(next/SIDE)-y;
      const steps=Math.max(Math.abs(dx),Math.abs(dy));
      for(let i=1;i<steps;i++) {
        current=Math.round(y+i*dy/steps)*SIDE+Math.round(x+i*dx/steps);
        act();
      }
    }
    current=next;
    act();
  }
  board.onpointerdown=e=>{
    if(!e.isPrimary || e.button!==0) return;
    board.focus({preventScroll:true});
    pointer=e.pointerId;
    try { board.setPointerCapture?.(pointer); } catch {}
    drag(e,true);
  };
  board.onpointermove=e=>drag(e,false);
  board.onlostpointercapture=board.onpointerup=board.onpointercancel=e=>{
    if(pointer===e.pointerId) pointer=null;
  };
  mini.onclick=e=>{
    const at=point(mini,e,SIDE);
    if(!at) return;
    if(activeMap) toggleMap();
    current=at[1]*SIDE+at[0];
    center();
  };
  board.onkeydown=e=>{
    if(e.ctrlKey || e.altKey || e.metaKey || e.isComposing) return;
    let id=activeMap?mapCursor:current;
    switch(e.key) {
      case "ArrowRight": if(id%SIDE<SIDE-1) id++; break;
      case "ArrowLeft": if(id%SIDE) id--; break;
      case "ArrowUp": if(id>=SIDE) id-=SIDE; break;
      case "ArrowDown": if(id<SIZE-SIDE) id+=SIDE; break;
      case "Home": id=0; break;
      case "End": id=SIZE-1; break;
      case " ": case "Enter": e.preventDefault(); if(!e.repeat) act(); return;
      case "+": case "=": e.preventDefault(); scale(-1); return;
      case "-": e.preventDefault(); scale(1); return;
      case "g": case "G":
        if(!activeMap && goal() && !e.repeat) { e.preventDefault(); focusTrail(Boolean(run)); }
        return;
      case "r": case "R":
        if(!activeMap && run && snapshot && !e.repeat && !flip.disabled) { e.preventDefault(); flip.click(); }
        return;
      case "m": case "M": e.preventDefault(); if(!e.repeat) toggleMap(); return;
      default:
        if(/^[1-6]$/.test(e.key)) { e.preventDefault(); choose(Number(e.key)); }
        return;
    }
    e.preventDefault();
    actionTime=0;
    if(activeMap) mapCursor=id;
    else {
      current=id;
      const x=id%SIDE,y=Math.floor(id/SIDE);
      if(x<left || x>=left+tiles[zoom] || y<top || y>=top+tiles[zoom]) center();
    }
    paintSoon(); readCursor();
  };
  window.addEventListener("beforeunload",event=>{
    if(pending.length) {
      event.preventDefault();
      event.returnValue=true;
    }
  });
  document.addEventListener("visibilitychange",()=>{
    if(!document.hidden) { refresh(); schedule(); }
    else clearTimeout(readTimer);
  });
  window.addEventListener("online",()=>{ refresh(); schedule(); });
  if(trail!==null || run || zones.length) setDestination();
  choose(1); controls(); resize(); drawMini();
  await refresh();
}
