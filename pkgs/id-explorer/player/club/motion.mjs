// Feedback is a short-lived, pointer-transparent layer above the completed
// Roc frame. The game, the accessible view, hit tests and screenshots never
// depend on an animation frame. No canvas reads cross the GPU/CPU boundary.
const gold="#ffda72", mint="#75ffe3", coral="#ff9981", ice="#9aeaff";
const circle = Math.PI*2;
const maxEffects=16;

// Called at the original drawing coordinates, before painting a moving actor.
// Only the live game requests patches of terrain from underneath its actors.
export function figure(ctx,kind,value,x,y,w,h=w,selected=false) {
  const item={kind,value,x,y,w,h,selected};
  if (kind==="actor") ctx.canvas?.midwayGround?.(item);
  ctx.canvas?.midwayFigures?.push(item);
}

const boards = new Set(["glass-orchard","tide-lines","cairn"]);
const race = new Set(["lantern-karts","dockyard-dash"]);
const fast = new Set(["bricks","paddle-ball","light-trails","asteroids","space-invaders","pacifism"]);
function tiles(id,tokens) {
  const items=[];
  for (const [i,j,glyph,selected,count] of tokens) {
    if (id==="cistern-keep") {
      items.push({kind:"gauge",value:glyph+count,x:90+180*i,y:42+84*j,w:157,h:66,selected});
      continue;
    }
    const actor=race.has(id) ? glyph==="A" || glyph==="B"
      : glyph==="@" || (id==="switchback" && glyph==="^");
    const kind=actor ? "actor" : boards.has(id) ? "tile" :
      id==="prism-quay" ? "beam" : id==="delta-works" ? "flow" : "cell";
    const value=actor && !race.has(id) ? "hero" : glyph+(count??"");
    items.push({kind,value,x:12+i*24,y:12+j*24,w:21,h:21,selected});
  }
  return items;
}

function halls(state) {
  const items=[];
  for (const [key,side] of [["moss",1],["iris",-1]]) {
    const hall=state[key];
    const xAt=x=>side===1 ? x : 320-x;
    for (const [index,pc] of [hall.a,hall.b,hall.c].slice(0,hall.crew).entries()) {
      const x=114+pc*4;
      items.push({kind:"actor",value:key+index,x:xAt(x),
        y:21+Math.round(8*Math.sin((x-110)*Math.PI/104)),w:6,h:6});
    }
    items.push({kind:"slot",value:hall.cursor+":"+hall.plan,x:xAt(114+4*hall.cursor),y:17,w:6,h:6});
    items.push({kind:"hall",value:hall.depth+":"+hall.hp,x:xAt(57),y:35,w:94,h:16});
  }
  return items;
}

const location=item=>item.kind+"@"+item.x+","+item.y;
const samePlace=(a,b)=>a.x===b.x && a.y===b.y;
// Read confirmed counters from the guest's semantic row, not a fixed row
// number that can change when a game adds goals, help or a new dashboard.
const rollPatterns={
  "pig-picnic":[/^Rounds: P1 \d+ - \d+ P2   Rolls: \d+\/\d+ \(Total (\d+)\)/,
    /^Die [0-6] +Rolls (\d+)\/60$/],
  "shutter-nine":[/^Dice \[[1-6]\] \[(?:[1-6]|-)\]  Tgt \d+ \| .*\bT:(\d+)\s*$/],
  "fleet-five":[/^Voy (\d+)\/\d+ .+? Roll (\d+)\/3\b/,/^Roll (\d+)$/],
  "summit-dice":[/^SUMMIT DICE Lv\d+ +Score \d+ +Pitch (\d+)\/\d+\b/],
};
function rollStamp(id,view) {
  const patterns=rollPatterns[id];
  if(!patterns) return null;
  for(const pattern of patterns) {
    const rows=view.split("\n").map(row=>row.startsWith("| ")&&row.endsWith(" |")?row.slice(2,-2).trimEnd():row);
    const matches=rows.map(row=>pattern.exec(row)).filter(Boolean);
    if(matches.length===1) return matches[0].slice(1).join("/");
    if(matches.length>1) return null;
  }
  return null;
}

