// The walker is a local camera and path planner. Only a deliberate action
// or arrival at a tapped object asks the game to open an interaction.
import {tile, sprite} from "./vale-art.mjs";

const unit = 32, stepMs = 140, runMs = 82;
const deadZone = 10, runZone = 48, doubleTapMs = 270;
const directions = {up:[0,-1], right:[1,0], down:[0,1], left:[-1,0]};
const horizontal = dir => dir==="left" || dir==="right";
const keys = new Map([
  ["arrowup","up"],["w","up"],["arrowright","right"],["d","right"],
  ["arrowdown","down"],["s","down"],["arrowleft","left"],["a","left"],
]);
const scenery = new Set(["tree","cliff","bridge"]);
const tall = new Set(["market","workshop","garden","inn","tower","shrine","warden"]);
const interactive = o => o.interactive ?? !scenery.has(o.kind);
const distance = (a,b) => Math.abs(a.x-b.x) + Math.abs(a.y-b.y);
const bearing = (a,b) => a.x < b.x ? "right" : a.x > b.x ? "left" : a.y < b.y ? "down" : "up";
const ink = "#1c233e", gold = "#ffd16e", mint = "#82ffe1";

function indexMap({ground,objects,width,height},live) {
  const rows = Array.from({length:height}, () => []);
  const byId = new Map(), occupants = new Map();
  const open = new Uint8Array(width*height);
  const inside = (x,y) => x>=0 && y>=0 && x<width && y<height;
  for (let y=0;y<height;y++) for (let x=0;x<width;x++)
    open[y*width+x] = ground[y][x] !== "water" && ground[y][x] !== "rock";
  for (const obj of objects) {
    if (!inside(obj.x,obj.y)) continue;
    const n = obj.y*width+obj.x;
    rows[obj.y].push(obj);
    if (obj.kind === "bridge") open[n] = 1;
    if (interactive(obj)) {
      byId.set(obj.id,obj);
      if (!occupants.has(n)) occupants.set(n,[]);
      occupants.get(n).push(obj);
    }
  }
  for (const obj of objects)
    if (obj.blocking !== false && obj.kind !== "bridge" && inside(obj.x,obj.y))
      open[obj.y*width+obj.x] = 0;
  const free = ({x,y}) => inside(x,y) && !!open[y*width+x];
  function at(x,y) {
    if (!inside(x,y)) return;
    const list=occupants.get(y*width+x);
    if (!live.size) return list;
    const visible=list?.filter(o=>!live.has(o.id)) ?? [];
    for (const peer of live.values()) if (peer.x===x && peer.y===y) visible.push(peer);
    return visible;
  }
  const find=id=>live.get(id) ?? byId.get(id);
  const point = n => ({x:n%width, y:Math.floor(n/width)});

  function nearestFree(start) {
    if (free(start)) return {x:start.x,y:start.y};
    let found, best = Infinity;
    for (let i=0;i<open.length;i++) if (open[i]) {
      const p = point(i), d = distance(start,p);
      if (d < best) { found=p; best=d; }
    }
    return found;
  }

  // Breadth first search stops at the closest reachable interaction tile.
  // A blocked side of a building should not strand a visitor on that side.
  const parent = new Int32Array(open.length), queue = new Int32Array(open.length);
  function route(start,end,radius) {
    const first = start.y*width+start.x;
    parent.fill(-1);
    parent[first] = first;
    queue[0] = first;
    let count = 1;
    function visit(from,to) {
      if (!open[to] || parent[to] !== -1) return;
      parent[to] = from;
      queue[count++] = to;
    }
    for (let head=0;head<count;head++) {
      const n = queue[head], p = point(n);
      if (distance(p,end) <= radius) {
        const path = [];
        for (let i=n;i!==first;i=parent[i]) path.push(point(i));
        return path.reverse();
      }
      if (p.x>0) visit(n,n-1);
      if (p.x+1<width) visit(n,n+1);
      if (p.y>0) visit(n,n-width);
      if (p.y+1<height) visit(n,n+width);
    }
    return null;
  }
  return {rows,find,free,at,nearestFree,route,inside};
}

