import { friendshipPanel, bondPanel, bondGoal } from "./vale-bonds.mjs";
import { plotPanel, plotTown } from "./vale-plots.mjs";
import { validLook, wardrobe, bindWardrobe } from "./vale-look.mjs";
import { mountCircuit } from "./vale-circuit.mjs";
import { createWalk } from "./vale-walk.mjs";
import { land, place, spots } from "./vale-land.mjs";
import { level, nextXP, vitality, stamina, materials, shortfall, costOf, price, recipes, jobs, goods,
  daily, intent, beasts, friends, districts, names, routeCode, runes, canEnter, resource, itemName,
  createVale, projectVale, validateVale, actVale } from "./vale-rules.mjs";

const saveStorage = () => globalThis.idSaveStorage ?? localStorage;
const keys = Object.keys;
const esc = text => String(text).replace(/[&<>"']/g,c=>({"&":"&amp;","<":"&lt;",">":"&gt;",'"':"&quot;","'":"&#39;"}[c]));
const action = (cmd,label,disabled=false,cls="") => '<button class="'+cls+'" data-cmd="'+esc(cmd)+'"'+
  (disabled?" disabled":"")+'>'+esc(label)+'</button>';
const title = id => place(id)?.name ?? "Hall #"+id.slice(4);
const visit = (id,label=title(id)) => '<button data-visit="'+esc(id)+'">'+esc(label)+'</button>';
const row = contents => '<div class="v-row">'+contents+'</div>';
const note = text => '<p>'+esc(text)+'</p>';
const heading = text => '<h3>'+esc(text)+'</h3>';
const tabNames = {journal:"Quests",atlas:"Atlas",bag:"Bag",town:"Town",people:"Players"};
const labels = {wood:"Collect timber",stone:"Quarry slate",herb:"Pick mint",crystal:"Extract prisms",fish:"Catch trout"};
function findItem(v,k) {
  const p=v.player;
  if(k==="spark")return ["slime","boar","wisp"].find(id=>canEnter(v.levels,id)&&!p.spent.includes(id))||"fire";
  if(k==="coin")return "market";
  return spots.find(s=>resource(s)===k && canEnter(v.levels,s)&&!p.spent.includes(s)) || "fire";
}
function target(v,goal,cost,reason) {
  const p=v.player;
  for (const [k,n] of Object.entries(cost)) {
    const need=n-(k==="coin"?p.coin:p.bag[k]);
    if(need<=0)continue;
    const id=p.energy===0?"fire":findItem(v,k);
    return {id,title:reason,detail:id==="fire"?"Sleep to refill energy and refresh resources.":"Find "+need+" more "+itemName(k)+" at "+title(id)+"."};
  }
  return {id:goal,title:reason,detail:"Supplies ready. Visit "+title(goal)+"."};
}
function aim(v,tracking) {
  const {levels:l,player:p}=v;
  if(p.battle)return {id:p.battle.id,title:"Hold your ground",detail:"Read the next move. A brace counters a pounce."};
  if(tracking&&l[tracking]<3) {
    const tier=l[tracking];
    return target(v,tracking,costOf(tracking,tier),districts[tracking][0]+" · tier "+(tier+1));
  }
  for(const id of keys(jobs))if(p.bonds?.[id]&&!p.bonds[id].done)return bondGoal(v,id);
  if(!p.quests.mira)return {id:"mira",title:"The missing fox",detail:"Meet Mira beside the campfire. Tap a person or use the action button."};
  if(p.quests.mira===1)return target(v,"mira",jobs.mira[2],"Repair the fox den");
  if(!p.tamed.includes("fox"))return target(v,"fox",friends.fox[1],"Find Bramble in June Orchard");
  for(const id of ["bridge","workshop","tower","shrine"])if(!l[id])return target(v,id,costOf(id,0),"Build the "+districts[id][0]);
  for(let n=1;n<=4;n++)if(!p.found.includes("waystone"+n))
    return {id:"waystone"+n,title:"The old lantern trail",detail:"Seek stone "+n+" of 4 in "+place("waystone"+n).zone+"."};
  return {id:p.spent.includes("warden")?"fire":"warden",title:"Light the sanctuary",detail:p.found.includes("warden")?
    "Meet the warden in the southern marsh. Bring tea.":"Read the seal and arrange the first three runes."};
}

function questPanel(v) {
  const p=v.player, codes=routeCode(v.world,p);
  let h=friendshipPanel(v)+heading("Village jobs");
  for(const [id,[name,,cost,coin]] of Object.entries(jobs)){
    const stage=p.quests[id];
    h+='<div class="v-line">'+row('<strong>'+esc(name)+'</strong>'+(stage===2?'<b>✓ Done</b>':visit(id,(stage?"Return to ":"Meet ")+names[id])))+
      (stage===1?note(materials(cost)+" → "+coin+" crowns • "+(shortfall(p,cost)?"Need "+shortfall(p,cost):"Ready to deliver")):"")+'</div>';
  }
  const d=daily(v.world,p);
  h+=heading("Pip’s daily order")+note(p.spent.includes("pip")?"Delivered today. Sleep to see the next request.":materials(d.cost)+" for "+d.coin+" crowns.")+visit("pip","Find Pip");
  h+=heading("Waystone journal")+note("Read the orchard, river and summit stones. Use their signs in that order at the sanctuary.");
  h+=row([1,2,3,4].map(i=>{
    const id="waystone"+i;
    return visit(id,i+" · "+(p.found.includes(id)?(codes[i-1]||"Seal"):place(id).zone));
  }).join(""));
  h+=note(p.wins+" victories · "+p.clears+" festivals · "+p.found.filter(x=>x.startsWith("chest")).length+"/4 caches");
  return h;
}
function directory(v) {
  let h='<div id="valeAtlas">';
  for(const zone of new Set(spots.map(k=>place(k).zone))) {
    const group=spots.filter(k=>place(k).zone===zone),gate=place(group[0]).needs;
    h+=heading(zone);
    if(gate&&!v.levels[gate]) h+=row(visit(gate,"Unlock here · "+title(gate)));
    else h+=row(group.map(id=>visit(id,title(id)+(v.player.spent.includes(id)?" · dawn":v.player.found.includes(id)&&id!=="warden"?" ✓":""))).join(""));
  }
  return h+"</div>";
}
function craft(v,id) {
  const [name,cost,tier,desc]=recipes[id],p=v.player;
  const made=p.gear.includes(id),locked=tier>v.levels.workshop;
  return '<div class="v-line">'+row('<strong>'+name+'</strong>'+(made?"Equipped":locked?'Workshop tier '+tier:
    action("make "+id,"Craft",!!shortfall(p,cost))))+note(desc)+(made?"":note(materials(cost)))+"</div>";
}
function backpack(v) {
  const p=v.player;
  let h=heading("Pack · "+p.coin+" crowns")+'<div class="v-grid">';
  for(const id of keys(goods))h+='<div data-item="'+id+'"><span>'+itemName(id)+'</span><strong>'+p.bag[id]+'</strong></div>';
  h+="</div>"+row(["fish","tea","pie"].map(id=>action("use "+id,"Use "+itemName(id),!p.bag[id])).join(""));
  if(p.tamed.length)h+=heading("Companions")+row(p.tamed.map(id=>action("pet "+id,friends[id][0],id===p.pet)).join("")+action("pet none","Stay",!p.pet));
  h+=heading("Camp crafts")+craft(v,"tea")+craft(v,"lure")+heading("Equipment")+note("Visit the workshop for meals and permanent tools.")+
    note(p.gear.map(k=>recipes[k][0]).join(" · ")||"No tools yet.")+visit("workshop","Find workshop");
  return h;
}
function town(v,seat,item,mode,tracking) {
  return plotTown(v)+heading("Rebuild Hearthcross")+note("Every project changes this map for all its residents. Each can rise three tiers.")+
    keys(districts).map(id=>{
      const n=v.levels[id],cost=costOf(id,n);
      return '<div class="v-line">'+row(visit(id,districts[id][0])+'<b>'+n+' / 3</b>')+
        note(districts[id][2])+(n<3?note(materials(cost))+
          row('<button data-track="'+id+'" aria-pressed="'+(tracking===id)+'">'+(tracking===id?"Resume story":"Track project")+'</button>'+
            '<span>'+esc(shortfall(v.player,cost)||"Ready to build")+'</span>'):"")+'</div>';
    }).join("");
}

function people(v,seat,item,mode) {
  const {neighbors:list,player:p}=v;
  let h=heading(mode==="solo"?"Gather your party":"Fellow explorers");
  if(mode==="solo")h+=note((globalThis.idSaveStorage ? "Cached locally and synced privately to Cloudflare on Launchpad. " : "Your solo save caches locally and syncs on Launchpad when signed in. ")+"Host from Realms to start a shared town with up to three friends. Sign in and claim a public hall to join that realm’s town.");
  else if(!list.length)h+=note("A player appears after their first saved action in this town. Ask a friend to meet Mira.");
  else {
    const n=list.find(a=>a.id===seat)??list[0];
    h+='<label>Explorer<select id="vRecipient">'+list.map(a=>'<option value="'+esc(a.id)+'"'+(a===n?" selected":"")+'>Hall #'+esc(a.id)+' · Lv '+esc(a.level)+'</option>').join("")+"</select></label>"+
      note("Last seen at "+title(n.position||"fire")+" · "+n.builds+" projects");
    const items=keys(goods).filter(k=>p.bag[k]);
    if(items.length){
      const k=items.includes(item)?item:items[0];
      h+='<label>Gift one item<select id="vGift">'+items.map(g=>'<option value="'+g+'"'+(g===k?" selected":"")+'>'+itemName(g)+' × '+p.bag[g]+'</option>').join("")+"</select></label>"+
        action("gift "+n.id+" "+k,"Send 1 "+itemName(k)+" to #"+n.id,false,"primary");
    }else h+=note("Gather materials or cook a meal to share.");
    h+=heading("Trade with players")+visit("market","Visit bazaar · "+v.lots.length+" offers");
  }
  if(mode!=="solo"){
    h+=heading("Requests")+note(p.request?"You asked for 1 "+itemName(p.request)+".":"Ask your neighbors for an item. A matching gift closes your request.")+
      row(keys(goods).map(k=>action("request "+k,itemName(k),p.request===k)).join("")+(p.request?action("request none","Withdraw"):""));
    const requests=list.filter(n=>n.request);
    if(requests.length)h+=heading("Neighbors need help")+requests.map(n=>
      row("<strong>#"+n.id+" · "+itemName(n.request)+"</strong>"+
        action("gift "+n.id+" "+n.request,"Give 1",!p.bag[n.request]))).join("");
  }
  return h+heading("Town news")+(v.news.length?v.news.map(note).join(""):note("Your story starts here."));
}

function bazaar(v) {
  const p=v.player;
  let h=heading("Market stalls");
  if(v.levels.market) {
    for(const lot of v.lots)h+=row('<strong>#'+esc(lot.seller)+" · "+esc(itemName(lot.item))+" · "+esc(lot.price)+" cr</strong>"+
      (lot.seller===v.me?action("cancel "+lot.id,"Recover item"):action("take "+lot.id,"Buy",p.coin<lot.price)));
    const items=keys(goods).filter(k=>p.bag[k]);
    if(!v.lots.some(l=>l.seller===v.me)&&items.length)
      h+='<label>List one item<select id="vLot">'+items.map(k=>'<option value="'+k+'">'+itemName(k)+'</option>').join("")+
        '</select></label><label>Price in crowns<input type="number" min="1" max="99" id="vPrice" value="4"></label><button id="vList">Post offer</button>';
    h+=note("The stall holds your item until sold or withdrawn. Each hall can list one item.");
  } else h+=note("Build the bazaar to open player stalls. The village trader is here now.");
  h+=heading("Village trader")+note("Buy and sell one at a time. Prices respond to stock.");
  for(const k of keys(goods)){
    const quote=price(v.stock,v.levels,k);
    h+=row('<strong>'+itemName(k)+" × "+v.stock[k]+"</strong>"+
      action("shop buy "+k,"Buy "+quote.buy,!v.stock[k]||p.coin<quote.buy)+action("shop sell "+k,"Sell "+quote.sell,!p.bag[k]||v.stock[k]>=40));
  }
  return h;
}

function encounter(v,id,code) {
  const p=v.player;
  if(p.battle){
    const b=p.battle,hit=intent(b);
    return heading(beasts[b.id][0]+" · "+b.hp+" HP")+note({
      pounce:"It crouches. Brace to counter and charge the lantern.",
      rest:"It falters. Strike now for extra damage.",
      pulse:"A pulse is building. Brace to soften it or burst to finish."
    }[hit])+row(action("move strike","Strike")+action("move brace","Brace")+action("move burst","Burst "+b.charge+"/3",b.charge<3,"primary"))+
      row(action("use tea","Tea × "+p.bag.tea,!p.bag.tea)+action("use pie","Pie × "+p.bag.pie,!p.bag.pie)+action("move flee","Retreat"));
  }
  if(!id)return "";
  if(id.startsWith("plot"))return plotPanel(v,id);
  if(id.startsWith("peer"))return heading(title(id))+note("Last known location. Send supplies from Players.")+'<button data-tab="people">See players</button>';
  let h=heading(title(id));
  const k=resource(id);
  const need=(cost,cmd,label)=>note(materials(cost))+(shortfall(p,cost)?note("Missing "+shortfall(p,cost)+"."):"")+action(cmd,label,!!shortfall(p,cost),"primary");
  if(!canEnter(v.levels,id))return h+note("Build "+title(place(id).needs)+" first.");
  if(id==="fire")return h+note("Sleep to replenish your energy and refresh trails and daily orders. Other explorers keep their own day.")+action("rest fire","Sleep until dawn",false,"primary");
  if(jobs[id]){
    const [task,detail,cost,coin]=jobs[id],stage=p.quests[id];
    h+=note(stage===2?["The den is safe. Bring mint to Bramble in the orchard.","Fresh orders at dawn. I pay in crowns.","Watch the warden’s stance. A fast brace lights your lantern."][keys(jobs).indexOf(id)]:detail);
    if(!stage)h+=action("talk "+id,"Accept · "+task,false,"primary");
    if(stage===1)h+=need(cost,"talk "+id,"Deliver · "+coin+" crowns");
    if(id==="pip"&&!p.spent.includes("pip")){const task=daily(v.world,p);h+=heading("Daily order")+need(task.cost,"contract pip","Deliver · "+task.coin+" crowns");}
    return h+bondPanel(v,id);
  }
  if(districts[id]){
    const tier=v.levels[id];
    h+=note("Tier "+tier+"/3 · "+districts[id][2]);
    if(tier<3)h+=need(costOf(id,tier),"build "+id,tier?"Upgrade":"Build");
    if(id==="market")h+=bazaar(v);
    if(id==="workshop")h+=heading("At the bench")+keys(recipes).map(r=>craft(v,r)).join("");
    return h;
  }
  if(friends[id])return h+note(friends[id][2])+(p.tamed.includes(id)?action("pet "+id,"Travel together",p.pet===id):need(friends[id][1],"bond "+id,"Share food"));
  if(p.spent.includes(id))return h+note("Returns tomorrow.")+visit("fire","Walk to camp");
  if(beasts[id]){
    if(id==="warden"&&!p.found.includes(id)){
      if(![1,2,3,4].every(n=>p.found.includes("waystone"+n)))return h+note("Four waystones anchor the seal. Find them in your quest journal.");
      return h+note("Choose the first three waystone signs in order. "+(code.join(" · ")||"—"))+
        row(runes.map(r=>'<button data-rune="'+r+'">'+r+'</button>').join("")+'<button data-rune="reset">Clear</button>')+
        (code.length===3?action("unlock "+code.join("-"),"Open seal",false,"primary"):"");
    }
    const food=beasts[id][3];
    return h+note("Read its next move. Bracing a pounce returns damage.")+action("face "+id,"Challenge",false,"primary")+
      (food?heading("A peaceful path")+need(food,"soothe "+id,"Calm creature"):"");
  }
  if(labels[k])return h+action("gather "+id,labels[k]+" · 1 energy",false,"primary");
  if(k==="chest")return h+(p.found.includes(id)?note("Already opened. Light the sanctuary for new treasure."):action("chest "+id,"Open cache",false,"primary"));
  if(k==="waystone")return h+(p.found.includes(id)?note("Sign · "+(routeCode(v.world,p)[+id.at(-1)-1]||"Sanctuary seal")):action("read "+id,"Read inscription",false,"primary"));
  return h;
}

function validView(v,world,capacity) {
  // Validate a projection without requiring other players’ private inventories.
  if(!v || !Number.isInteger(v.me) || v.me<1 || v.me>capacity ||
     !Array.isArray(v.neighbors) || v.neighbors.length>=capacity) return false;
  const players={[v.me]:v.player};
  for(const n of v.neighbors){
    if(!Number.isInteger(n?.id)||n.id<1||n.id>capacity||players[n.id]||
       !Number.isSafeInteger(n.level)||!Number.isSafeInteger(n.builds)||
       (n.position!==""&&!spots.includes(n.position))||
       (n.look!==undefined&&!validLook(n.look))||
       (n.request!=null&&(typeof n.request!=="string"||!Object.hasOwn(goods,n.request)))||
       ![null,"fox","owl"].includes(n.pet))return false;
    players[n.id]=v.player;
  }
  return validateVale({...v,format:1,players},world,capacity);
}

const stat=(label,value,current,max)=>'<div><span>'+esc(label)+'</span><strong>'+esc(value)+'</strong>'+
  (max?'<meter min="0" max="'+max+'" value="'+current+'"></meter>':"")+'</div>';
const pad=(id,symbol)=>'<button type="button" aria-label="Walk '+id+'" data-step="'+id+'">'+symbol+'</button>';

export function enterVale({root,world,mode,party,exit}) {
  const $=s=>root.querySelector(s);
  const events=new AbortController(), {signal}=events;
  const on=(el,name,f)=>el.addEventListener(name,f,{signal});
  const local="id.loomdeep.solo.vale.v1."+world;
  const api="./api?world="+world+"&vale=1";
  const source={solo:"Solo · device",party:"Party · host",cloud:"Shared · realm"}[mode];
  let v, walk, busy=false, tab="journal", selected=null, nearby=null, seat, item, tracking, code=[];
  let timer, saved, solo, version, etag, polling, lap, gone=false, run=false;
  const present=new Map();
  const chat=mode==="party"?'<section hidden id="vChat"><h3 id="vChatTitle">Party chat</h3>'+
    '<p>Only explorers in this party town can see these messages. Leaving the town clears your history here.</p>'+
    '<div id="vChatLog" role="log" aria-live="polite"></div><form id="vChatForm">'+
    '<input id="vChatInput" type="text" maxlength="180" autocomplete="off" aria-label="Party message" placeholder="Talk to your party">'+
    '<button id="vChatSend" type="submit" class="primary">Send</button></form><p id="vChatHint" role="status"></p></section>':"";
  document.body.dataset.vale=mode;
  root.hidden=false;
  delete root.dataset.rev;
  delete root.dataset.wood;
  root.dataset.live="0";
  delete root.dataset.look;
  root.innerHTML='<header class="v-top"><button id="vExit">‹ Realms</button>'+
    '<div class="v-brand"><small>LOOMDEEP • '+world+'</small><h1>Lantern Vale</h1></div>'+
    '<span id="vConnection">Opening…</span></header>'+
    '<div class="v-layout"><div class="v-play"><div class="v-stats"></div>'+
    '<div class="v-scene"><canvas id="valeMap" tabindex="0" aria-label="Vale trails. Walk with arrow keys or WASD. Press E to interact, or choose a destination from the Atlas."></canvas><b id="vLap" hidden></b></div>'+
    '<div class="v-controls"><div class="v-pad">'+pad("left","◀")+pad("up","▲")+pad("down","▼")+pad("right","▶")+
    '</div><button class="primary" id="valeAct">Explore</button></div>'+
    '<div class="v-tools"><button id="vRun" aria-pressed="false">Sprint</button>'+
    '<button data-tab="style">Outfit</button><button id="vSprint">Firefly run</button></div>'+
    '<div class="v-courses"><select id="vCourse" aria-label="Firefly course"><option value="0">Town square</option><option value="1">Apple chase</option><option value="2" disabled>River relay · bridge</option></select><span id="vBest"></span></div>'+
    '<p class="v-hint">Drag to steer · Tap to walk · WASD or arrows · Shift to sprint · E to interact</p>'+
    '<div id="vMessage" role="status"></div><div id="valeObject" hidden></div><div id="valeGoal"></div></div>'+
    '<aside class="v-side"><nav class="v-tabs" aria-label="Field guide">'+keys(tabNames).map(k=>'<button data-tab="'+k+'">'+tabNames[k]+'</button>').join("")+
    '</nav>'+chat+'<div id="vPanel"></div></aside></div>';
  window.scrollTo(0,0);
  const canvas=$("#valeMap"), object=$("#valeObject");
  function tell(message,error=false) {
    $("#vMessage").textContent=message;
    $("#vMessage").classList.toggle("error",error);
  }
  function stop() {
    if(gone)return;
    gone=true;
    clearInterval(timer);
    lap?.cancel();
    events.abort();
    polling?.abort();
    walk?.destroy();
    if(mode==="party")party.closeVale();
    root.hidden=true;
    root.replaceChildren();
    delete document.body.dataset.vale;
    exit();
  }
  on($("#vExit"),"click",stop);
  function lock(value){
    busy=value;
    root.setAttribute("aria-busy",String(value));
    for(const el of root.querySelectorAll("[data-cmd], #vList")) {
      if(value && !el.disabled){el.dataset.wait="1";el.disabled=true;}
      if(!value && el.dataset.wait){delete el.dataset.wait;el.disabled=false;}
    }
  }
  function inspect(){
    const lot=$("#vLot")?.value, price=$("#vPrice")?.value, editing=document.activeElement?.id;
    object.innerHTML=v?encounter(v,selected,code):"";
    if(lot && $("#vLot") && v.player.bag[lot]){
      $("#vLot").value=lot;
      $("#vPrice").value=price;
      if(editing==="vLot"||editing==="vPrice")$("#"+editing).focus({preventScroll:true});
    }
    object.hidden=!object.innerHTML;
    if(busy)lock(true);
  }
  function social(event){
    if(gone||mode!=="party")return;
    if(event.kind==="chat"){
      const entry=document.createElement("p");
      const from=document.createElement("b");
      from.textContent=(event.seat===v?.me?"You":"Hall #"+event.seat)+"  ";
      entry.append(from,document.createTextNode(event.text));
      const log=$("#vChatLog");
      if(log.childElementCount>=60)log.firstElementChild.remove();
      log.append(entry);
      log.scrollTop=log.scrollHeight;
      if(tab!=="people")$('.v-tabs [data-tab="people"]').classList.add("v-unread");
      return;
    }
    if(event.kind==="move")present.set(event.seat,event);
    else if(event.kind==="leave")present.delete(event.seat);
    root.dataset.live=String(present.size);
    walk.setPeers([...present.values()]);
    $("#vChatTitle").textContent="Party chat · "+(1+present.size)+" here";
  }
  if(chat)on($("#vChatForm"),"submit",e=>{
    e.preventDefault();
    const input=$("#vChatInput"),msg=input.value.trim();
    if(!msg)return;
    if(!party.sayVale(msg)){
      $("#vChatHint").textContent="Couldn’t send. Check the connection or try again shortly.";
      return;
    }
    input.value="";
    $("#vChatHint").textContent="";
  });
  function panel(){
    for(const b of root.querySelectorAll(".v-tabs button"))b.setAttribute("aria-pressed",String(b.dataset.tab===tab));
    $('[data-tab="style"]').setAttribute("aria-pressed",String(tab==="style"));
    if(chat){
      $("#vChat").hidden=tab!=="people";
      if(tab==="people"){
        $('.v-tabs [data-tab="people"]').classList.remove("v-unread");
        $("#vChatLog").scrollTop=$("#vChatLog").scrollHeight;
      }
    }
    const panel=$("#vPanel");
    if(panel.dataset.section!==tab)panel.scrollTop=0;
    panel.dataset.section=tab;
    panel.innerHTML=({journal:questPanel,atlas:directory,bag:backpack,town,people,style:wardrobe})[tab](v,seat,item,mode,tracking);
    if(tab==="style")bindWardrobe(panel,v);
    if(busy)lock(true);
  }
  function reveal(el){
    const rect=el.getBoundingClientRect();
    if(rect.top<0||rect.bottom>innerHeight)el.scrollIntoView({block:rect.height>innerHeight?"start":"nearest"});
  }
  function approach(id) {
    if(!v || v.player.battle)return;
    if(id==="fire"&&lap.arrive())return;
    if(lap.active())return;
    if(selected!==id)code=[];
    selected=id;
    inspect();
    reveal(object);
  }
  function blocked(id){
    const gate=place(id)?.needs;
    tell(gate&&!v.levels[gate]?"Build "+title(gate)+" to open the trail.":"That route is blocked. Choose another trail.",true);
  }
  function show(view,message,error=false,pending=false){
    if(gone)return;
    if(!view){
      lock(true);
      $("#vConnection").textContent="Disconnected";
      if(chat){
        present.clear();
        walk?.setPeers([]);
        root.dataset.live="0";
        $("#vChatLog").replaceChildren();
        $("#vChatInput").disabled=$("#vChatSend").disabled=true;
        $("#vChatTitle").textContent="Party disconnected";
      }
      tell(message||"Return to Realms to reconnect.",true);
      return;
    }
    if(!validView(view,world,mode==="party"?4:mode==="solo"?1:512) || (v&&view.me!==v.me)) {
      show(null,"The town or your seat changed. Return to Realms to reconnect.");
      return;
    }
    const first=!v;
    v=view;
    if(tracking&&v.levels[tracking]===3)tracking=null;
    const p=v.player,goal=aim(v,tracking),hp=vitality(p,v.levels),energy=stamina(p,v.levels),next=nextXP(p);
    $("#vConnection").textContent=source+" · Day "+p.day;
    $(".v-stats").innerHTML=stat("Health",p.hp+"/"+hp,p.hp,hp)+stat("Energy",p.energy+"/"+energy,p.energy,energy)+
      stat("Level "+level(p),p.xp+" XP",p.xp,next||p.xp)+stat("Crowns",p.coin);
    $("#valeGoal").innerHTML='<strong>'+esc(goal.title)+'</strong>'+note(goal.detail)+(p.battle?"":visit(goal.id,"Walk to "+title(goal.id)));
    if(p.battle)walk.stop();
    canvas.inert=!!p.battle;
    walk.show(land(v));
    lap.update(v);
    if(mode==="party"){
      const pos=walk.position();
      if(pos)party.moveVale(pos.x,pos.y,p.look??0);
      if(first)walk.setPeers([...present.values()]);
    }
    walk.setGoal(goal.id);
    inspect();
    panel();
    lock(pending);
    if(message)tell(message,error);
    else if(first)tell("Follow the gold marker or choose a trail in the Atlas.");
    root.dataset.look=String(p.look??0);
    root.dataset.wood=String(p.bag.wood);
    root.dataset.rev=String(v.rev);
    if(p.battle)reveal(object);
  }
  function openSolo(){
    saved=saveStorage().getItem(local);
    solo=saved===null?createVale(world):JSON.parse(saved);
    if(!validateVale(solo,world,1))throw Error("Solo save could not be read. It was kept.");
    show(projectVale(solo,1));
  }
  async function cloud(command){
    if(!command&&(busy||polling||document.hidden))return;
    polling?.abort();
    const current=polling=new AbortController();
    const timeout=setTimeout(()=>current.abort(),12000);
    try{
      const res=await fetch(api,{signal:current.signal,cache:"no-store",...(command?
        {method:"POST",headers:{"Content-Type":"application/json"},body:JSON.stringify({version,command})}:
        {headers:etag?{"If-None-Match":etag}:{}})});
      if(gone||polling!==current)return;
      if(res.status===304){$("#vConnection").textContent=source+" · Day "+v.player.day;return;}
      const result=await res.json();
      if(gone||polling!==current)return;
      if(!res.ok) {
        lock(false);
        tell(result.error||"Could not open this town.",true);
        if(res.status===409){etag=null;polling=null;return cloud();}
        if(res.status===403||res.status===401)show(null,result.error);
        return;
      }
      version=result.version;
      etag=res.headers.get("etag");
      show(result.view,result.message);
    }catch{
      if(gone||polling!==current)return;
      etag=null;
      lock(false);
      $("#vConnection").textContent="Reconnecting…";
      tell("Connection lost. Check your supplies after reconnecting before trying again.",true);
    }finally{
      clearTimeout(timeout);
      if(polling===current)polling=null;
    }
  }
  function play(command){
    if(!v||busy||gone)return;
    lock(true);
    try {
      if(mode==="cloud")return void cloud(command);
      if(mode==="party"){
        if(!party.playVale(command))show(null,"The host is unavailable. Rejoin from Realms.");
        return;
      }
      if(saveStorage().getItem(local)!==saved){
        openSolo();
        tell("Another tab changed the town. Review your supplies and try again.",true);
        return;
      }
      const result=actVale(solo,1,command);
      const raw=JSON.stringify(result.state);
      saveStorage().setItem(local,raw);
      saved=raw;
      solo=result.state;
      show(projectVale(solo,1),result.message);
    }catch(e){
      lock(false);
      tell(e.name==="Error"?e.message:"Unable to save. Check available storage and try again.",true);
    }
  }
  try {
    walk=createWalk(canvas,{
      interact:approach,blocked,
      step(x,y){
        lap.step(x,y);
        if(mode==="party"&&v)party.moveVale(x,y,v.player.look??0);
      },
      focus(id){
        nearby=id;
        $("#valeAct").textContent=id?"Explore · "+title(id):"Look around";
        if(selected&&id!==selected){selected=null;code=[];inspect();}
      }
    });
    lap=mountCircuit(root,world,walk,tell);
    on(root,"click",event=>{
      const b=event.target.closest("button");
      if(!v||!b||b.disabled)return;
      const {visit:id,tab:key,cmd,rune}=b.dataset;
      if(b.id==="vRun"){
        run=!run;
        b.setAttribute("aria-pressed",String(run));
        walk.setRun(run);
      }else if(b.id==="vSprint"){
        selected=null;
        inspect();
        reveal(canvas);
        lap.toggleRace();
      }else if(key){
        tab=key;
        panel();
        if(window.innerWidth<880)$(".v-side").scrollIntoView({block:"start"});
      }else if(b.dataset.track){
        tracking=tracking===b.dataset.track?null:b.dataset.track;
        show(v,tracking?"Following "+title(tracking)+".":"Story guidance resumed.",false,busy);
        reveal($("#valeGoal"));
      }else if(cmd)play(cmd);
      else if(b.id==="vList")play("offer "+$("#vLot").value+" "+$("#vPrice").value);
      else if(rune){
        if(rune==="reset"||code.length===3)code=[];
        if(rune!=="reset")code.push(rune);
        inspect();
      }else if(id||b.id==="valeAct"){
        if(v.player.battle)return reveal(object);
        lap.cancel();
        if(id)walk.go(id);
        else if(nearby)walk.action();
        else tell("Move alongside a person, resource or building. Or pick a place from the Atlas.");
      }
    });
    on(root,"change",e=>{
      if(e.target.id==="vRecipient")seat=Number(e.target.value);
      else if(e.target.id==="vGift")item=e.target.value;
      else return;
      panel();
    });
    for(const b of root.querySelectorAll("[data-step]")){
      on(b,"contextmenu",e=>e.preventDefault());
      on(b,"pointerdown",e=>{
        if(e.button!==0||!v||v.player.battle)return;
        e.preventDefault();
        try{b.setPointerCapture?.(e.pointerId);}catch{}
        walk.walk(b.dataset.step);
      });
      for(const type of ["pointerup","pointercancel","lostpointercapture"])on(b,type,()=>walk.stop());
    }
    if(mode==="solo")openSolo();
    else if(mode==="party"){
      if(!party.openVale(show,social))show(null,"Unable to open this town. Rejoin the expedition.");
    }else{
      cloud();
      timer=setInterval(()=>cloud(),6000);
      on(document,"visibilitychange",()=>cloud());
    }
  }catch{
    show(null,"Unable to open the map or read the save. Your existing progress was kept.");
  }
}
