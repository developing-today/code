// Friendship is personal. Only the completed adventure title enters town news.
// A choice selects a trail. Only new, successful harvests advance its clues.
import {place} from "./vale-land.mjs";

const stories = {
  mira: {
    name:"Mira", title:"A bell in the grass", gift:"herb",
    question:"Hear that little bell? I lost it the day I found Bramble. Every night since, it’s been moving.",
    paths:[
      {say:"I’ll follow the pawprints.", answer:"Soft steps then. Look for scratches on the fallen cedar.",
       sites:["wood2","herb2"], clues:["A red thread trails into the wild thyme.","A kit has carried the bell home."]},
      {say:"I’ll listen across the pond.", answer:"Sound carries over water. Try a line in the orchard pond.",
       sites:["fish1","wood3"], clues:["The line quivers at a chime from the old apple tree.","Two kits take turns ringing the bell."]},
    ],
    reveal:"So that’s who’s been ringing for breakfast! I could use the bell on my rounds, or let the kits keep it.",
    endings:[
      {say:"Carry it on your rounds.", item:"herb", answer:"I rang it at dawn. Bramble came running with a sprig of mint."},
      {say:"Leave it for the kits.", item:"lure", answer:"One chime for breakfast, two for play. I’ve learned to weave that sound into a charm."},
    ],
    thanks:"Mint! If I tuck this in my boots, Bramble can find me in the rain.",
    ask:"How’s Bramble?",
    now:p=>p.pet==="fox" ? "See that high tail? Bramble wants you to follow. Check the next mint patch together." :
      p.tamed.includes("fox") ? "Sleeping on my second-best scarf. Pick Bramble in your bag when you need a nose for mint." :
      "Still shy. Offer a sprig of mint up in June Orchard. Sit down first so you look smaller.",
    tip:"A charm is enough to calm a dew slime. A boar wants a trout with it. I learned that one the muddy way."
  },
  pip: {
    name:"Pip", title:"The empty stool", gift:"wood",
    question:"My sister’s ferry is due tonight. I promised her our old camping supper. Was it the broth or the smoke she liked?",
    paths:[
      {say:"Let’s try a clear broth.", answer:"Good. Pull some mint by the timber yard. The youngest leaves will do.",
       sites:["herb1","fish1"], clues:["A fish scale glints on a leaf. Try the orchard pond.","The trout tastes just like summer rain."]},
      {say:"I remember woodsmoke.", answer:"Fetch a split log from the timber yard. Give it a sniff.",
       sites:["wood1","wood2"], clues:["Too sharp. Try the fallen cedar in June Orchard.","A curl of cedar bark smells of toasted apples."]},
    ],
    reveal:"She’s here! She says her favorite part was the company. We’ve got one stewpot and a whole crew to feed.",
    endings:[
      {say:"Pack lunches for the ferry.", item:"fish", answer:"A trout in each parcel. Yours will be waiting by the fire."},
      {say:"Keep the kitchen open late.", item:"pie", answer:"The crew brought flour. Now the night shift smells like pie."},
    ],
    thanks:"Dry timber! You’ve just saved the last batch of pies.",
    ask:"Who’s hungry tonight?",
    now:(p,l)=>p.spent.includes("pip") ? "Everyone’s eaten. Even the ferryman took seconds. Come see me after you sleep." :
      l.inn ? "Three shifts at the inn, and each thinks the others ate their share. I could use a delivery today." :
      "The bridge crew’s eating on upturned crates. Once we build the inn we’ll all have a place to sit.",
    tip:"Fish and mint make a river pie at the workshop. Save one for the warden. A single pie fills you right up."
  },
  orin: {
    name:"Orin", title:"The second sky", gift:"stone",
    question:"I counted nine stars above the river and ten below. Where would you look for the extra one?",
    paths:[
      {say:"Under the water.", answer:"Take a line to the falls pool across Glasswater bridge. Watch the ripples.",
       sites:["fish2","crystal1"], clues:["One star stays still. A light shines from the glass vein.","A shard of the old beacon shines below the falls."]},
      {say:"In the ice on the heights.", answer:"Light the star beacon first. A frost vein on the heights catches the rising sun.",
       sites:["crystal3","fish3"], clues:["A thread of light leads to the thaw pool.","The thaw pool mirrors a lost beacon stone."]},
    ],
    reveal:"A piece of the first beacon, still lit after all these winters. Shall we set it in the road or keep it high?",
    endings:[
      {say:"Mark the path home.", item:"stone", answer:"Each traveler adds a pebble. I’ll save you a piece of slate."},
      {say:"Give the sky its star.", item:"crystal", answer:"Ten above and ten below. I’ve saved a few splinters for you."},
    ],
    thanks:"Flat slate, perfect for a star chart. I’ll scratch in your name.",
    ask:"What can you see?",
    now:(p,l)=>p.clears ? "Another ring of light around the moon. The signs have shifted since the festival. Read the stones anew." :
      l.shrine ? "Smoke above the sanctuary. Read all four stones, then fit the first three signs to the seal in order." :
      "A spark where the marsh used to be dark. Gather three prisms, an ember and two timber for the moon shrine.",
    tip:"The warden sends a pulse first, then pounces twice. Brace those leaps to charge your lantern."
  }
};
const labels={herb:"mint", lure:"charm", fish:"trout", pie:"pie", stone:"slate", crystal:"prism", wood:"timber"};
const ids=Object.keys(stories);
const record=x=>x!==null && typeof x==="object" && !Array.isArray(x);
const day=(n,p)=>Number.isSafeInteger(n) && n>=0 && n<=p.day;
const start=path=>({path,step:0,end:0,done:false,gifts:0,given:0,ask:0,asked:0});

