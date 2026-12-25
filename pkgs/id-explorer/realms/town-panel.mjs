// The town rules quote all costs and decide each transaction. This view
// can navigate or request a purchase, but never edits the record it shows.
import { building, portrait } from "./town-art.mjs";

const people = [
  { name:"Nella", job:"Mason", tint:"#8be1bd", tasks:[
    ["The crooked road", "Mind the third cobble by the lift. It wobbles like a loose tooth. Two flat sides and a little patience will set it right.",
      "Why that cobble?", "Every cart hits it. I can tell who's coming home from the rattle. I'll miss that part.",
      "The carts roll so quietly now!"],
    ["A light at the bend", "Walk home on a misty night and the road just vanishes. I'll mount copper lamps on low stone posts.",
      "Why low posts?", "Fog catches lantern light at eye level. Keep your feet lit and your eyes free for the stars.",
      "There’s a trail of little suns all the way home."],
    ["Shelves that hold", "Give me a storehouse to work in. A few slabs along the wall will keep your ore off the damp floor.",
      "What will fit?", "The storehouse adds six spaces to your pack at each level. I’ll number the shelves to match.",
      "I even put your name on a shelf."],
    ["A map in mosaic", "The little ones want a map of the hollow. Let's set crystals into stone wherever the stars showed through the roof.",
      "Which star is yours?", "The green one beside the crooked stair. From underneath, it looks exactly like a chisel.",
      "The children have found a new constellation."]
  ]},
  { name:"Bram", job:"Smith", tint:"#ffb17b", tasks:[
    ["The singing hinge", "Eeek! Hear that? The lift gate sings every time it opens. I can fit a copper sleeve around the pin.",
      "Is it safe?", "Strong as a mountain. Just terribly off key. The last thing we need is a duet with the bell.",
      "Listen to that beautiful silence."],
    ["A voice for the bell", "A copper clapper with a crystal core. If I get the balance right, even the miners below will hear it.",
      "How deep?", "Far as the old vault, I reckon. Bring a heart back from there and we can put up a bell tower.",
      "That note shook the soot right out of my chimney!"],
    ["Bellows for the forge", "When we have a smithy, I can rivet copper plates onto the bellows. No more pumping by hand.",
      "Why a smithy?", "It keeps your pulse supply up. Bring home three materials or a heart to put the forge to work.",
      "The forge breathes like a sleeping bear."],
    ["Clockwork canary", "Got a copper bird here with a hole where its song should be. A crystal reed ought to fix that.",
      "Does it fly?", "Not yet. I made the wings out of soup spoons. It can swim like a champion, though.",
      "Hear that trill? Our canary has a voice."]
  ]},
  { name:"Ivo", job:"Herbalist", tint:"#dfc0ff", tasks:[
    ["Tea for the night shift", "An empty kettle and a line of cold hands. One good batch of glowcap tea will see the night crew through.",
      "Does it glow?", "Only for a minute. We drink with the lights out, and everyone looks like a tiny moon.",
      "The whole night shift sends their thanks."],
    ["Violet thread", "I promised Nella a spool of purple thread. Crystal dust catches the glowcap dye and holds the color.",
      "What is she sewing?", "A patch for her coat. She tears the elbow on the same rough doorway every winter.",
      "The thread shimmers even in the shade."],
    ["A bed of lanterns", "Give me a garden and fresh caps. I'll shelter the seedlings beneath the broadest leaves.",
      "What grows there?", "Travel herbs. Each garden level adds twenty energy to your next descent.",
      "The first little leaves just opened."],
    ["A miner’s remedy", "One more batch of tonic before the lift leaves. I'll use a crystal lens to check the glowcaps.",
      "What does tonic do?", "It restores two health and thirty-five energy. Keep some handy for the last stretch.",
      "The medicine cupboard is full again."]
  ]}
];

