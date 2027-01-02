// Use the current painted figures as hit areas, including the guest's cursor.
// The only outputs are fixed pad buttons. All rules, hidden cards, turn order,
// and random draws stay in the same Roc update path as physical controls.
function buttons(id,figures,view,x,y) {
  const viewText=typeof view==="string"?view:"";
  const list=kind=>figures.filter(item=>item.kind===kind);
  const hit=f=>Math.abs(x-f.x)<f.w/2 && Math.abs(y-f.y)<f.h/2;
  const target=kind=>list(kind).find(hit);
  const move=(n,back,next)=>(n<0?back:next).repeat(Math.abs(n));
  function cursor(items,to,columns=items.length,action="x") {
    const from=items.findIndex(f=>f.selected);
    if(from<0 || to<0 || to>=items.length || items.length>24) return "";
    return move(to%columns-from%columns,"a","d")+
      move(Math.floor(to/columns)-Math.floor(from/columns),"w","s")+action;
  }
  switch(id) {
    case "domino-docks":
    case "ice-crown":
    case "quarry-four":
    case "compass-flip":
    case "citadel-race":
      // Roc enumerates legal choices, including captures. Only the marked
      // destination is known to be valid without advancing the guest.
      return target("tile")?.selected?"x":"";
    case "harbor-auction":
    case "euchre-table":
      // Other ranks may be illegal or the A/D keys may be choosing trump.
      // Don't uncover a shared hand or submit a different player's action.
      return list("card").some(p=>p.selected && p.y>170 && p.value!=="??" && hit(p))?"x":"";
    case "lantern-lanes":
      return target("actor")?.value==="ball"?"x":"";
    case "burrow-bell":
    case "rune-caverns":
    case "volt-vault":
    case "comet-rally": {
      const hero=list("actor").find(f=>f.value==="@");
      if (!hero) return "";
      const [sx,sy]={
        "burrow-bell":[38,29], "rune-caverns":[35,30],
        "volt-vault":[26,40], "comet-rally":[45+hero.y*.134,32]
      }[id];
      const dx=Math.round((x-hero.x)/sx), dy=Math.round((y-hero.y)/sy);
      if (dx===0 && Math.abs(dy)===1) return dy<0?"w":"s";
      if (dy===0 && Math.abs(dx)===1) return dx<0?"a":"d";
      return "";
    }
    case "morris-mill": {
      const stones=list("stone");
      return cursor(stones,stones.findIndex(hit),3);
    }
    case "crown-crossing": {
      const stones=list("stone"), from=stones.find(f=>f.selected), to=stones.find(hit);
      const side=/\b([AB]) to play\b/.exec(viewText)?.[1];
      if(!side || !from || !to) return "";
      if(to.value===side) return cursor(stones,stones.indexOf(to),4,"");
      if(from.value!==side || to.y-from.y!==(side==="A"?-64:64)) return "";
      if(to.value===".") return to.x===from.x?"x":"";
      if(to.value!==(side==="A"?"B":"A")) return "";
      return to.x===from.x-66?"z":to.x===from.x+66?"f":"";
    }
    case "pebble-sow": {
      const cup=target("cup");
      if(!cup || !(cup.value>0)) return "";
      const row=list("cup").filter(f=>f.y===cup.y);
      return row.length===3?cursor(row,row.indexOf(cup)):"";
    }
    case "lantern-boxes": {
      // The guest's seek command skips previously lit edges. Leave gaps at
      // the endpoints so tapping a shared post never lights the wrong edge.
      const gaps=list("edge").filter(f=>f.value!=="A" && f.value!=="B");
      const to=gaps.findIndex(f=>hit(f) && (f.w>f.h?
        Math.abs(x-f.x)<f.w/2-14:Math.abs(y-f.y)<f.h/2-14));
      const from=gaps.findIndex(f=>f.selected);
      if(from<0 || to<0 || gaps.length>40) return "";
      let delta=to-from;
      if(Math.abs(delta)>gaps.length/2) delta+=delta>0?-gaps.length:gaps.length;
      return move(delta,"a","d")+"x";
    }
    case "pairs-parlor": {
      const cards=list("card");
      return cursor(cards,cards.findIndex(f=>hit(f)&&f.value!=="--"),4);
    }
    case "orchard-eights":
    case "crest-tricks": {
      if(id==="orchard-eights") {
        if(target("suit")?.x===416) return "w";
        if(target("card")?.value==="##") return "z";
      }
      const hand=list("card").filter(f=>f.y>150);
      return cursor(hand,hand.findIndex(hit));
    }
    case "pyramid-sun": {
      const cards=list("card"), card=cards.find(hit);
      if(!card || card.value==="--") return "";
      if(card===cards[10]) return "z";
      if(card===cards[11]) return "w";
      return cursor(cards.slice(0,10),cards.indexOf(card));
    }
    case "shutter-nine": {
      const shutters=list("shutter");
      return cursor(shutters,shutters.findIndex(f=>hit(f)&&f.value!=="closed"));
    }
    case "pig-picnic": {
      if(target("die")) return "x";
      const basket=target("score");
      return basket?.x===240 && Number(basket.value)>0?"z":"";
    }
    case "summit-dice":
      return ["a","d"][list("die").findIndex(hit)]||"";
    case "fleet-five":
    case "gilded-draw": {
      const holds=list("hold"), poker=id==="gilded-draw";
      const face=target(poker?"card":"die");
      const i=holds.findIndex(f=>hit(f)||face?.x===f.x);
      return cursor(holds,i,5,poker?"z":"x");
    }
    case "twin-banco":
      return ["a","d"][list("stake").findIndex(hit)]||"";
    case "moon-wheel": {
      const wheel=target("wheel");
      return wheel && Math.hypot(x-wheel.x,y-wheel.y)<wheel.w/2?"x":"";
    }
    case "velvet-twenty-one":
      // Never start a new wager by tapping a previous hand.
      return target("card")?.y>150 && viewText.includes("X hit")?"x":"";
    case "pinwheel-pier":
      return x>=33 && x<447 && y>=238 && y<271 && viewText.includes("Flip ready")?"x":"";
    case "crank-castle": {
      const hero=target("actor")?.value;
      return hero==="amber"?"x":hero==="blue"?"m":"";
    }
    case "glimmer-otter":
    case "paper-comet":
    case "rain-diver":
    case "honey-run": {
      // Queue one visible grid step only. A multi-step route could cross
      // a moving obstacle between the tap and the next simulation tick.
      const [name,sx,sy]={
        "glimmer-otter":["otter",28,26], "paper-comet":["comet",36,32],
        "rain-diver":["diver",38,30], "honey-run":["bee",36,37]
      }[id];
      const actor=list("actor").find(f=>f.value===name);
      if(!actor) return "";
      const ax=actor.x, ay=name==="bee"?32+37*Math.round((actor.y-32)/37):actor.y;
      const dx=Math.round((x-ax)/sx), dy=Math.round((y-ay)/sy);
      if(name==="comet") return dx!==1?"":dy===-1?"w":dy===1?"d":dy===2?"s":"";
      if(!dy && Math.abs(dx)===1) return dx<0?"a":"d";
      if(dx) return "";
      if(name==="diver") return dy===1?"w":dy===2?"s":"";
      return dy===-1?"w":dy===1?"s":"";
    }
    case "twelve-bridges": {
      const bridges=list("bridge");
      const clicked=bridges.find(hit);
      if(!clicked) return "";
      if(clicked.selected) return "x";
      const mover=/\b([AB]) to cross\b/.exec(viewText)?.[1];
      if(!mover) return "";
      const rival=mover==="A"?"B":"A";
      const islands=list("island");
      const fromIdx=islands.findIndex(f=>f.value===mover);
      const rivalIdx=islands.findIndex(f=>f.value===rival);
      if(fromIdx<0 || rivalIdx<0) return "";
      const ends=e=>{
        if(e<6) { const r=Math.floor(e/2), k=e%2; return [r*3+k, r*3+k+1]; }
        const n=e-6, r=Math.floor(n/3), k=n%3; return [r*3+k, (r+1)*3+k];
      };
      const wild=viewText.includes("cross any bridge");
      const colorName=/cross a (red|gold|teal) bridge/.exec(viewText)?.[1];
      const want=wild?null:{red:"r",gold:"g",teal:"t"}[colorName]||null;
      const parsed=bridges.map(b=>{
        const [es,ch]=String(b.value).split(":");
        return {b,e:Number(es),ch};
      }).filter(({e})=>{
        const [u,v]=ends(e);
        return (u===fromIdx && v!==rivalIdx) || (v===fromIdx && u!==rivalIdx);
      }).sort((x,y)=>x.e-y.e);
      const matching=want?parsed.filter(p=>p.ch===want):parsed;
      const legal=matching.length?matching:parsed;
      const cur=legal.findIndex(p=>p.b.selected);
      const dst=legal.findIndex(p=>p.b===clicked);
      if(cur<0 || dst<0) return "";
      const len=legal.length;
      const fwd=(dst-cur+len)%len;
      const back=(cur-dst+len)%len;
      return (fwd<=back?"d".repeat(fwd):"a".repeat(back))+"x";
    }
    case "vault-dice":
    case "poker-dice": {
      const dice=list("die");
      const to=dice.findIndex(hit);
      if(to<0) return "";
      if(dice[to].value==="-") return "x";
      return cursor(dice,to,5,"z");
    }
    case "mirror-market": {
      const stalls=list("stall");
      return cursor(stalls,stalls.findIndex(hit),stalls.length,"x");
    }
    default: {
      const cells=list("cell");
      const from=cells.find(f=>f.selected);
      const to=cells.find(hit);
      if(!from || !to) return "";
      const [fc,fr]=String(from.value).split(",").map(Number);
      const [tc,tr]=String(to.value).split(",").map(Number);
      if(![fc,fr,tc,tr].every(Number.isInteger)) return "";
      const dx=tc-fc, dy=tr-fr;
      if(Math.abs(dx)+Math.abs(dy)>40) return "";
      return move(dx,"a","d")+move(dy,"w","s")+"x";
    }
  }
}

