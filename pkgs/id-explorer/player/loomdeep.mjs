// A live inspector. All rules, PCs, balances and outcomes come from Roc.
const guide = {
  F:"Farm · harvest 5 in spring and summer, 3 in autumn, 1 in winter",
  M:"Mine · add 3 ore", B:"Build · spend 6 ore per floor, then 9 from floor 4. Floor 3 adds worker C",
  G:"Guard · trade 3 ore for up to 4 health", S:"Spore · spend 2 ore to hit for 1 and blank the opposite slot +2",
  P:"Patch · spend 2 ore to restore your plan and block this day's writes",
  C:"Copy · spend 1 ore to plant the next instruction opposite +3",
  J:"Jump · move back 5 cells", H:"Home · return this worker to its start",
  "?":"Branch · skip the next cell with 14 or more food", N:"Wait · move on",
  O:"Ore test · skip the next instruction with at least 9 ore",
  D:"Damage test · skip the next instruction if at full health with intact code",
  V:"Works · spend 10 food and 10 ore at floors 6, 18 and 36 to improve the settlement",
  ".":"Blight · lose 2 health. Run a patch to clear it",
};
function node(tag,cls,text) {
  const el = document.createElement(tag);
  el.className = cls;
  if (text !== undefined) el.textContent = text;
  return el;
}

// A section through both halls. Seasons light the cavern, completed
// works raise banners and each shuttle follows its instruction pointer.
function caverns(state,surface) {
  const el=node("canvas","ld-cave midway-scene");
  const density=surface.isConnected?Math.min(3,Math.ceil(Math.max(1,
    (globalThis.devicePixelRatio||1)*Math.max(1,surface.clientWidth/320)
  ))):1;
  el.width=320*density;
  el.height=57*density;
  el.dataset.logicalWidth="320";
  el.dataset.logicalHeight="57";
  el.setAttribute("aria-hidden","true");
  const ctx=el.getContext("2d");
  if(!ctx) return el;
  ctx.setTransform(density,0,0,density,0,0);
  const rect=(x,y,w,h,c)=>{
    ctx.fillStyle=c;
    ctx.fillRect(x,y,w,h);
  };
  const gold="#ffbe71",mint="#66f0bd",ivory="#ffe4b0",ink="#101528";
  const sky=ctx.createLinearGradient(0,0,0,57);
  sky.addColorStop(0,ink);
  sky.addColorStop(.5,({Spring:"#325978",Summer:"#6d506e",Autumn:"#994753",Winter:"#506088"})[state.season]||"#385874");
  sky.addColorStop(1,"#1a1b36");
  rect(0,0,320,57,sky);
  for(let x=0;x<320;x+=2) {
    const ridge=Math.round(27+8*Math.sin(x/24)+4*Math.sin(x/6)+Math.sin(x/2));
    rect(x,ridge,2,44,"#253454");
    rect(x,0,2,(x*37%7)+1,"#202b46");
    if(x%10===0) rect(x,5+x*43%18,1,1,"#b7cdde");
    rect(x,53-(x*3%5),2,9,"#343755");
  }
  // Waterfalls frame the chasm below the bridge.
  for(let i=0;i<4;i++) {
    const x=127+21*i;
    rect(x,39+i%2*3,5,19,"#214265");
    rect(x,39+i%2*3,1,19,"#366184");
    rect(x+1,56,8,1,"#527898");
  }
  const bridge=x=>Math.round(24+8*Math.sin((x-108)*Math.PI/104));
  for(let x=108;x<=212;x+=2) {
    const y=bridge(x);
    rect(x,y,2,3,"#81516a");
    rect(x,y,2,1,"#efa778");
    rect(x,y-6,2,1,"#ab7b64");
    if(x%8===0) rect(x,y-6,1,7,ivory);
  }
  for(const [hall,flip,tone] of [[state.moss,false,mint],[state.iris,true,gold]]) {
    const block=(x,y,w,h,c)=>rect(flip?320-x-w:x,y,w,h,c);
    block(0,24,115,33,"#273454");
    block(0,24,116,2,tone);
    // Terraced houses, with a pennant per completed project.
    for(let i=0;i<3;i++) {
      const x=42+i*24,y=13+(i%2)*3;
      block(x,y,17,12,flip?"#995768":"#35647c");
      block(x,y+1,17,2,"#5a4870");
      for(let j=0;j<5;j++) block(x+j*2-1,y-j,19-j*4,2,tone);
      block(x+6,y+5,5,6,ink);
      block(x+8,y+6,1,5,ivory);
      for(const k of [2,12]) {
        block(x+k,y+4,3,3,ink);
        block(x+k+1,y+4,1,2,gold);
      }
      if(hall.works>i) {
        block(x+8,y-10,1,7,ivory);
        block(x+9,y-10,6,3,tone);
        block(x+10,y-9,2,1,ink);
      }
    }
    // Scaffold, fire and timbered mine entrances.
    block(12,12,2,12,"#986364");
    block(25,12,2,12,"#986364");
    block(8,12,23,2,ivory);
    block(18,14,2,4,ivory);
    block(16,17,6,5,tone);
    block(17,17,4,3,ivory);
    for(let i=0;i<12;i++) {
      const x=8+i%6*17, y=29+Math.floor(i/6)*13;
      block(x,y,14,10,"#131a2c");
      block(x+3,y-2,8,2,"#131a2c");
      if(i<2+hall.depth) {
        block(x+1,y-1,12,2,"#bd7962");
        block(x+2,y+7,10,2,"#4f6680");
        for(const k of [2,10]) block(x+k,y,1,8,"#77485a");
        block(x+6,y,2,4,tone);
        block(x+5,y+2,4,2,"#fff0be");
        block(x+4,y+6,3,1,"#965b5a");
      }
    }
    block(112,27,3,29,"#47385c");
    for(let j=0;j<8;j++) block(109,28+j*4,6,1,"#957073");
    const pcs=[hall.a,hall.b,hall.c].slice(0,hall.crew);
    for(const [idx,pc] of pcs.entries()) {
      // Reflect movement when the worker runs on the other half of RAM.
      const x=flip ? 204-pc*4 : 112+pc*4;
      const y=bridge(x)-pcs.slice(0,idx).filter(other=>other===pc).length*6;
      rect(x,y-5,4,5,tone);
      rect(x+1,y-5,3,2,ink);
      rect(x+2,y-5,1,1,ivory);
      rect(x,y-6,4,1,"#fff3c2");
      rect(x+1,y-7,2,1,tone);
      rect(x+2,y-1,1,1,ink);
    }
  }
  return el;
}

