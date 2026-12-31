import { readJson, retryAfter, watchReads } from "../community/refresh.mjs";
import { dockNumber, lastDock } from "./address.mjs";
import { accountDialog, signOut } from "./account.mjs";
import { drawScene } from "./scene.mjs";

const $=id=>document.getElementById(id);
const el=(tag,text,cls)=>{
  const node=document.createElement(tag);
  if (text!=null) node.textContent=text;
  if (cls) node.className=cls;
  return node;
};
function button(label,id,click,disabled=false,cls) {
  const b=el("button",label,cls);
  b.id=id;
  b.disabled=disabled;
  b.onclick=click;
  return b;
}
function choose(label,id,values,index=0) {
  const field=el("label",label);
  const select=el("select");
  select.id=id;
  values.forEach((v,i)=>select.add(new Option(v,i,false,i===index)));
  field.append(select);
  return field;
}
const choice=id=>Number($(id).value);
const message=text=>$("status").textContent=text;
const panel=title=>{
  const box=el("section",null,"panel");
  box.append(el("h2",title));
  return box;
};
const note=text=>el("p",text,"muted");
const group=(...children)=>{
  const box=el("div",null,"offer");
  box.append(...children);
  return box;
};
const decor=["Stargazer","Orchard","Observatory","Festival"];