// Returning residents recall the result of their first round of requests.
// The standing labels are narrative, with no separate reputation to save.
const bond = done => done < 4 ? "Neighbor" : done < 12 ? "Friend" : "Old friend";
const repeat = [
  ["That first cobble is holding firm. Can you bring enough flat stones to pave the next stretch?",
    "The lamps were such a hit I promised a pair for the upper bend. I'll need more stone and copper.",
    "Those shelves are filling fast. A few more slabs and we'll be stacking right to the rafters.",
    "A little one brought me a sketch of the night sky. We should add it to the mosaic."],
  ["We've a cart outside that sings like the old gate. Got any copper for a new sleeve?",
    "Let's tune a smaller bell to match the first. Copper on the outside, crystal within.",
    "Time to patch the bellows. Hear that whistle? Same note as the old lift.",
    "My canary needs a friend. I've sketched a wee crystalline finch."],
  ["The night crew brought their own cups this time. Shall we brew another round?",
    "Nella's asked for enough violet thread to embroider the stars on her coat.",
    "Our seedlings are big enough for their own beds. A handful of caps will coax them along.",
    "The tonic shelf is getting low again. Can you help me restock it?"]
];
function townNews(t,i) {
  if (i === 0) {
    if (t.bell >= 5) return "I felt the whole square hum with that last peal. These stones will remember you.";
    if (t.store) return "Our storehouse lets you carry "+(12+t.store*6)+" materials. Coins and hearts fit in your pockets.";
    return "Two stone and a copper make a storehouse. The first six spaces in your new pack are worth the wait.";
  }
  if (i === 1) {
    if (t.bell) return "The bell tower brings in "+Math.min(t.bell,5)+" "+plural("coins",Math.min(t.bell,5))+" when you bring back three materials or a heart. Hear that ring?";
    if (t.smith) return "The forge is hot. Save a pulse for those vents and it'll clear a safe path through.";
    return "I'm working under the stars tonight. Build a smithy and I'll have pulses waiting after a good haul.";
  }
  if (t.inn) return "The inn is full of stories about layer "+fmt(t.layer)+". I keep the kettle on in case someone brings back a new one.";
  if (t.clinic) return "The clinic is ready. You can head down with "+(5+t.clinic)+" health now.";
  return "We've got tea, but no clinic yet. A bed and clean linen would do wonders for our crew.";
}

const buildings = {
  store:["Storehouse", n => "Carry " + (12 + 6*n) + " materials per trip."],
  garden:["Garden", n => "Start with " + (100 + 20*n) + " energy."],
  clinic:["Clinic", n => "Start with " + (5 + n) + " health."],
  smith:["Smithy", n => "+" + n + " " + plural("pulses",n) + " per qualifying haul."],
  inn:["Inn", n => "+" + (2*n) + " coins per qualifying haul."],
  bell:["Bell tower", n => n > 5 ? "Gain a new prestige rank. The haul bonus stays at 5 coins."
    : "+" + n + " " + plural("coins",n) + " per qualifying haul. Rank 5 opens prestige."]
};
const items = {
  stone:["Stone","Stone","Dig straight down at the entrance. Good for roads and buildings."],
  copper:["Copper","Copper","Keep digging below the first stones for copper."],
  cap:["Glowcap","Glowcaps","Look near the first gallery just below the entrance."],
  crystal:["Crystal","Crystals","From depth 7, search the side walls for crystal pockets."],
  heart:["Heart","Hearts","Reach the vault at the bottom to open another layer. Save hearts for the bell."],
  coins:["Coin","Coins","Trade ore, help residents or find treasure in the mine."],
  pulses:["Pulse","Pulses","Excavate nearby rock and clear vents safely."],
  flares:["Flare","Flares","Light the cave and stun creatures for 8 seconds."],
  tonics:["Tonic","Tonics","Restore 2 health and 35 energy."],
  drill:["Drill","Drills","Dig through rock faster."],
  boots:["Jet boots","Jet boots","Use less energy while hovering."]
};
const gear = {pulse:"pulses",flare:"flares",heal:"tonics"};
const plural = (key,n) => items[key][n === 1 ? 0 : 1].toLowerCase();
const fmt = n => n.toLocaleString();