export function bondOK(p) {
  if(!Object.hasOwn(p,"bonds"))return true;
  if(!record(p.bonds))return false;
  return Object.entries(p.bonds).every(([id,b])=>Object.hasOwn(stories,id) && record(b) &&
    Object.keys(b).length===8 && [1,2].includes(b.path) && [0,1,2].includes(b.step) &&
    [0,3,4].includes(b.end) && (!b.end||b.step===2) && typeof b.done==="boolean" && (!b.done||!!b.end) &&
    [0,1,2].includes(b.gifts) && day(b.given,p) && !!b.gifts===!!b.given && b.gifts<=b.given &&
    [0,5,6].includes(b.ask) && day(b.asked,p) && !!b.ask===!!b.asked && (!b.ask||b.done));
}

function hearts(p,id) {
  const b=p.bonds?.[id];
  // The original village job counts too. Two gifts offer a second route to five.
  return Math.min(5, Number(p.quests[id]===2)+(b?1+Number(b.step===2)+Number(b.done)+b.gifts:0));
}

function nextSite(b) { return b.step<2; }
function route(id,b) { return stories[id].paths[b.path-1]; }
function benefit(index,item) {
  return labels[item]+(index===0?" each dawn":" on days 3, 6, 9…");
}
function perk(p,id) {
  const {endings}=stories[id], n=p.bonds[id].end-3;
  const text=i=>benefit(i,endings[i].item);
  return text(n)+(hearts(p,id)===5?" and "+text(1-n):" · 5 hearts unlock both");
}

// Called once inside a successful rest. Skip full stacks so sleeping stays possible.
export function bondDawn(p) {
  const received=[];
  for(const id of ids) {
    const b=p.bonds?.[id];
    if(!b?.done)continue;
    stories[id].endings.forEach(({item},i)=>{
      if(b.end!==i+3 && hearts(p,id)<5)return;
      if((i===0||p.day%3===0) && p.bag[item]<9999) {
        p.bag[item]++;
        received.push(labels[item]);
      }
    });
  }
  return received.length?" Friends left "+received.join(", ")+".":"";
}

export function bondGather(p,site) {
  let note="";
  for(const id of ids) {
    const b=p.bonds?.[id];
    if(!b || !nextSite(b))continue;
    const path=route(id,b);
    if(path.sites[b.step]!==site)continue;
    note+=" "+path.clues[b.step++];
    if(b.step===2)note+=" Return to "+stories[id].name+".";
  }
  return note;
}

export function bondAction({p,op,id,arg,ls,visit,pay,news,require}) {
  require(Object.hasOwn(stories,id),"Choose Mira, Pip or Orin.");
  const t=stories[id], b=p.bonds?.[id];
  visit(id);
  if(op==="reply" && !b) {
    require(arg==="1"||arg==="2","Choose how to begin the trail.");
    p.bonds??={};
    p.bonds[id]=start(Number(arg));
    return t.name+" · "+t.paths[Number(arg)-1].answer;
  }
  require(b,"Talk about a personal story first.");
  if(op==="bring") {
    require(arg===t.gift,"That isn’t a favorite gift.");
    require(b.given!==p.day,"One gift per friend each day.");
    require(b.gifts<2 && hearts(p,id)<5,"You’ve given enough gifts.");
    pay({[t.gift]:1});
    b.gifts++;
    b.given=p.day;
    return t.name+" · "+t.thanks;
  }
  if(op==="reply" && b.done) {
    require(arg==="5"||arg==="6","This story already has an ending.");
    require(b.asked!==p.day,"Catch up again after sleeping.");
    b.ask=Number(arg);
    b.asked=p.day;
    return t.name+" · "+(b.ask===5?t.now(p,ls):t.tip);
  }
  require(b.step===2,"Follow both clues in order before returning.");
  if(op==="reply") {
    require(!b.end && (arg==="3"||arg==="4"),"Choose an ending once.");
    b.end=Number(arg);
    return t.name+" · "+t.endings[b.end-3].answer;
  }
  require(op==="errand" && b.end && !b.done,"Finish your conversation first.");
  b.done=true;
  p.coin+=5;
  p.xp+=6;
  news("completed "+t.title+" with "+t.name+".");
  return t.title+" · +5 crowns, +6 XP. "+t.name+" will send "+perk(p,id)+".";
}