// Touch gestures on the tap surface (#26280). motion.mjs is the animation
// layer — it defines no input thresholds — so the gesture thresholds live
// here, in logical board units (the 480x288 space taps already resolve in):
// a press that stays within TAP_MAX_TRAVEL is a tap, or a long-press once
// it has been held LONG_PRESS_MS; a press that travels at least
// SWIPE_MIN_TRAVEL with a dominant axis is a four-direction swipe. A swipe
// dispatches the direction key a keyboard player would press, and a tap or
// long-press resolves through the same hit logic as a pointer click, so
// touch and pointer dispatch identical actions for the same board point.
export const TAP_MAX_TRAVEL = 12;
export const SWIPE_MIN_TRAVEL = 24;
export const LONG_PRESS_MS = 500;

export function classifyGesture(start, end, durationMs) {
  const dx = end.x - start.x, dy = end.y - start.y;
  const travel = Math.hypot(dx, dy);
  if (travel < TAP_MAX_TRAVEL) {
    return durationMs >= LONG_PRESS_MS ? { type: "long-press" } : { type: "tap" };
  }
  if (travel < SWIPE_MIN_TRAVEL) return null;
  if (Math.abs(dx) === Math.abs(dy)) return null;
  return Math.abs(dx) > Math.abs(dy)
    ? { type: "swipe", direction: dx > 0 ? "right" : "left", key: dx > 0 ? "d" : "a" }
    : { type: "swipe", direction: dy > 0 ? "down" : "up", key: dy > 0 ? "s" : "w" };
}