// Twelve-pixel inventory sprites, with separate shade, base, highlight
// and glint colors. Keep the shapes distinct without relying on hue.
const sprites = {
  stone:["#525568","#868ca0","#bbc3d2","#f5f8ff",
    "...33333..","..3444332.",".33322232.",".332222221","3322222111","222111111.","..111111.."],
  copper:["#833f33","#c46137","#f49c56","#ffe3a0",
    "....33....","...3432.3.","..33212331",".321..3211",".12.3321..","..13322.3.","..23211331","..111..11."],
  cap:["#255b68","#29b4a5","#67f1d4","#fff8cc",
    "...3333...","..343332..",".33334332.","3323332332","2114411112","...44.....","...34.....","..3443...."],
  crystal:["#53459d","#8564e6","#cc9cff","#fff0ff",
    "....4.....","...343....","..33432...","..34232.3.",".332232321",".32223231.","..2123211.","..112211..","...1111..."],
  heart:["#a13254","#e05371","#ff8e93","#fffbd7",
    ".333..333.","3443333332","3433323322","3333433222",".33243221.","..322221..","...2221...","....11...."],
  coins:["#9a5a29","#e69332","#ffd663","#fffac7",
    "...3333...","..344332..",".34222232.",".43233221.",".33233221.",".33222221.","..332221..","...1111..."],
  pulses:["#38649a","#51a4ca","#91f5f9","#ffffff",
    "....33....","..2.43.2..",".23.43.32.","....44....","2344444432",".1..44..1.",".23.43.32.","..2.43.2..","....22...."],
  flares:["#a2393d","#ec6431","#ffc74a","#fffcbd",
    ".......3..",".....234.3","......443.","....31322.","...142....","..1321....",".1321.....",".121......"],
  tonics:["#863b62","#dd4771","#ff94ac","#ffe3cb",
    "...3333...","...1221...","...4..3...","..4....3..",".43333332.",".44224222.",".42244421.",".22224221.","..111111.."],
  drill:["#526580","#8697a9","#fcc459","#fff6c4",
    ".......442",".....2422.","....4221..","...3321...","..3432....",".13321....","..11......",".21......."],
  boots:["#486680","#7fa8c2","#f5b04c","#ffe7b5",
    ".42...42..",".22...22..",".132..132.",".2222.2222",".1111.1111","..3....3..","..4....4..","..3......."]
};

function el(tag, cls, text) {
  const node = document.createElement(tag);
  if (cls) node.className = cls;
  if (text != null) node.textContent = text;
  return node;
}
function art(key,level) {
  const tile = el("canvas","bh-art");
  tile.width = tile.height = 64;
  tile.setAttribute("aria-hidden","true");
  const ctx = tile.getContext("2d");
  if (typeof key === "number") portrait(ctx,key,0,true);
  else building(ctx,key,level);
  return tile;
}
function icon(key) {
  const sprite = sprites[key];
  const tile = el("canvas","bh-icon");
  tile.width = tile.height = 12;
  tile.setAttribute("aria-hidden","true");
  const ctx = tile.getContext("2d");
  const y = Math.floor((12 - (sprite.length - 4))/2);
  sprite.slice(4).forEach((row,i) => {
    for (let x = 0; x < row.length; x++) if (row[x] !== ".") {
      ctx.fillStyle = sprite[Number(row[x])-1];
      ctx.fillRect(1+x,y+i,1,1);
    }
  });
  return tile;
}
const entries = quote => Object.entries(quote).filter(([,n]) => n > 0);
const summary = quote => entries(quote).map(([k,n]) => fmt(n) + " " + plural(k,n)).join(" and ");

function amount(key,count) {
  const chip = el("span","bh-chip");
  chip.append(icon(key),el("span",null,fmt(count)+" "+plural(key,count)));
  return chip;
}
function quote(t,values,kind) {
  const row = el("div","bh-line");
  row.append(el("span","bh-label",kind));
  for (const [key,n] of entries(values)) {
    const chip = amount(key,n);
    if (kind !== "Earn" && t[key] < n) {
      chip.classList.add("bh-short");
      chip.append(el("span",null,"· need "+fmt(n-t[key])+" more"));
    }
    row.append(chip);
  }
  return row;
}
function title(text,sub) {
  const box = el("div","bh-text");
  box.append(el("h3",null,text));
  if (sub) box.append(el("p",null,sub));
  return box;
}
function card(image,name,sub) {
  const box = el("section","bh-card");
  const heading = el("div","bh-line");
  heading.append(image,title(name,sub));
  box.append(heading);
  return box;
}
function info(text) {
  return el("p","bh-info",text);
}
function button(label,handler,enabled=true) {
  const b = el("button",enabled ? "bh-cta" : "bh-locked",label);
  b.type = "button";
  b.disabled = !enabled;
  b.onclick = handler;
  return b;
}

