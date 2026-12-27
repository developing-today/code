// Use the current painted figures as hit areas, including the guest's cursor.
// The only outputs are fixed pad buttons. All rules, hidden cards, turn order,
// and random draws stay in the same Roc update path as physical controls.
function buttons(id,figures,view,x,y) {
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
      const side=/\b([AB]) to play\b/.exec(view)?.[1];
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
      return cursor(gaps,to);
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
      return target("card")?.y>150 && view.includes("X hit")?"x":"";
    case "pinwheel-pier":
      return x>=33 && x<447 && y>=238 && y<271 && view.includes("Flip ready")?"x":"";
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
    default:
      return "";
  }
}

export function wireBoard(canvas,id,viewFn,send) {
  function tap(event) {
    const r=canvas.getBoundingClientRect();
    const scale=Math.min(r.width/480,r.height/288);
    if(!scale || !canvas.midwayFigures?.length) return;
    const x=240+(event.clientX-r.left-r.width/2)/scale;
    const y=144+(event.clientY-r.top-r.height/2)/scale;
    if(x<0 || x>=480 || y<0 || y>=288) return;
    const keys=buttons(id,canvas.midwayFigures,viewFn(),x,y);
    // Paired guests accept movement paths, then validate the active seat
    // again before an operation that could hand control to a new player.
    if(keys.length>1 && !/^[wasd]+$/.test(keys)) {
      send(keys.slice(0,-1));
      send(keys.slice(-1));
    } else if(keys) send(keys);
  }
  canvas.classList.add("selectable");
  canvas.addEventListener("click",tap);
  return ()=>canvas.removeEventListener("click",tap);
}