export function bondGoal(v,id) {
  const p=v.player, t=stories[id], b=p.bonds?.[id];
  if(!Object.hasOwn(stories,id)||b?.done)return null;
  if(!b||!nextSite(b))return {id,title:t.title,detail:b?"Take your findings back to "+t.name+".":"Choose a trail with "+t.name+"."};
  const site=route(id,b).sites[b.step], {name,needs}=place(site);
  if(needs&&!v.levels[needs])return {id:needs,title:t.title,detail:"Build "+place(needs).name+" to reach "+name+"."};
  if(!p.energy||p.spent.includes(site))return {id:"fire",title:t.title,detail:"Sleep by the fire, then gather at "+name+"."};
  return {id:site,title:t.title,detail:"Clue "+(b.step+1)+" of 2 · Gather at "+name+" in "+place(site).zone+"."};
}

// Only static story copy, map names and bounded progress counters appear in markup.
const escape=s=>String(s).replaceAll("&","&amp;").replaceAll("<","&lt;").replaceAll(">","&gt;").replaceAll('"',"&quot;");
const note=text=>"<p>"+escape(text)+"</p>";
const row=html=>'<div class="v-row">'+html+'</div>';
const cmd=(action,text,disabled=false)=>'<button data-cmd="'+escape(action)+'"'+(disabled?" disabled":"")+'>'+escape(text)+'</button>';
const walk=id=>'<button data-visit="'+escape(id)+'">Walk to '+escape(place(id).name)+'</button>';
function status(p,id) {
  const h=hearts(p,id);
  return '<b aria-label="'+h+' of 5 hearts">♥ '+h+'/5</b>';
}
function trail(v,id) {
  const goal=bondGoal(v,id);
  return note(goal.detail)+(goal.id===id?"":walk(goal.id));
}
export function bondPanel(v,id) {
  if(!Object.hasOwn(stories,id))return "";
  const t=stories[id], p=v.player, b=p.bonds?.[id];
  const reply=(n,line)=>cmd("reply "+id+" "+n,line);
  let h='<div class="v-line">'+row("<strong>"+escape(t.title)+"</strong>"+status(p,id));
  if(!b)return h+note(t.question)+row(t.paths.map((path,i)=>reply(i+1,path.say)).join(""))+"</div>";
  const path=route(id,b);
  if(nextSite(b)) {
    h+=note(b.step?path.clues[0]:path.answer)+trail(v,id);
  }else if(!b.end) {
    h+=note(path.clues[1]+" "+t.reveal);
    for(const [i,end] of t.endings.entries())h+=row(reply(i+3,end.say))+note("Unlock "+benefit(i,end.item)+".");
  }else {
    const ending=t.endings[b.end-3];
    h+=note(ending.answer);
    if(!b.done)h+=row(cmd("errand "+id,"Finish story · 5 crowns + 6 XP"));
    else {
      h+=note("Friendship gift · "+perk(p,id)+".");
      if(b.asked===p.day)h+=note(b.ask===5?t.now(p,v.levels):t.tip);
      else h+=row(reply(5,t.ask)+reply(6,"Any advice?"));
    }
  }
  if(b.given===p.day)h+=note(t.thanks);
  else if(b.gifts<2 && hearts(p,id)<5)
    h+=row(cmd("bring "+id+" "+t.gift,"Give 1 "+labels[t.gift]+" · +1 heart",!p.bag[t.gift]));
  return h+"</div>";
}

export function friendshipPanel(v) {
  let h="<h3>Friendships</h3>"+note("Choose a story and follow its clues in order. A favorite gift once a day and a village job build trust.");
  for(const id of ids) {
    const t=stories[id], p=v.player, b=p.bonds?.[id];
    h+='<div class="v-line">'+row("<strong>"+t.name+"</strong>"+status(p,id)+walk(id));
    h+=b?.done ? note(t.title+" ✓ · "+perk(p,id)) : trail(v,id);
    h+="</div>";
  }
  return h;
}