export function showPanel(root,t,tab,index,send,close) {
  const panel = el("div","bh-panel");
  const grid = () => el("div","bh-grid");
  const go = (label,target,at=-1) => {
    const b = button(label,() => send(null,target,at));
    b.className = "bh-go";
    b.dataset.go = target;
    b.dataset.index = at;
    return b;
  };
  const order = (cmd,label,ready,feedback) => {
    const b = button(label,() => send(cmd,tab,index,feedback),ready);
    b.dataset.order = cmd;
    return b;
  };
  const wallet = () => {
    const line = el("div","bh-line");
    for (const key of ["stone","copper","cap","crystal","heart","coins"]) line.append(amount(key,t[key]));
    return line;
  };
  const foot = (...buttons) => {
    const bar = el("div","bh-line bh-foot");
    bar.append(...buttons);
    panel.append(bar);
  };
  const trade = () => go("Trade materials","bag");
  const gearShop = () => go("Workshop","workshop");
  const requests = () => go("All requests","quests");
  const lotLink = name => {
    const occupied = t.lots.indexOf(name);
    const slot = occupied < 0 ? t.lots.indexOf("") : occupied;
    return go((occupied < 0 ? "Build " : "Visit ") + buildings[name][0].toLowerCase(), "build",slot);
  };
  const missing = q => q.need && !t[q.need];
  const gate = (q,box) => {
    if (missing(q)) {
      box.append(info("This job also needs a " + buildings[q.need][0].toLowerCase() + "."),
        lotLink(q.need));
    }
  };

  if (tab === "quests") {
    const ready = t.quests.filter(q=>q.ready).length;
    panel.append(title(fmt(t.questCount)+(t.questCount === 1 ? " request filled" : " requests filled"),ready
      ? ready + (ready === 1 ? " neighbor is" : " neighbors are") + " waiting for a delivery."
      : "Gather supplies in the mine. Giving them to a neighbor spends them."),wallet());
    for (const [i,q] of t.quests.entries()) {
      const npc = people[i];
      const box = card(art(i),npc.tasks[q.phase][0],npc.name+" · "+npc.job);
      box.append(quote(t,q.cost,"Give"),quote(t,q.reward,"Earn"));
      gate(q,box);
      box.append(go((q.ready ? "Deliver to " : "Talk to ")+npc.name,"resident",i));
      panel.append(box);
    }
  } else if (tab === "resident") {
    const q = t.quests[index];
    const npc = people[index];
    const [name,line,question,answer,thanks] = npc.tasks[q.phase];
    const box = card(art(index),npc.name+" · "+npc.job,
      q.done ? bond(q.done)+" · "+fmt(q.done)+(q.done === 1 ? " delivery" : " deliveries") : "First meeting");
    box.style.setProperty("--bh-tint",npc.tint);
    const reply = el("p","bh-speech",q.done < 4 ? line : repeat[index][q.phase]);
    const questions = el("div","bh-questions");
    const ask = (label,text) => {
      const details = el("details");
      details.append(el("summary",null,label),el("p",null,text));
      questions.append(details);
    };
    ask(question,answer);
    ask("How’s the hollow?",townNews(t,index));
    ask("Where should I look?",entries(q.cost).map(([key])=>items[key][2]).join(" "));
    if (q.done) ask("How did the last delivery go?",npc.tasks[(q.phase+3)%4][4]);
    box.append(el("h3","bh-quest",name),reply,questions,quote(t,q.cost,"Give"),quote(t,q.reward,"Earn"));
    gate(q,box);
    box.append(order("quest "+index,"Make delivery",q.ready,npc.name+" · "+thanks+" You received "+summary(q.reward)+"."));
    panel.append(box);
    foot(requests(),trade());
  } else if (tab === "build") {
    const occupied = t.lots[index];
    const keys = occupied ? [occupied] : Object.keys(buildings).filter(k=>!t[k]);
    const group = occupied ? el("div","bh-list") : grid();
    panel.append(wallet(),info(occupied
      ? "Upgrades replace the current bonus. A qualifying haul brings back at least three materials or a heart."
      : "Pick a building. You can move it later. Haul bonuses apply when you bring back three materials or a heart."));
    for (const key of keys) {
      const [label,effect] = buildings[key];
      const price = t.prices[key], rank = t[key], next = rank+1;
      const box = card(art(key,Math.min(3,Math.max(1,rank))),label,
        rank ? "Rank "+fmt(rank)+" · "+effect(rank) : effect(next));
      if (price.max) box.append(el("strong","bh-complete","Fully upgraded"));
      else {
        if (rank) box.append(info("Next rank · "+effect(next)));
        box.append(quote(t,price.cost,"Cost"),
          order("build "+index+" "+key,(rank ? "Upgrade " : "Build ")+label.toLowerCase(),price.ready,
            label+" · Rank "+fmt(next)+". "+effect(next)));
      }
      group.append(box);
    }
    panel.append(group);
    if (occupied) {
      const move = el("details","bh-move");
      move.append(el("summary",null,"Move this building"));
      move.append(info("Move for free. Occupied lots swap places. All upgrades stay intact."));
      for (const [i,key] of t.lots.entries()) {
        if (i === index) continue;
        const label = "Lot " + (i+1) + " · " + (key ? "Swap with "+buildings[key][0] : "Empty");
        const link = button(label,()=>send("move "+index+" "+i,"build",i,"Moved to lot "+(i+1)+"."));
        link.dataset.move = i;
        move.append(link);
      }
      panel.append(move);
    }
    foot(trade(),requests());
  } else if (tab === "workshop") {
    const tools = grid(), kit = grid();
    panel.append(wallet(),title("Permanent gear"),tools,title("Single-use supplies"),kit);
    for (const key of ["drill","boots","pulse","flare","heal"]) {
      const price = t.prices[key], id = gear[key] || key;
      const [label,,effect] = items[id];
      const rank = t[id], consumable = !!gear[key];
      const box = card(icon(id),label,consumable ? fmt(rank)+" in stock" : "Rank "+rank+" of 3");
      box.append(info(effect));
      if (price.max) box.append(el("strong","bh-complete",consumable ? "Stock full" : "Fully upgraded"));
      else box.append(quote(t,price.cost,"Cost"),
        order("buy "+key,(consumable ? "Make " : "Upgrade ")+label.toLowerCase(),price.ready,
          label+" · "+(consumable ? fmt(rank+1)+" in stock." : "Rank "+(rank+1)+". "+effect)));
      (consumable ? kit : tools).append(box);
    }
    foot(trade(),lotLink("smith"));
  } else if (tab === "bag") {
    const materials = grid();
    panel.append(title("Town stores · "+fmt(t.coins)+" coins",
      "Town storage is separate from the "+(12+t.store*6)+" spaces in your pack. Sell one item at a time."),materials);
    for (const key of ["stone","copper","cap","crystal","heart"]) {
      const value = t.sell[key];
      const box = card(icon(key),items[key][0]+" × "+fmt(t[key]),items[key][2]);
      const waiting = t.quests.flatMap((q,i)=>q.cost[key] ? [people[i].name] : []);
      if (waiting.length) box.append(info("Wanted by "+waiting.join(" and ")));
      if (value) box.append(order("sell "+key,"Sell 1 for "+value+" "+plural("coins",value),t[key] > 0,
        "Sold one "+plural(key,1)+" for "+value+" "+plural("coins",value)+"."));
      materials.append(box);
    }
    panel.append(title("Packed for the next descent"));
    for (const key of Object.values(gear)) {
      const row = el("div","bh-line");
      row.append(amount(key,t[key]),info(items[key][2]));
      panel.append(row);
    }
    foot(gearShop(),requests(),lotLink("store"));
  }
  const back = button("Back to town",() => close());
  back.className = "bh-go";
  panel.append(back);
  root.replaceChildren(panel);
}