export function drawLoom(surface,state,player,send) {
  const {moss,iris,day,year,season,mode,auto,wins,app_result:result} = state;
  const side = iris.owner === String(player) ? iris : moss;
  const owned = side.owner === "0" || side.owner === String(player);
  const done = result.outcome !== "in_progress";
  const duel = iris.owner !== "0";
  const root = node("div","ld");
  const line = node("div","ld-top");
  line.append(node("strong","midway-title",mode+" · "+(duel?"Duel":"Solo")),
    node("span","",season+" Y"+year+" · Day "+day));
  root.append(line,caverns(state,surface));
  const readout = node("div","ld-stock");
  for (const [hall,name] of [[moss,"Moss"],[iris,"Iris"]]) {
    const box = node("section",hall===moss?"ld-left":"ld-right");
    const who = hall.owner !== "0" ? "P"+hall.owner : hall===iris ? "CPU" : "You";
    const header = node("div","ld-top");
    header.append(node("b","",name+" · "+who),node("span","",hall.score+" pts"));
    const bar = node("div","ld-health");
    bar.append(node("span","", "▰".repeat(Math.ceil(hall.hp/2))+"▱".repeat(10-Math.ceil(hall.hp/2))));
    box.append(header,bar,node("div","ld-hp",hall.hp+" HP · "+hall.depth+" floors"),
      node("div","ld-food",hall.food+" food · "+hall.ore+" ore"));
    readout.append(box);
  }
  root.append(readout);
  const active = side === moss ? "Moss" : "Iris";
  for (const [hall,other,name] of [[moss,iris,"Moss"],[iris,moss,"Iris"]]) {
    const row = node("div",hall===moss?"ld-left":"ld-right");
    const label = node("div","ld-top");
    label.append(node("b","",name+(hall.ready?" · ready "+hall.ready:"")),
      node("span","ld-plan","Plan "+hall.plan));
    const cells = node("div","ld-strip");
    for (const [i,ch] of [...hall.ram].entries()) {
      const canEdit = hall===side && owned && !done && !auto && !hall.ready;
      const cell = node(canEdit?"button":"span","ld-cell");
      const pc = (h,offset)=>[h.a,h.b,h.c].slice(0,h.crew)
        .map((p,j)=>p===i+offset?"ABC"[j]:"").join("");
      const local = pc(hall,0), remote = pc(other,12);
      cell.append(node("strong","",ch),node("small","",local+remote.toLowerCase() || "·"));
      cell.classList.toggle("ld-pc",Boolean(local || remote));
      cell.classList.toggle("ld-bad",ch!==hall.plan[i]);
      cell.classList.toggle("ld-selected",canEdit && i===side.cursor);
      cell.title = name+" "+i+" · "+guide[ch];
      cell.setAttribute("aria-label",cell.title);
      if (canEdit) cell.onclick = ()=>send("slot "+i);
      cells.append(cell);
    }
    row.append(label,cells);
    root.append(row);
  }
  const projects = ["Cellar at 6 floors","Mill at 18 floors","Pillars at 36 floors","All works complete"];
  const progress = projects[side.works];
  const wake = done ? (result.outcome==="draw"?"Draw":result.outcome+" wins")+" · Reset to play again"
    : auto ? "Running · Stop to edit"
    : moss.ready || iris.ready ? "Waiting for "+(moss.ready?"Iris":"Moss")+" to order a turn"
    : !owned ? "Spectating · "+(day===0 && !duel?"Join to play Iris":"Switch to your seat")
    : side.ram[side.cursor] !== side.plan[side.cursor] ? "Slot "+side.cursor+" locked · Run P with 2 ore to repair"
    : active+" "+side.cursor+" · "+guide[side.plan[side.cursor]];
  root.append(node("div","ld-tip",wake));
  const forecast = mode==="Arena" ? (48-day)+" days to scoring" : wins+" rivals outlasted";
  const harvest = side===moss ? state.harvest : state.iris_harvest;
  root.append(node("div","ld-next",forecast+" · Quake in "+(12-day%12)+" days · Harvest +"+harvest));
  root.append(node("div","ld-next",active+" works "+side.works+"/3 · "+progress+(side.works<3?" · V costs 10 food + 10 ore":"")));
  surface.replaceChildren(root);
}