export function setupDock(pets,goods) {
  const params=new URLSearchParams(location.search);
  const online=document.body.hasAttribute("data-haven-online");
  let dock=dockNumber(params.get("dock")) || 1;
  let tag=null, view=null;
  let frame=null, visiting, busy=false, seq=0, lastUse=Date.now(), refreshAt=0;
  const harbor=$("community");
  const url=()=>"/try/haven/?dock="+dock;
  function links() {
    $("dock-title").textContent="Dock "+dock;
    $("number").value=dock;
    $("puzzle").href="../signal/?dock="+dock;
    $("planner").href="../crew/?dock="+dock;
    $("chat").href="/try/player/?app=irc&room=haven-"+dock;
    $("forum").href="/try/player/?app=forums&room=haven-"+dock;
    $("chat").hidden=$("forum").hidden=$("refresh").hidden=$("invite").hidden=!online;
  }
  for(let n=1;n<=lastDock;n++) $("number").add(new Option("Dock "+n,n));
  $("number").onchange=()=>{
    dock=choice("number");
    // A change of dock stays at this cabinet. Copied public invitations stay ordinary links.
    history.replaceState(null,"",url()+(params.get("cabinet")==="1"?"&cabinet=1":"")+"#dock");
    links();
    tag=null;
    view=null;
    frame=null;
    visiting=null;
    harbor.replaceChildren();
    $("logout").hidden=true;
    message("");
    open();
  };
  $("close").onclick=()=>$("modal").close();
  $("logout").onclick=()=>signOut().catch(err=>message(err.message));
  $("invite").onclick=async()=>{
    const link=new URL(url(),location.origin).href;
    try { await navigator.clipboard.writeText(link); message("Public dock link copied."); }
    catch { message("Share this public link · "+link); }
  };
  function open() {
    if (!online) {
      const a=el("a","Open this dock on public Launchpad ↗");
      a.href="https://id-launchpad.developing-today.workers.dev"+url();
      a.rel="noopener noreferrer";
      a.target="_blank";
      harbor.replaceChildren(note("Trading with other residents takes place on public Launchpad."),a);
      return;
    }
    request();
  }
  function showTab() {
    const social=location.hash==="#dock" || (!location.hash && params.has("dock"));
    $("dock").hidden=!social;
    $("fly").hidden=social;
    for (const id of ["social","solo"]) {
      if ((id==="social")===social) $(id).setAttribute("aria-current","page");
      else $(id).removeAttribute("aria-current");
    }
    if (social) open();
  }
  let fetching=false, updates, readError;
  function recovered() {
    if (readError && $("status").textContent===readError) message("");
    readError=undefined;
  }
  async function request(action,readSignal) {
    const passive = !!readSignal;
    if (busy || (passive && fetching)) return;
    if (!passive) updates?.defer();
    const ticket=++seq;
    fetching=true;
    if (!passive) lastUse=Date.now();
    if (action) {
      busy=true;
      $("number").disabled=true;
      harbor.inert=true;
      message("Updating the dock…");
    } else if (!passive) message("Checking the dock…");
    try {
      const hints=view && frame ? {"X-Haven-View":view} : {};
      const res=await fetch("./api?dock="+dock,action?{
        method:"POST",headers:{...hints,"content-type":"application/json"},
        body:JSON.stringify({...action,version:frame.version,
          ...(action.op==="gather" && frame.me?.seatRevision ? {seatRevision:frame.me.seatRevision} : {}),
        }),
      }:{signal:readSignal,headers:tag && frame ? {...hints,"If-None-Match":tag} : hints});
      if (ticket!==seq || readSignal?.aborted) return;
      if (!action && res.status===304 && tag && frame) {
        refreshAt=Date.now();
        recovered();
        if (!passive) message("");
        return;
      }
      let data=await readJson(res);
      if (ticket!==seq || readSignal?.aborted) return;
      if (!res.ok) {
        if (passive) throw Object.assign(new Error(data.error || "The dock is unavailable."),{retryAfterMs:retryAfter(res)});
        if (action && (res.status===409 || res.status===401 || res.status===403)) {
          busy=false;
          await request();
        }
        message(data.error || "Try again.");
        return;
      }
      const nextView=res.headers.get("X-Haven-View");
      const reused=Object.hasOwn(data,"reuse");
      if (reused) {
        if (!frame || !view || data.reuse!==view || nextView!==view ||
            data.signedIn!==frame.signedIn || data.me?.id!==frame.me?.id ||
            !Number.isSafeInteger(data.version) || data.version<frame.version) {
          // Force a complete GET on refresh. Never replay a mutation.
          tag=view=null;
          message("The dock changed. Refresh to load the complete view.");
          return;
        }
        data={...frame,version:data.version,signedIn:data.signedIn,me:data.me};
      }
      view=nextView;
      tag=res.headers.get("ETag");
      refreshAt=Date.now();
      const changed=!frame || (!reused && frame.version!==data.version) || frame.me?.id!==data.me?.id ||
        frame.me?.seatRevision!==data.me?.seatRevision ||
        frame.signedIn!==data.signedIn || frame.me?.energy!==data.me?.energy ||
        frame.members.some((p,i)=>p.recent!==data.members[i]?.recent);
      frame=data;
      recovered();
      if (changed || !passive) render();
      if (!passive) message(action ? "Dock updated." : "");
    } catch (error) {
      if (passive) throw error;
      if (ticket===seq) message("Can’t reach the dock. Refresh to check the latest changes.");
    } finally {
      if (action) { busy=false; harbor.inert=false; $("number").disabled=false; }
      if (ticket===seq) fetching=false;
    }
  }
  $("refresh").onclick=()=>request();
  function render() {
    const {me,members,lit,progress,need,capacity,signedIn,events}=frame;
    const current=members.find(p=>p.id===visiting) || members.find(p=>p.id===me?.id) || members[0];
    const away=current && current.id!==me?.id;
    const prior=document.activeElement?.id;
    const existing=new Map(Array.from(harbor.querySelectorAll("select"),s=>[s.id,s.value]));
    const left=el("div"), right=el("div");
    const layout=el("div",null,"layout");
    layout.append(left,right);
    $("logout").hidden=!signedIn;
    const scene=el("div",null,"scene");
    scene.setAttribute("aria-hidden","true");
    drawScene(scene,{port:(dock-1)%3,pet:current?.pet ?? 0,tier:Math.min(3,Math.floor((current?.stars??0)/2)),
      visitors:Math.max(0,members.filter(p=>p.recent).length-1),decor:current?.decor??0});
    const room=el("figure");
    const caption=el("figcaption");
    caption.append(el("strong",current?current.name:"Unclaimed cabin"),
      el("span",current?decor[current.decor]+" · "+pets[current.pet]:"First berth open"));
    room.append(scene,caption);
    left.append(room);
    if (!me) {
      const join=panel(signedIn?"Choose your companion":"Move into the neighborhood");
      join.append(note("Join to visit neighbors, swap supplies and build the beacon. Your assigned name, companion, decor, contributions and interactions are public."));
      if (signedIn) {
        join.append(group(choose("Companion","pet",pets),button("Join dock","join",()=>request({op:"join",pet:choice("pet")}),false,"hot")));
        if (members.length>=capacity) {
          // A full dock may reclaim a thirty-day inactive berth on join.
          join.append(note("Full dock. You can check for an inactive berth or switch docks."));
        }
      } else join.append(button("Sign in to join","login-dock",accountDialog,false,"hot"));
      join.append(note("Each dock has 64 berths. A full dock can reassign a berth after 30 days without an action."));
      left.append(join);
    }
    if (me) {
      if (away) {
        const visit=panel("Visiting "+current.name);
        visit.append(note("A gift moves one unit from your inventory to your neighbor."),
          group(button("Wave","wave",()=>request({op:"wave",to:current.id})),
            choose("Gift","gift-good",goods),
            button("Send gift","gift",()=>request({op:"gift",good:choice("gift-good"),to:current.id})),
            button("Go home","home",()=>{visiting=me.id;render();})));
        left.append(visit);
      } else {
        const home=panel("Your cabin · "+me.stars+" stars");
        home.append(note("Earn one star per beacon contribution. Unlock new decor at 2, 4 and 6 stars."),
          group(choose("Companion","pet",pets,me.pet),
            choose("Decor","decor",decor.slice(0,1+Math.floor(me.stars/2)),me.decor),
            button("Update cabin","decorate",()=>request({op:"decorate",pet:choice("pet"),decor:choice("decor")}))));
        left.append(home);
      }
    }
    if (current) {
      const book=panel("Cabin guestbook");
      const greetings=["Beautiful cabin!","Thanks for trading!","Let’s light the beacon!"];
      const pages=el("ul");
      pages.id="greetings";
      for (const entry of current.book) {
        const visitor=members.find(p=>p.id===entry.id);
        if (!visitor) continue;
        const line=el("li",null,"postcard card"+entry.kind);
        line.append(el("b",greetings[entry.kind]),el("small",visitor.name));
        pages.append(line);
      }
      book.append(pages.children.length?pages:note("Visitors can leave a greeting here, even when the owner is away."));
      if (me && away) {
        const mine=current.book.find(e=>e.id===me.id);
        const send=kind=>request({op:"stamp",to:current.id,kind});
        book.append(note("One public greeting per visitor. The six most recent stay on display."),
          group(choose("Greeting","greeting",greetings,mine?.kind??0),
            button(mine?"Change greeting":"Sign guestbook","stamp",()=>send(choice("greeting")))));
        if (mine) book.append(button("Remove mine","retract",()=>send(3)));
      } else if (me && pages.children.length) {
        book.append(button("Clear guestbook","clear-book",()=>{
          if (confirm("Clear all greetings in your cabin?")) request({op:"clearbook"});
        }));
      }
      left.append(book);
    }
    const build=panel("Beacon "+(lit+1)+" · "+lit+" lit");
    build.append(note("Fill all three bars together. Each finished beacon opens the next round."));
    if (me) build.append(note("Energy "+me.energy+"/6 · One charge per minute. Gather one supply per charge. Solo cargo stays on your ship."));
    goods.forEach((name,i)=>{
      const row=el("div",null,"goods");
      const info=el("div");
      const meter=el("progress");
      meter.max=need;
      meter.value=progress[i];
      meter.setAttribute("aria-label",name+" contributed");
      info.append(el("b",name+" "+progress[i]+"/"+need,"good"+i),meter);
      if (me) info.append(el("span",me.stock[i]+" in stock"));
      row.append(info);
      if (me) {
        const collect=button("Gather","gather"+i,()=>request({op:"gather",good:i}),!me.energy);
        const give=button("Give","donate"+i,()=>request({op:"donate",good:i}),!me.stock[i]||progress[i]===need,"hot");
        collect.setAttribute("aria-label","Gather "+name);
        give.setAttribute("aria-label","Give "+name+" to the beacon");
        row.append(collect,give);
      }
      build.append(row);
    });
    right.append(build);

    const relay=panel("Crew puzzle · Board "+frame.board);
    const play=el("a","Play Signal Loom →");
    play.id="relay-board";
    play.href="../signal/?dock="+dock+"&board="+frame.board+"&relay=1";
    relay.append(note("Earn one star for your first solution. A new board opens each time the beacon lights."),play);
    const scores=el("ol");
    for (const p of members.filter(p=>p.turns).sort((a,b)=>a.turns-b.turns || a.id-b.id).slice(0,5)) {
      scores.append(el("li",p.name+" · "+p.turns+" turns"));
    }
    relay.append(scores.children.length?scores:note("Set the first score for this crew."));
    right.append(relay);
    const market=panel("Trade board");
    if (me && !me.offer) market.append(note("Reserve one unit until somebody trades or you cancel."),
      group(choose("Offer","give",goods),choose("Ask for","want",goods,1),
        button("Post offer","post",()=>request({op:"offer",give:choice("give"),want:choice("want")}))));
    const offers=el("ul");
    for (const p of members.filter(p=>p.offer)) {
      const {give,want}=p.offer;
      const li=el("li");
      li.append(el("p",p.name+" offers "+goods[give]+" for "+goods[want]+"."));
      if (me) li.append(p.id===me.id?button("Cancel offer","cancel-offer",()=>request({op:"cancel"})):
        button("Trade 1 "+goods[want]+" for 1 "+goods[give],"trade"+p.id,()=>request({op:"trade",to:p.id}),!me.stock[want],"hot"));
      offers.append(li);
    }
    market.append(offers.childElementCount?offers:note("No offers yet. Each trade swaps one unit."));
    right.append(market);
    const list=panel("Neighbors · "+members.length+"/"+capacity);
    const residents=el("ul");
    for(const p of members) {
      const li=el("li",null,"neighbor");
      const label=el("span",p.name+(p.id===me?.id?" · You":""));
      label.append(el("small",p.stars+" stars · "+pets[p.pet]+(p.recent?" · Active recently":"")));
      li.append(label,button(p.id===current?.id?"Here":"Visit","visit"+p.id,()=>{
        visiting=p.id;render();harbor.scrollIntoView({block:"start"});
      },p.id===current?.id));
      residents.append(li);
    }
    list.append(members.length?residents:note("Be the first to join. Share the dock link so friends can find you."));
    left.append(list);
    const news=panel("Dock journal");
    const feed=el("ul");
    for (const event of events) feed.append(el("li",event.text+" · "+new Date(event.at).toLocaleTimeString([],{hour:"2-digit",minute:"2-digit"})));
    news.append(events.length?feed:note("Visits, trades and contributions will appear here."));
    right.append(news);
    const jumps=el("div",null,"jumps");
    for (const [key,label,section] of [["crew","Neighbors",list],["give","Beacon",build],["play","Puzzle",relay],["trade","Trade",market],["news","Journal",news]]) {
      const title=section.querySelector("h2");
      title.tabIndex=-1;
      jumps.append(button(label,"jump-"+key,()=>{
        title.focus({preventScroll:true});
        section.scrollIntoView({block:"start"});
      }));
    }
    harbor.replaceChildren(jumps,layout);
    if (me) {
      const leave=button("Leave dock","leave",()=>{
        if (confirm("Give up this berth, stars, stock and any reserved offer? You can rejoin in ten minutes. Public events remain.")) request({op:"leave"});
      });
      harbor.append(note("A full dock can reassign your berth after 30 days without an action. Leaving clears your cabin and stock."),leave);
    }
    for(const [id,value] of existing) if ($(id) && $(id).options?.[Number(value)]) $(id).value=value;
    if (prior && harbor.contains($(prior))) $(prior).focus({preventScroll:true});
  }
  links();
  showTab();
  window.addEventListener("hashchange",showTab);
  $("dock").addEventListener("pointerdown",()=>{lastUse=Date.now();});
  if (online) updates = watchReads({
    interval:15000,
    enabled:()=>!busy && !fetching && !$("dock").hidden && Date.now()-lastUse<300000 &&
      Date.now()-refreshAt>14000 && !$("modal").open,
    read:signal=>request(null,signal),
    onError:()=>message(readError="Can’t reach the dock. Reconnecting…"),
  });
}