// The same face can come up twice. Use the visible throw counter when
// available to animate those rolls, while keeping locked dice stationary.
export function planMotion(id,before,after) {
  if (!before || before.view===after.view) return [];
  const previous=new Map(before.items.map(item=>[location(item),item]));
  const focus=before.items.find(p=>p.selected);
  const previousActor=value=>before.items.find(p=>p.kind==="actor" && p.value===value);
  const effects=[];
  const previousRoll=rollStamp(id,before.view), nextRoll=rollStamp(id,after.view);
  const rolled=previousRoll!==null && nextRoll!==null && previousRoll!==nextRoll;
  const add=(type,to,from=to,ms=210)=>effects.push({type,to,from,ms});
  for (const item of after.items) {
    const {kind,value,selected}=item;
    const old=previous.get(location(item));
    if (selected && !old?.selected) add("focus",item,focus,145);
    if (kind==="actor") {
      const from=previousActor(value);
      if (!from) continue;
      if (!samePlace(from,item)) {
        // Don't draw a path through the entire board on wraps, respawns
        // or new levels. Mark the new position instead.
        const travel=Math.hypot(from.x-item.x,from.y-item.y);
        if (travel>5*Math.max(item.w,item.h)) add("burst",item);
        else add("move",item,from,fast.has(id)?86:142);
      } else if (["switchback","rain-diver","lantern-karts","comet-rally"].includes(id) &&
          before.view.split("\n",1)[0]!==after.view.split("\n",1)[0]) {
        add("wake",item,item,168);
      }
      continue;
    }
    if (kind==="pin") {
      if (old?.value==="O" && value===".") add("burst",item);
      continue;
    }
    if (kind==="track") continue;
    if (kind==="die") {
      const held=after.items.some(p=>p.kind==="hold" && p.x===item.x && p.value);
      if (!held && (rolled || value!==old?.value)) add("roll",item,item,245);
      continue;
    }
    if (kind==="card") {
      // A hand fans out and recenters as cards leave. A focus nudge
      // isn't another deal. Hidden and removed faces stay hidden.
      if (value==="--" || value==="??") {
        if (old && old.value!==value) add("burst",item);
      } else if (value!==old?.value &&
          !before.items.some(p=>p.kind==="card" && p.value===value && Math.abs(p.x-item.x)<1 && Math.abs(p.y-item.y)<=16)) {
        add("flip",item,item,202);
      }
      continue;
    }
    if (kind==="lock" && !old) add("burst",item);
    if (!old || old.value===value) {
      if (kind==="slot" && !old) add("burst",item);
      continue;
    }
    if (kind==="tile" && id==="quarry-four" && value!==".") {
      add("drop",item,{...item,y:17},248);
    } else if (kind==="tile" && id==="compass-flip" && old.value!=="." && value!==".") {
      add("turn",item,item,218);
    } else if (kind==="cup" && value>old.value) add("sow",item,focus,273);
    else if (kind==="edge") add("fuse",item,item,222);
    else if (kind==="wheel") add("spin",item,item,460);
    else if (kind==="shutter" && value==="closed") add("shut",item,item,180);
    else if (kind==="trail" && value>old.value) {
      const step=n=>({...item,y:item.y-32*(n-1)});
      add("sow",step(value),step(old.value),220);
    } else if ((kind==="stone" && (value==="A" || value==="B")) ||
        (kind==="tile" && ["chess","checkers","citadel-race"].includes(id) && value!==".")) {
      const from=before.items.find(p=>p.kind===kind && p.value===value &&
        after.items.some(q=>q.kind===kind && samePlace(q,p) && q.value!==value));
      add(from?"slide":"burst",item,from,185);
    } else if (kind==="beam" || kind==="flow" || kind==="gauge") add("ripple",item);
    else if (kind==="cell") {
      if (id==="cells") add(value?"burst":"ripple",item);
      else if (value==="!" || value==="X") add("burst",item);
    } else if (kind!=="stone") add("burst",item);
  }
  if (id==="lantern-lanes") {
    // The + signs preview the *next* throw. Trace a changed aim lightly.
    // On a pinfall, follow the previous shot's path, including its spin.
    const path=items=>items.filter(p=>p.kind==="track").reverse();
    const next=path(after.items), prior=path(before.items);
    const hit=after.items.some(p=>p.kind==="pin" && p.value==="." && previous.get(location(p))?.value==="O");
    const route=hit?prior:next;
    if (route.length>1 && (hit || next.length!==prior.length ||
        next.some((p,i)=>!samePlace(p,prior[i]) || p.value!==prior[i].value))) {
      effects.push({type:hit?"bowl":"guide",to:route.at(-1),from:route[0],route,ms:hit?340:217});
    }
  }
  if (id==="burrow" || id==="colony" || id==="basalt-borough" || id==="rune-caverns") {
    const remaining=new Set(after.items.map(location));
    for (const item of before.items) {
      if ((item.kind==="tile" || item.kind==="foe") && !remaining.has(location(item))) add("burst",item);
    }
  }
  // Large map changes should not displace the actor or the selection cue.
  const priority=item=>item.type==="move" || item.type==="focus" || item.type==="wake";
  return [...effects.filter(priority),...effects.filter(e=>!priority(e))].slice(0,maxEffects);
}