function bracket(ctx,x,y,color) {
  for (const [sx,sy] of [[0,0],[1,0],[0,1],[1,1]]) {
    const a=x+2+27*sx, b=y+3+26*sy;
    ctx.fillStyle=ink;
    ctx.fillRect(a-1-6*sx,b-1,10,4);
    ctx.fillRect(a-1,b-1-6*sy,4,10);
    ctx.fillStyle=color;
    ctx.fillRect(a-6*sx,b,8,2);
    ctx.fillRect(a,b-6*sy,2,8);
  }
}

function compass(ctx,w,h,x,y,steps) {
  // Leave the marker on the same bearing even at a camera boundary.
  const dx=x-w/2, dy=y-h/2;
  const k=Math.min((w/2-23)/Math.abs(dx),(h/2-14)/Math.abs(dy));
  ctx.save();
  ctx.translate(Math.round(w/2+dx*k),Math.round(h/2+dy*k));
  ctx.fillStyle=ink;
  ctx.fillRect(-19,-9,38,18);
  ctx.fillStyle=gold;
  ctx.fillRect(-19,8,38,1);
  ctx.textAlign="center";
  ctx.font="bold 10px monospace";
  ctx.fillText(String(steps),6,4);
  ctx.translate(-11,0);
  ctx.rotate(Math.atan2(dy,dx));
  ctx.beginPath();
  ctx.moveTo(6,0); ctx.lineTo(-4,-5); ctx.lineTo(-2,0); ctx.lineTo(-4,5);
  ctx.fill();
  ctx.restore();
}

// Draw the stick in CSS pixels so steering and sprint thresholds match the
// ring even on a tall screen with a downscaled canvas backing store.
function drawStick(ctx,canvas,stick,running) {
  const r=canvas.getBoundingClientRect();
  const length=Math.hypot(stick.dx,stick.dy);
  const k=length<deadZone ? 0 : Math.min(1,runZone/length);
  const accent=running ? gold : mint;
  ctx.save();
  ctx.scale(canvas.width/r.width,canvas.height/r.height);
  ctx.translate(stick.x-r.left,stick.y-r.top);
  function disk(x,y,r,fill,stroke) {
    ctx.beginPath();
    ctx.arc(x,y,r,0,Math.PI*2);
    ctx.fillStyle=fill;
    ctx.fill();
    ctx.lineWidth=2;
    ctx.strokeStyle=stroke;
    ctx.stroke();
  }
  disk(0,0,runZone,"#10192b80",accent);
  disk(0,0,deadZone,"#10192b60","#ffffff80");
  disk(stick.dx*k,stick.dy*k,14,accent,ink);
  ctx.restore();
}

