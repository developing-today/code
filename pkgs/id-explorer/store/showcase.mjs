// Static catalog art comes exclusively from the build's sample views. Do
// not instantiate a guest, join a game, or touch browser saves to browse.
// Dynamic imports let a minimal store package keep its normal launch UI.
let collection, garden, reach;
let postcards;
function sample(id) {
  if (id === "driftline") return import("../live/river.mjs").then(({draw:river})=>({
    count:3, mode:"Live · Solo or two pilots", label:"River slalom",
    descriptions:["Collect the first gold on the river","Dash between the rocks","Finish together in the fast current"],
    hint:"Drag or hold the arrows to steer. Dash through rocks with Space. Share five hearts and collect 2,600 points in 75 seconds.",
    draw(index,width) {
      const canvas=document.createElement("canvas");
      canvas.width=width; canvas.height=Math.round(width*1.25);
      const ctx=canvas.getContext("2d");
      ctx.scale(width/640,width/640);
      const pilots=[0,1].map(i=>({x:[225,346,190][index]+i*156,y:558+i*72,active:!i||index>0,dash:index===1?8:0,cool:0,hit:0}));
      const items=Array.from({length:10},(_,i)=>({
        id:i,kind:i%2?"rock":"mote",x:92+((i*3+index)%7)*76,y:40+Math.floor(i/2)*145,
      }));
      river(ctx,{phase:"running",score:0,tick:64+index*715,items,pilots},1000+index*800,{seat:1});
      return canvas;
    },
  }));
  if (id === "aurora-reach") {
    reach ??= import("../reach/rescue-chart.mjs");
    return reach.then(({renderChart})=>({
      count:3,mode:"Last Rescue · Free Sail",label:"Rescue",
      descriptions:["Pip calls for help in Sunbreak Bay","Two krakens cross Coral Strait","The final run through the Midnight Teeth"],
      hint:"Bring two castaways home before you run out of fuel. Tap a portrait to steer. Jump over a red square to dodge a strike. Take the longer route to rescue everyone or collect a pearl.",
      draw(index,width) {
        const scenes=[
          {stage:1,home:82,pos:82,h:0,saved:0,fox:79,rabbit:23,bear:42,pearl:9,can:73,
            enemies:[39],next:[39],rocks:[3,4,18,19,26,36,37,52,56,57,61,63,70,96,97]},
          {stage:2,home:93,pos:83,h:1,saved:0,fox:78,rabbit:41,bear:14,pearl:6,can:55,
            enemies:[38,63],next:[38,62],rocks:[1,9,15,22,26,28,30,31,35,39,46,47,60,61,64,68,70,71,79,85,86]},
          {stage:3,home:92,pos:69,h:2,saved:0,fox:75,rabbit:23,bear:8,pearl:3,can:49,
            enemies:[40,57],next:[40,68],rocks:[5,6,12,13,17,20,26,30,31,35,37,46,51,54,59,60,62,66,67,73,74,80,81,82,96]},
        ];
        const canvas=document.createElement("canvas");
        canvas.width=width;canvas.height=Math.round(width*9/11);
        renderChart(canvas,scenes[index],{time:850*index});
        return canvas;
      },
    }));
  }
  if (id === "signal-loom") return import("../signal/preview.mjs").then(({preview})=>({
    count:3, mode:"Solo · Challenge links", label:"Puzzle",
    hint:"Tap a tile to rotate it. Connect the stars, then share the board number with a friend.", draw:preview,
  }));
  if (id === "sky-courier") {
    postcards ??= Promise.all([0,1,2].map(async port=>{
      const img=new Image();
      img.src="../haven/port-"+port+".svg";
      await img.decode();
      return img;
    }));
    return postcards.then(images=>({
      count:3,mode:"Solo · Shared docks",label:"Spaceport",
      hint:"Buy food on Fern, fly to Ember and sell your cargo. Visit the shared dock to help light its beacon.",
      draw(index,width){
        const canvas=document.createElement("canvas");
        canvas.width=width;
        canvas.height=Math.round(width*0.48);
        canvas.getContext("2d").drawImage(images[index],0,0,width,canvas.height);
        return canvas;
      },
    }));
  }
  if (id === "garden") {
    garden ??= import("../player/club/garden.mjs");
    return garden.then(({ gardenPreview }) => ({
      count:3, mode:"Online together", label:"Garden preview",
      hint:"Choose Daily meetup to join today’s plot. Plant on gold marks, water the buds and collect nectar to finish a Bee Trail together. Copy link invites a friend to the same patch.",
      draw(index,width) {
        const canvas = document.createElement("canvas");
        canvas.width = width;
        canvas.height = Math.round(width*0.6);
        gardenPreview(canvas,index);
        return canvas;
      },
    }));
  }
  collection ??= Promise.all([
    import("../player/club/gallery.mjs"),
    import("../player/club/openings.mjs"),
    import("../player/midway.mjs"),
    import("../player/club/classics.mjs"),
  ]);
  return collection.then(([{thumbnail,modeOf,hasInvite},{scenes,default:opening},{midway},{classics}])=>{
    const game = midway.get(id);
    const info = game || classics.get(id);
    const frames = scenes?.[id] ?? [opening?.[id]];
    if (!info || !frames.length) return null;
    return {
      count:frames.length, hint:info.hint,
      mode:modeOf(id,info)+(hasInvite(id)?" · Friend links":""), label:"Gameplay",
      draw(index,width) {
        return thumbnail(id,game,frames[index],width).querySelector("canvas");
      },
    };
  });
}

