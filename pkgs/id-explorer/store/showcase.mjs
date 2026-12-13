// Static catalog art comes exclusively from the build's sample views. Do
// not instantiate a guest, join a game, or touch browser saves to browse.
// Dynamic imports let a minimal store package keep its normal launch UI.
let collection, garden, reach;
let postcards;
function sample(id) {
  if (id === "aurora-reach") {
    reach ??= import("../reach/sea.mjs");
    return reach.then(({reachPreview,voyageScenes})=>({
      count:voyageScenes.length, mode:"Solo or shared ocean", label:"Voyage",
      descriptions:voyageScenes,
      hint:"Tap the sea or chart to steer. Sail four steps east to light your first beacon. Take the shortest route to each destination to keep your bonus going. Open Crew & ship to join the public ocean or invite friends on a private voyage.",
      draw(index,width) {
        const canvas=document.createElement("canvas");
        canvas.width=width;
        canvas.height=Math.round(width*.6);
        return reachPreview(canvas,index);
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