export function createWalk(canvas,{interact,focus,arrive,blocked,step}={}) {
  const ctx=canvas.getContext("2d",{alpha:false});
  const doc=canvas.ownerDocument, win=doc.defaultView;
  const reduced=win.matchMedia("(prefers-reduced-motion: reduce)");
  const held=new Map(), live=new Map();
  const listeners=new AbortController();
  const on=(node,name,fn) => node.addEventListener(name,fn,{signal:listeners.signal});
  const previousRendering=canvas.style.imageRendering;
  const addedTabIndex=!canvas.hasAttribute("tabindex");
  if (addedTabIndex) canvas.tabIndex=0;
  canvas.style.imageRendering="pixelated";
  let view, grid, hero, follower, motion, facing="down", petFacing="down";
  let goal=null, selected, direction, diagonal, target, path=[], trail=[], autoAction=false;
  let run=false, shift=false, quick=false, previousPress, lastDir;
  let stick, suppressClick=false;
  const running=()=>run || quick || shift || !!stick?.sprinting;
  let frame=0, lastDraw=0, ox=0, oy=0, warning, disposed=false, moved=false;
  const position=() => hero ? {x:hero.x,y:hero.y} : null;
  function syncPosition() {
    canvas.dataset.x=String(hero.x);
    canvas.dataset.y=String(hero.y);
  }

  function visible() {
    if (disposed || !hero || doc.hidden || canvas.closest("[hidden],[inert]")) return false;
    if (canvas.checkVisibility && !canvas.checkVisibility({visibilityProperty:true})) return false;
    const rect=canvas.getBoundingClientRect();
    return rect.width>0 && rect.height>0 && rect.top<win.innerHeight && rect.bottom>0 &&
      rect.left<win.innerWidth && rect.right>0;
  }
  function modal() {
    return !!doc.querySelector('dialog[open], [aria-modal="true"]:not([hidden])');
  }
  function updateFocus(preferred=null) {
    const [dx,dy]=directions[facing];
    const next=grid.find(preferred);
    const candidates=[
      ...(grid.at(hero.x+dx,hero.y+dy) || []),
      ...(grid.at(hero.x,hero.y) || []),
    ];
    for (const [a,b] of Object.values(directions)) {
      if (a!==dx || b!==dy) candidates.push(...(grid.at(hero.x+a,hero.y+b) || []));
    }
    const nearby=next && distance(hero,next)<=1 ? next :
      grid.at(hero.x+dx,hero.y+dy)?.[0] ?? candidates.find(o=>o.id===goal) ?? candidates[0];
    const id=nearby?.id ?? null;
    if (selected!==id) {
      selected=id;
      focus?.(id);
    }
    return id;
  }
  function requestDraw() {
    if (!frame && !disposed && hero && !doc.hidden) frame=win.requestAnimationFrame(tick);
  }
  function resize() {
    if (disposed || !canvas.clientWidth || !canvas.clientHeight) return;
    const scale=Math.min(2,Math.max(1.16,canvas.clientHeight/304));
    const w=Math.round(canvas.clientWidth/scale), h=Math.round(canvas.clientHeight/scale);
    if (canvas.width!==w || canvas.height!==h) {
      canvas.width=w;
      canvas.height=h;
    }
    ctx.imageSmoothingEnabled=false;
    lastDraw=0;
    requestDraw();
  }
  function paint(now) {
    const t=reduced.matches ? 0 : now/1000;
    const phase=motion && !reduced.matches ? Math.min(1,Math.max(0,(now-motion.start)/motion.ms)) : 0;
    const lerp=(a,b) => Math.round((a+(b-a)*phase)*unit);
    const hx=lerp(hero.x,motion?.to.x ?? hero.x), hy=lerp(hero.y,motion?.to.y ?? hero.y);
    const px=lerp(follower.x,hero.x), py=lerp(follower.y,hero.y);
    const w=canvas.width, h=canvas.height;
    const camera=(v,size,extent) => extent<size ? Math.round((extent-size)/2) :
      Math.max(0,Math.min(extent-size,Math.round(v+16-size/2)));
    ox=camera(hx,w,view.width*unit);
    oy=camera(hy,h,view.height*unit);
    const left=Math.max(0,Math.floor(ox/unit)), top=Math.max(0,Math.floor(oy/unit));
    const right=Math.min(view.width,Math.ceil((ox+w)/unit));
    const bottom=Math.min(view.height,Math.ceil((oy+h)/unit)+1);
    ctx.imageSmoothingEnabled=false;
    ctx.fillStyle="#10192b";
    ctx.fillRect(0,0,w,h);
    ctx.save();
    ctx.translate(-ox,-oy);
    for (let y=top;y<bottom;y++) for (let x=left;x<right;x++) {
      const seed=(Math.imul(x,73856093)^Math.imul(y,19349663)^Math.imul(view.world,83492791))>>>0;
      tile(ctx,view.ground[y][x],x*unit,y*unit,seed,t);
    }
    for (const p of path) {
      if (p.x<left || p.x>=right || p.y<top || p.y>=bottom) continue;
      ctx.fillStyle=ink;
      ctx.fillRect(p.x*unit+13,p.y*unit+15,6,6);
      ctx.fillStyle="#fff4ad";
      ctx.fillRect(p.x*unit+14,p.y*unit+16,4,4);
    }
    if (target && target.id==null) bracket(ctx,target.x*unit,target.y*unit,mint);
    if (warning && now<warning.until) bracket(ctx,warning.x*unit,warning.y*unit,"#ff8980");
    else warning=null;
    const interest=trail[0] ?? grid.find(goal);
    for (let i=trail.length-1;i>=0;i--) {
      const p=trail[i];
      if (p.x<left || p.x>=right || p.y<top || p.y>=bottom) continue;
      const x=p.x*unit+16, y=p.y*unit+16;
      if (i) {
        ctx.fillStyle=ink;
        ctx.fillRect(x-4,y-4,8,8);
        ctx.fillStyle=mint;
        ctx.fillRect(x-3,y-3,6,6);
      } else {
        ctx.beginPath();
        ctx.arc(x,y,11+Math.sin(t*5),0,Math.PI*2);
        ctx.lineWidth=5;
        ctx.strokeStyle=ink;
        ctx.stroke();
        ctx.lineWidth=3;
        ctx.strokeStyle=gold;
        ctx.stroke();
      }
    }
    const nearby=grid.find(selected);
    for (let y=top;y<bottom;y++) {
      for (const o of grid.rows[y]) {
        if (o.x<left || o.x>=right || live.has(o.id)) continue;
        sprite(ctx,o.kind,o.x*unit,y*unit,t,o);
      }
      for (const peer of live.values()) {
        if (peer.y!==y || peer.x<left || peer.x>=right) continue;
        const overlap=peer.x===hero.x && peer.y===hero.y;
        const x=peer.x*unit+(overlap ? 15 : 0);
        sprite(ctx,"peer",x,y*unit,t,peer);
        ctx.fillStyle=ink;
        ctx.fillRect(x+12,y*unit-5,8,7);
        ctx.fillStyle=mint;
        ctx.fillRect(x+13,y*unit-4,6,5);
      }
      if (view.pet && Math.round(py/unit)===y) {
        const resting=px===hx && py===hy;
        sprite(ctx,view.pet,px+(resting ? -16 : 0),py+3,t,{facing:petFacing,moving:!!motion,tamed:true});
      }
      if (Math.round(hy/unit)===y)
        sprite(ctx,"hero",hx,hy,t,{facing,moving:!!motion,seed:view.me,look:view.look});
    }
    if (nearby && !motion && nearby!==interest) bracket(ctx,nearby.x*unit,nearby.y*unit,mint);
    if (!trail.length && interest && interest.x>=left && interest.x<right &&
        interest.y>=top && interest.y*unit<oy+h) {
      const x=interest.x*unit, y=interest.y*unit;
      bracket(ctx,x,y,gold);
      const ay=Math.max(oy+2,y-(tall.has(interest.kind) ? 33 : 12)+Math.round(2*Math.sin(t*4)));
      for (let i=0;i<4;i++) {
        ctx.fillStyle=ink;
        ctx.fillRect(x+9+i*2,ay+i*2,14-i*4,4);
        if (i<3) {
          ctx.fillStyle=i===0 ? "#fff4ad" : gold;
          ctx.fillRect(x+10+i*2,ay+1+i*2,12-i*4,2);
        }
      }
    }
    ctx.restore();
    if (interest) {
      const x=interest.x*unit+16-ox, y=interest.y*unit+16-oy;
      if (x<6 || x>w-6 || y<6 || y>h-6) compass(ctx,w,h,x,y,distance(hero,interest));
    }
    if (stick?.dragging) drawStick(ctx,canvas,stick,running());
    lastDraw=now;
  }

  function releaseStick() {
    if (!stick) return;
    const id=stick.id;
    stick=null;
    try { if (canvas.hasPointerCapture?.(id)) canvas.releasePointerCapture?.(id); } catch {}
  }
  function stop() {
    releaseStick();
    held.clear();
    direction=diagonal=target=null;
    path=[];
    quick=autoAction=false;
    requestDraw();
  }
  function interrupt() {
    stop();
    moved=shift=false;
    previousPress=motion=null;
    if (hero && !disposed) updateFocus();
  }
  function fail(pos) {
    warning={...pos,until:win.performance.now()+420};
    stop();
    blocked?.(pos.id ?? null);
    return false;
  }
  function settle() {
    const id=target?.id ?? null, activate=autoAction;
    target=null;
    autoAction=false;
    const obj=grid.find(id);
    if (obj && distance(hero,obj)===1) facing=bearing(hero,obj);
    const near=updateFocus(id);
    if (moved) {
      moved=false;
      arrive?.(hero.x,hero.y);
    }
    // A disappearing merchant can never redirect a queued purchase to a
    // different occupant of its old tile.
    if (activate && near!=null && (id==null || id===near)) {
      stop();
      interact?.(near);
      return true;
    }
    return false;
  }
  function startStep(now) {
    if (motion || !hero) return;
    let to=path.shift();
    let ms=running()?runMs:stepMs;
    if (!to && direction) {
      const neighbor=dir=>{
        const [dx,dy]=directions[dir];
        return {x:hero.x+dx,y:hero.y+dy};
      };
      // Every substep must be legal on its own. Slide against walls when
      // only one axis is free, without a diagonal shortcut across corners.
      facing=direction;
      to=neighbor(direction);
      if (diagonal) {
        const other=neighbor(diagonal);
        if (grid.free(other)) {
          if (!grid.free(to)) to=other;
          else {
            if (lastDir && horizontal(direction)===horizontal(lastDir)) to=other;
            ms*=Math.SQRT1_2;
          }
        }
      }
    }
    if (!to || !grid.free(to)) {
      direction=diagonal=null;
      settle();
      return;
    }
    if (selected) {
      selected=null;
      focus?.(null);
    }
    facing=bearing(hero,to);
    if (distance(follower,hero)===1) petFacing=bearing(follower,hero);
    motion={to,start:now,ms};
    requestDraw();
  }
  function tick(now) {
    frame=0;
    if (!visible()) {
      releaseStick();
      held.clear();
      quick=shift=false;
      previousPress=direction=diagonal=target=motion=null;
      path=[];
      moved=autoAction=false;
      return;
    }
    if ((motion || stick) && modal()) interrupt();
    const active=!!motion;
    if (motion && now-motion.start>=motion.ms) {
      follower=hero;
      hero=motion.to;
      lastDir=bearing(follower,hero);
      syncPosition();
      moved=true;
      const nextStart=Math.max(now-motion.ms/2,motion.start+motion.ms);
      motion=null;
      step?.(hero.x,hero.y);
      if (disposed) return;
      startStep(nextStart);
    }
    if (active || warning || !lastDraw || now-lastDraw>=65 || reduced.matches) paint(now);
    if (motion || warning || !reduced.matches) requestDraw();
  }
  function travel(pos) {
    const route=grid.route(motion?.to ?? hero,pos,pos.id==null ? 0 : 1);
    if (!route) return fail(pos);
    stop();
    warning=null;
    target=pos;
    path=route;
    autoAction=pos.id!=null;
    startStep(win.performance.now());
    return true;
  }
  function go(id) {
    if (!hero || disposed) return false;
    const obj=grid.find(id);
    if (!obj) {
      stop();
      blocked?.(id);
      return false;
    }
    // A journal's travel button can be a full screen below the canvas.
    // Starting the camera before smooth scrolling finishes would cancel
    // the walk as an off-screen keyboard action.
    const r=canvas.getBoundingClientRect();
    if (r.top<0 || r.bottom>win.innerHeight)
      canvas.scrollIntoView({block:"center",behavior:"instant"});
    return travel(obj);
  }
  function action() {
    if (!hero || disposed) return false;
    stop();
    autoAction=true;
    if (!motion) {
      target=grid.find(selected);
      return settle();
    }
    return true;
  }
  function manual(dir,other=null) {
    direction=dir;
    diagonal=other;
    target=null;
    path=[];
    autoAction=false;
    warning=null;
    startStep(win.performance.now());
    requestDraw();
  }
  function press(dir) {
    const now=win.performance.now();
    quick=previousPress?.dir===dir && now-previousPress.time<=doubleTapMs;
    previousPress={dir,time:now};
  }
  function steerKeys() {
    const order=[...held.values()].reverse();
    if (!order.length) {
      direction=diagonal=null;
      quick=false;
      return;
    }
    const dir=order[0];
    manual(dir,order.find(d=>horizontal(d)!==horizontal(dir)));
  }
  function walk(dir) {
    if (!Object.hasOwn(directions,dir) || !visible() || modal()) return;
    releaseStick();
    held.clear();
    press(dir);
    manual(dir);
  }
  function setRun(enabled) { run=!!enabled; requestDraw(); }
  function setTrail(points) {
    trail=points.filter(p=>Number.isInteger(p?.x) && Number.isInteger(p.y));
    requestDraw();
  }
  // Presence is advisory. Never write another explorer into the collision
  // grid or let a moving peer redirect a trip to a different resident.
  function setPeers(points) {
    if (!view || disposed) return;
    const previous=new Map(live);
    live.clear();
    for (const {seat,x,y,look} of points) {
      if (seat===view.me || !Number.isInteger(seat) || seat<1 || seat>512 ||
          !Number.isInteger(x) || !Number.isInteger(y) || !grid.inside(x,y)) continue;
      const id="peer"+seat, last=previous.get(id);
      const facing=last && (last.x!==x || last.y!==y) ? bearing(last,{x,y}) : last?.facing ?? "down";
      live.set(id,{id,kind:"peer",x,y,seed:seat,look,facing});
    }
    canvas.dataset.live=String(live.size);
    if (target?.kind==="peer") {
      const peer=grid.find(target.id);
      if (!peer || distance(peer,target)>0) stop();
    }
    if (hero && !motion && selected?.startsWith("peer")) updateFocus(selected);
    requestDraw();
  }
  function setGoal(id) {
    const next=id ?? null;
    if (goal===next) return;
    goal=next;
    if (hero && !motion) updateFocus();
    requestDraw();
  }
  function show(next) {
    if (disposed) return;
    const reset=!view || next.world!==view.world || next.me!==view.me;
    view=next;
    if (reset) { live.clear(); canvas.dataset.live="0"; }
    grid=indexMap(view,live);
    if (reset || !hero || !grid.free(hero)) {
      stop();
      motion=null;
      moved=false;
      selected=undefined;
      if (reset) { goal=null; facing="down"; warning=lastDir=null; trail=[]; }
      hero=grid.nearestFree(reset || !hero ? view.spawn : hero);
      follower=hero;
      if (!hero) {
        delete canvas.dataset.x;
        delete canvas.dataset.y;
        focus?.(null);
        blocked?.(null);
        return;
      }
      syncPosition();
    } else {
      if (!grid.free(follower)) follower=hero;
      if (motion && !grid.free(motion.to)) motion=null;
      if (target) {
        const dest=target.id==null ? target : grid.find(target.id);
        if (dest) travel(dest);
        else stop();
      }
    }
    if (!motion) updateFocus(selected);
    resize();
  }

  on(canvas,"contextmenu",event=>event.preventDefault());
  on(canvas,"pointerdown",event=>{
    if (event.button!==0 || !event.isPrimary || stick || !visible() || modal()) return;
    suppressClick=true;
    stick={id:event.pointerId,x:event.clientX,y:event.clientY,dx:0,dy:0};
    try { canvas.setPointerCapture?.(event.pointerId); } catch {}
    canvas.focus({preventScroll:true});
  });
  on(canvas,"pointermove",event=>{
    if (stick?.id!==event.pointerId) return;
    if (!visible() || modal() || !(event.buttons&1)) return interrupt();
    const dx=stick.dx=event.clientX-stick.x, dy=stick.dy=event.clientY-stick.y;
    const length=Math.hypot(dx,dy);
    if (length<deadZone) {
      if (stick.dragging) {
        stick.sprinting=false;
        direction=diagonal=null;
        requestDraw();
      }
      return;
    }
    if (!stick.dragging) {
      held.clear();
      previousPress=null;
      quick=false;
      stick.dragging=true;
    }
    stick.sprinting=length>=runZone;
    const x=dx<0 ? "left" : "right", y=dy<0 ? "up" : "down";
    const side=Math.abs(dx)>=Math.abs(dy);
    // Eight sectors. Small fluctuations along an axis do not cause a
    // player following a narrow bridge to veer off it.
    const across=Math.min(Math.abs(dx),Math.abs(dy))>length*0.383;
    manual(side?x:y,across?(side?y:x):null);
  });
  on(canvas,"pointerup",event=>{
    if (stick?.id!==event.pointerId) return;
    const drag=stick.dragging;
    suppressClick=!!drag || Math.hypot(event.clientX-stick.x,event.clientY-stick.y)>=deadZone;
    releaseStick();
    if (drag) stop();
  });
  for (const type of ["pointercancel","lostpointercapture"]) on(canvas,type,event=>{
    if (stick?.id===event.pointerId) interrupt();
  });
  on(canvas,"click",event=>{
    if (suppressClick || !visible() || modal() || event.button!==0) return;
    canvas.focus({preventScroll:true});
    const r=canvas.getBoundingClientRect();
    const wx=ox+((event.clientX-r.left)*canvas.offsetWidth/r.width-canvas.clientLeft)*canvas.width/canvas.clientWidth;
    const wy=oy+((event.clientY-r.top)*canvas.offsetHeight/r.height-canvas.clientTop)*canvas.height/canvas.clientHeight;
    const x=Math.floor(wx/unit), y=Math.floor(wy/unit);
    if (!grid.inside(x,y)) return;
    // A roof can extend above its footprint. Leave an open strip at the
    // top of that tile so a player can still walk behind the building.
    const obj=grid.at(x,y)?.[0] ?? (wy%unit>=12 && wx%unit>=4 && wx%unit<28 ?
      grid.at(x,y+1)?.find(o=>tall.has(o.kind)) : null);
    if (obj) go(obj.id);
    else travel({x,y});
  });
  on(doc,"keydown",event=>{
    const key=event.key.toLowerCase(), dir=keys.get(key);
    if (key==="shift") { shift=true; return; }
    if ((!dir && key!==" " && key!=="e") || event.defaultPrevented || event.isComposing ||
        event.altKey || event.ctrlKey || event.metaKey || !visible() || modal()) return;
    const el=event.target;
    if (el.isContentEditable || el.closest?.('input,select,textarea,[role="textbox"],[role="slider"],[role="combobox"]')) return;
    if (key===" " && el.closest?.('button,summary,a[href],[role="button"]')) return;
    event.preventDefault();
    if (event.repeat) return;
    if (!dir) return void action();
    releaseStick();
    shift=event.shiftKey;
    press(dir);
    held.set(key,dir);
    steerKeys();
  });
  on(doc,"keyup",event=>{
    if (event.key==="Shift") shift=event.shiftKey;
    if (!held.delete(event.key.toLowerCase())) return;
    steerKeys();
  });
  on(win,"blur",interrupt);
  on(doc,"visibilitychange",()=>doc.hidden ? interrupt() : resize());
  on(win,"resize",resize);
  on(reduced,"change",resize);
  const sizes=new win.ResizeObserver(resize);
  const visibility=new win.IntersectionObserver(requestDraw);
  sizes.observe(canvas);
  visibility.observe(canvas);
  function destroy() {
    disposed=true;
    releaseStick();
    listeners.abort();
    sizes.disconnect();
    visibility.disconnect();
    win.cancelAnimationFrame(frame);
    if (addedTabIndex) canvas.removeAttribute("tabindex");
    delete canvas.dataset.x;
    delete canvas.dataset.y;
    delete canvas.dataset.live;
    canvas.style.imageRendering=previousRendering;
  }
  return {show,setGoal,setTrail,setRun,setPeers,go,walk,stop,action,resize,position,destroy};
}