function disc(c,x,y,r,fill) {
  c.fillStyle=fill;
  c.beginPath();
  c.arc(x,y,r,0,circle);
  c.fill();
}
function panel(c,w,h,r,fill) {
  c.beginPath();
  if (c.roundRect) c.roundRect(-w/2,-h/2,w,h,r);
  else c.rect(-w/2,-h/2,w,h);
  c.fillStyle=fill;
  c.fill();
}

function draw(c,scene,e,t,sx,sy) {
  const {to,from,type}=e;
  const {x,y,w,h,value}=to;
  const size=Math.min(w,h);
  const ease=1-(1-t)**3;
  const lift=Math.sin(t*Math.PI);
  const dx=(from.x-x)*(1-ease), dy=(from.y-y)*(1-ease);
  const tint=value==="A" || value==="blue" ? mint :
    value==="B" || value==="amber" || value==="X" || value==="!" ? coral : gold;
  const copy=()=>c.drawImage(scene,(x-w/2)*sx,(y-h/2)*sy,w*sx,h*sy,-w/2,-h/2,w,h);
  c.translate(x,y);
  if (type==="bowl" || type==="guide") {
    const n=t*(e.route.length-1), i=Math.floor(n);
    const a=e.route[i], b=e.route[i+1] || a;
    c.translate(a.x+(b.x-a.x)*(n-i)-x,a.y+(b.y-a.y)*(n-i)-y);
    if (type==="guide") {
      disc(c,0,0,9,ice+"77");
      disc(c,0,0,4,"white");
      return;
    }
    c.scale(1-0.45*t,1-0.45*t);
    c.rotate(t*circle*2);
    disc(c,0,0,15,"#101529");
    disc(c,0,0,13,ice);
    for (const [px,py] of [[-4,-4],[3,-4],[0,3]]) disc(c,px,py,2.5,"#101529");
  } else if (type==="turn" || type==="drop") {
    c.fillStyle="#101529";
    c.beginPath();
    c.arc(0,0,size/2,0,circle);
    c.fill();
    if (type==="drop") c.translate(0,(from.y-y)*(1-t*t));
    else c.scale(Math.max(.03,Math.abs(Math.cos(Math.PI*t))),1);
    c.beginPath();
    c.arc(0,0,size/2,0,circle);
    c.clip();
    if (type==="turn" && t<.5) disc(c,0,0,size*.45,gold);
    else copy();
  } else if (type==="move" || type==="slide") {
    if (to.ground) c.drawImage(to.ground,-w/2,-h/2,w,h);
    // Wake along the path, short enough to identify a fast-moving ball.
    for (let i=4;i>=1;i--) {
      const lag=1-Math.max(0,ease-i*0.075);
      c.globalAlpha=(5-i)*0.19*lift;
      disc(c,(from.x-x)*lag,(from.y-y)*lag,size*(0.23-i*0.035),i%2?tint:ice);
    }
    c.translate(dx,dy-(type==="slide"?size*0.22*lift:0));
    c.globalAlpha=to.ground ? 1 : 0.76*(1-t);
    // Long paddles keep their full contact surface, including both ends.
    if (Math.max(w,h)<2*size) {
      c.beginPath();
      c.ellipse(0,0,w/2,h/2,0,0,circle);
      c.clip();
    }
    copy();
  } else if (type==="roll" || type==="flip") {
    // Only the final, already-visible face is sampled from the scene.
    // The reverse carries no information from a previous player's hand.
    panel(c,w,h,5,"#111831");
    if (type==="roll") {
      c.translate(0,-lift*h*0.17);
      c.rotate((1-ease)*circle*(x%3 ? 1 : -1));
      c.scale(1-0.14*lift,1-0.22*lift);
      copy();
    } else {
      c.scale(Math.max(0.04,Math.abs(Math.cos(t*Math.PI))),1+lift*0.06);
      if (t<0.5) {
        panel(c,w,h,5,gold);
        panel(c,w-5,h-5,4,"#3d437d");
        c.rotate(Math.PI/4);
        panel(c,w*0.36,w*0.36,3,ice);
        panel(c,w*0.2,w*0.2,2,"#3d437d");
      } else copy();
    }
  } else if (type==="spin") {
    c.rotate(circle*1.5*(1-ease));
    const r=w/2+19*(1-ease);
    disc(c,0,-r,8,gold);
    disc(c,-1,-r-1,6,"white");
  } else if (type==="sow") {
    c.translate(dx,dy-32*lift);
    disc(c,0,1,9,"#1a2130");
    disc(c,0,0,7,mint);
    disc(c,-2,-3,2,"white");
  } else if (type==="shut") {
    const H=h*(1-ease);
    c.translate(0,h/2-H/2);
    panel(c,w,H,4,"#382a29");
    panel(c,w,H*0.83,4,gold);
  } else if (type==="fuse") {
    c.translate(w>h?w*(t-0.5):0,h>w?h*(t-0.5):0);
    disc(c,0,0,11,tint+"65");
    disc(c,0,0,6,tint);
    disc(c,0,0,3,"white");
  } else if (type==="wake") {
    c.globalAlpha=1-t;
    for (const dir of [-1,1]) {
      c.fillStyle=ice;
      c.fillRect(w*dir*0.39,h*(value==="diver"?-1:1)*(0.25+t*0.5),1.9,h*0.3);
    }
  } else if (type==="focus" || type==="ripple") {
    c.globalAlpha=1-t;
    c.strokeStyle=type==="focus"?gold:ice;
    c.lineWidth=Math.max(1.5,size*0.066);
    c.beginPath();
    const scale=type==="focus" ? 0.58+ease*0.17 : 0.19+ease*0.38;
    c.ellipse(0,0,w*scale,h*scale,0,0,circle);
    c.stroke();
  } else {
    c.globalAlpha=1-t;
    for (let i=0;i<8;i++) {
      c.rotate(circle/8);
      c.fillStyle=i%2 ? "#fffce0" : tint;
      c.fillRect(-size*0.045,-size*(0.29+ease*0.59),size*0.09,size*0.17);
    }
  }
}