export function loomGuide() {
  const panel = node("details","ld-manual");
  panel.append(node("summary","","Programming guide & victory conditions"),
    node("p","","Keep Moss alive. Arena ends at day 48 or on collapse. Score 10 per floor, 2 per HP, 1 per food and ore. In a solo expedition each fallen rival is replaced. In a duel the last hall standing wins."),
    node("p","","Workers A and B start at slots 0 and 6. Worker C joins at slot 3 after three floors. Workers move one cell daily and can cross into rival code. Lowercase markers show visitors. Red cells differ from the plan."),
    node("p","","Tap a cell and use Op + or Op − to edit it. Build, Keep and Raid load full plans. Or send 12 instructions, such as FMFMBJMGFMPJ. Damaged slots stay locked. A patch recovers it."),
    node("p","","Works replaces one farm with V in the Build plan. Stock 10 food and 10 ore. A cellar at floor 6 doubles winter farm yield. A mill at 18 gives +1 ore per mine. Pillars at 36 absorb 1 quake damage."),
    node("p","","Every second day each worker eats one food. Missing meals cost 2 HP each. Quakes hit for 2 every 12 days and 5 at year end. Run stops at each new year. Save before you leave."));
  for (const [op,description] of Object.entries(guide)) {
    const item = node("p","");
    item.append(node("b","",op+"  "),document.createTextNode(description));
    panel.append(item);
  }
  return panel;
}