// A thumbnail is cheap but a hundred of them in two lists still add up.
// Observe only currently mounted release cards. Replacing the list, opening
// another directory or filtering cannot retain a detached canvas tree.
let observer;
async function illustrate(node) {
  const id = node.dataset.preview;
  delete node.dataset.preview;
  try {
    const sampleSet = await sample(id);
    if (!node.isConnected || !sampleSet) return;
    const cover = sampleSet.draw(Math.min(1,sampleSet.count-1),160);
    if (cover) {
      node.classList.add("game-cover");
      node.replaceChildren(cover);
    }
  } catch { /* Retain the bundled symbol if a preview is unavailable. */ }
}

export function revealCovers() {
  if (!("IntersectionObserver" in window)) return;
  observer ??= new IntersectionObserver(entries=>{
    for (const {target,isIntersecting} of entries) {
      if (isIntersecting && target.isConnected && target.dataset.preview) {
        observer.unobserve(target);
        illustrate(target);
      }
    }
  },{rootMargin:"96px"});
  observer.disconnect();
  for (const node of document.querySelectorAll(".art[data-preview]")) observer.observe(node);
}

function element(tag,cls,value) {
  const el = document.createElement(tag);
  if (cls) el.className = cls;
  if (value != null) el.textContent = value;
  return el;
}
function selector(title,content,onClick) {
  const button = element("button","",content);
  button.type = "button";
  button.setAttribute("aria-label",title);
  button.onclick = onClick;
  return button;
}

// Only the selected release receives a full-size render. Navigation is
// manual so a reader can inspect a position without racing an auto-slider.
export async function showScreens(item,poster,tags,guide) {
  try {
    const set = await sample(item.id);
    if (!poster.isConnected || !set) return;
    const reel = element("section","game-reel");
    reel.setAttribute("aria-label",item.title+" screenshots");
    reel.setAttribute("aria-roledescription","carousel");
    reel.dataset.game = item.id;
    const stage = element("div","game-stage");
    const controls = element("div","game-scenes");
    const output = element("span","scene-current");
    output.setAttribute("role","status");
    output.setAttribute("aria-atomic","true");
    const sheets = new Map();
    let current = 0;
    function show(index) {
      index = (index+set.count)%set.count;
      if (!sheets.has(index)) {
        const canvas = set.draw(index,960);
        if (!canvas) return false;
        canvas.setAttribute("role","img");
        const description=set.descriptions?.[index] ?? (index ? "In play" : "Opening position");
        canvas.setAttribute("aria-label",item.title+" · "+description+
          " · "+(index+1)+" of "+set.count);
        sheets.set(index,canvas);
      }
      current = index;
      stage.replaceChildren(sheets.get(index));
      output.textContent = set.label+" · "+(index+1)+" / "+set.count;
      return true;
    }
    if (!show(0)) return;
    if (set.count > 1) {
      controls.append(selector("Previous screenshot","←",()=>show(current-1)),output,
        selector("Next screenshot","→",()=>show(current+1)));
      reel.onkeydown = e=>{
        if (e.altKey || e.metaKey || e.ctrlKey) return;
        if (e.key === "ArrowLeft" || e.key === "ArrowRight") {
          e.preventDefault();
          show(current + (e.key === "ArrowRight" ? 1 : -1));
        }
      };
      let drag;
      stage.onpointerdown = e=>{
        if (!e.isPrimary || e.button !== 0) return;
        drag = {x:e.clientX,y:e.clientY};
        stage.setPointerCapture(e.pointerId);
      };
      stage.onpointerup = e=>{
        if (!drag || !e.isPrimary) return;
        const dx = e.clientX-drag.x, dy = e.clientY-drag.y;
        drag = null;
        if (Math.abs(dx)>38 && Math.abs(dx)>Math.abs(dy)) show(current+(dx<0?1:-1));
      };
      stage.onpointercancel = ()=>{ drag = null; };
    } else controls.append(output);
    reel.append(stage,controls);
    poster.replaceWith(reel);
    if (set.mode) tags.prepend(element("b","game-mode",set.mode));
    if (set.hint) {
      guide.append(element("summary","","How to play"),element("p","",set.hint));
      guide.hidden = false;
    }
  } catch { /* The regular release artwork and launch actions still work. */ }
}