export function wireBoard(canvas,id,viewFn,send) {
  function point(event) {
    const r=canvas.getBoundingClientRect();
    if(!r || !Number.isFinite(r.left) || !Number.isFinite(r.top) ||
       !Number.isFinite(r.width) || !Number.isFinite(r.height) ||
       r.width<=0 || r.height<=0 ||
       !Number.isFinite(event.clientX) || !Number.isFinite(event.clientY)) return null;
    const scale=Math.min(r.width/480,r.height/288);
    if(!Number.isFinite(scale) || scale<=0) return null;
    const x=240+(event.clientX-r.left-r.width/2)/scale;
    const y=144+(event.clientY-r.top-r.height/2)/scale;
    return x<0 || x>=480 || y<0 || y>=288 ? null : {x,y};
  }
  function tap(event) {
    if(!canvas.midwayFigures?.length) return;
    const at=point(event);
    if(!at) return;
    const keys=buttons(id,canvas.midwayFigures,viewFn(),at.x,at.y);
    // Paired guests accept movement paths, then validate the active seat
    // again before an operation that could hand control to a new player.
    if(keys.length>1 && !/^[wasd]+$/.test(keys)) {
      send(keys.slice(0,-1));
      send(keys.slice(-1));
    } else if(keys) send(keys);
  }
  // Touch and pen presses go through the gesture path; the click that a
  // touch press synthesises afterwards must not dispatch a second time.
  let press=null, suppressClickUntil=0;
  const win=canvas.ownerDocument?.defaultView ?? (typeof window!=="undefined" ? window : null);
  function pressStart(event) {
    if(event.pointerType==="mouse" || press) return;
    const at=point(event);
    if(!at) { press=null; return; }
    press={at,time:performance.now(),pointerId:event.pointerId};
    try { canvas.setPointerCapture?.(event.pointerId); } catch {}
  }
  function pressEnd(event) {
    if(event.pointerType==="mouse" || !press) return;
    if(press.pointerId!==undefined && event.pointerId!==undefined && event.pointerId!==press.pointerId) return;
    const start=press;
    press=null;
    const at=point(event);
    if(!at) return;
    const gesture=classifyGesture(start.at,at,performance.now()-start.time);
    suppressClickUntil=performance.now()+500;
    if(!gesture) return;
    if(gesture.type==="swipe") send(gesture.key);
    else tap(event);
  }
  function pressCancel(event) {
    if(!press) return;
    if(!event || event.type==="blur" ||
       press.pointerId===undefined || event.pointerId===undefined || event.pointerId===press.pointerId) {
      press=null;
    }
  }
  function click(event) {
    if(performance.now()<suppressClickUntil) return;
    tap(event);
  }
  canvas.classList.add("selectable");
  canvas.addEventListener("click",click);
  canvas.addEventListener("pointerdown",pressStart);
  canvas.addEventListener("pointerup",pressEnd);
  canvas.addEventListener("pointercancel",pressCancel);
  canvas.addEventListener("lostpointercapture",pressCancel);
  win?.addEventListener?.("pointerup",pressEnd);
  win?.addEventListener?.("pointercancel",pressCancel);
  win?.addEventListener?.("blur",pressCancel);
  return ()=>{
    press=null;
    canvas.removeEventListener("click",click);
    canvas.removeEventListener("pointerdown",pressStart);
    canvas.removeEventListener("pointerup",pressEnd);
    canvas.removeEventListener("pointercancel",pressCancel);
    canvas.removeEventListener("lostpointercapture",pressCancel);
    win?.removeEventListener?.("pointerup",pressEnd);
    win?.removeEventListener?.("pointercancel",pressCancel);
    win?.removeEventListener?.("blur",pressCancel);
  };
}