export function createMotion(id) {
  const preference=window.matchMedia?.("(prefers-reduced-motion: reduce)");
  let previous,layer,job,paused=false;
  const patches=new Map();
  function stop() {
    if (job!==undefined) cancelAnimationFrame(job);
    job=undefined;
    layer?.remove();
  }
  function reset() {
    stop();
    previous=undefined;
  }
  function disabled() {
    return paused || preference?.matches || document.hidden ||
      typeof requestAnimationFrame!=="function";
  }
  preference?.addEventListener?.("change",reset);

  // Capture only the new actor footprint just before the renderer draws
  // over it, so a moving actor doesn't also appear at its destination.
  function ground(item) {
    if (!previous || disabled()) return;
    const last=previous.items.find(p=>p.kind==="actor" && p.value===item.value);
    if (!last || samePlace(item,last)) return;
    const {x,y,w,h}=item;
    const logicalW=Number(this.dataset?.logicalWidth)||480,logicalH=Number(this.dataset?.logicalHeight)||288;
    const sx=this.width/logicalW,sy=this.height/logicalH;
    let patch=patches.get(item.value);
    if (!patch) {
      patch=document.createElement("canvas");
      // Some games issue a new actor id on each launch.
      if (patches.size>=maxEffects) patches.delete(patches.keys().next().value);
      patches.set(item.value,patch);
    }
    if (patch.width!==Math.ceil(w*sx)) patch.width=Math.ceil(w*sx);
    if (patch.height!==Math.ceil(h*sy)) patch.height=Math.ceil(h*sy);
    const brush=patch.getContext("2d");
    if (brush) {
      brush.drawImage(this,(x-w/2)*sx,(y-h/2)*sy,w*sx,h*sy,0,0,patch.width,patch.height);
      item.ground=patch;
    }
  }

  function paint(surface,view,state) {
    const scene=surface.querySelector("canvas.midway-scene");
    if (!scene || disabled()) return reset();
    const loom=id==="loomdeep";
    const W=Number(scene.dataset.logicalWidth) || (loom?320:480);
    const H=Number(scene.dataset.logicalHeight) || (loom?57:288);
    const items=loom ? halls(state) : scene.midwayFigures || tiles(id,scene.midwayTokens || []);
    if (scene.midwayFigures) scene.midwayGround=ground;
    const next={view,items};
    const effects=planMotion(id,previous,next);
    previous=next;
    stop();
    if (!effects.length) return;
    layer??=document.createElement("canvas");
    layer.className="midway-fx";
    layer.setAttribute("aria-hidden","true");
    if (layer.width!==scene.width) layer.width=scene.width;
    if (layer.height!==scene.height) layer.height=scene.height;
    const c=layer.getContext("2d");
    if (!c) return;
    const parent=scene.parentElement;
    if (getComputedStyle(parent).position==="static") parent.style.position="relative";
    Object.assign(layer.style,{
      position:"absolute",pointerEvents:"none",margin:"0",objectFit:"contain",
      left:scene.offsetLeft+"px",top:scene.offsetTop+"px",
      width:scene.offsetWidth+"px",height:scene.offsetHeight+"px",
    });
    parent.append(layer);
    const sx=scene.width/W,sy=scene.height/H;
    c.setTransform(sx,0,0,sy,0,0);
    c.imageSmoothingEnabled=Boolean(scene.midwayFigures);
    const start=performance.now();
    const end=Math.max(...effects.map(e=>e.ms));
    function step(now) {
      const age=Math.max(0,now-start);
      if (age>=end || disabled() || !scene.isConnected) return stop();
      c.clearRect(0,0,W,H);
      for (const effect of effects) if (age<effect.ms) {
        c.save();
        draw(c,scene,effect,age/effect.ms,sx,sy);
        c.restore();
      }
      job=requestAnimationFrame(step);
    }
    step(start);
  }
  return {paint,reset,pause(value) {paused=Boolean(value); if (paused) reset();}};
}
