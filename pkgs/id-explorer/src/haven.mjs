// One bounded, authoritative state per public dock. A solo cargo save
// never crosses this boundary. No timers, currencies or third-party APIs.
import { dockNumber, lastDock } from "../haven/address.mjs";
import { lastBoard, puzzle, turn, powered } from "../signal/model.mjs";
import { BoundedBodyError, readBoundedJson } from "./bounded-body.mjs";
const capacity = 64, interval = 60_000, reserve = 6, limit = 30;
const internal = "/internal/drift-haven/";
const dockId = (store, n) => store.idFromName("drift-haven-v1-" + n);
const reply = (body, status=200) => Response.json(body, {status, headers:{
  "cache-control":"private, no-store", "x-content-type-options":"nosniff",
}});
class Refused extends Error {
  constructor(message,status=409) { super(message); this.status=status; }
}
const requireAction = (condition,msg,status) => { if (!condition) throw new Refused(msg,status); };
const item = n => Number.isInteger(n) && n>=0 && n<3;
const seat = n => Number.isSafeInteger(n) && n>0;
const specs = {
  join:{pet:item}, leave:{}, donate:{good:item}, gather:{good:item},
  decorate:{decor:n=>item(n)||n===3,pet:item},
  offer:{give:item,want:item}, cancel:{}, trade:{to:seat}, gift:{to:seat,good:item},
  wave:{to:seat}, stamp:{to:seat,kind:n=>item(n)||n===3}, clearbook:{},
  relay:{board:n=>seat(n)&&n<=lastBoard,moves:s=>typeof s==="string"&&/^[0-9a-z]{1,150}$/.test(s)},
};

export function validOrder(o) {
  if (!o || typeof o.op!=="string" || !Object.hasOwn(specs,o.op) ||
      !Number.isSafeInteger(o.version) || o.version<0) return false;
  const spec = specs[o.op];
  const independent=Object.hasOwn(o,"seatRevision");
  if (independent && (o.op!=="gather" || typeof o.seatRevision!=="string" ||
      !/^[0-9a-f]{8}-[0-9a-f]{4}-4[0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}$/.test(o.seatRevision))) return false;
  return Object.keys(o).length===Object.keys(spec).length+(independent?3:2) &&
    Object.entries(spec).every(([k,check])=>check(o[k]));
}

// Only the catalog can resolve the account. Never forward an incoming
// identifier, custom headers, cookies or the caller's choice of internal path.
export async function routeHaven(request,store,actor) {
  const url = new URL(request.url);
  const n = url.searchParams.get("dock") ?? "1";
  if (!dockNumber(n)) return reply({error:"Choose dock 1–"+lastDock+"."},400);
  const id = actor && !actor.guest ? actor.id : "";
  let order = null;
  if (request.method==="POST") {
    if (!id) return reply({error:"Sign in to play together."},401);
    if (request.headers.get("origin")!==url.origin || request.headers.get("content-type")?.split(";")[0]!=="application/json")
      return reply({error:"Use the controls on this page."},403);
    try {
      order = await readBoundedJson(request, 256);
    } catch (err) {
      if (err instanceof BoundedBodyError && err.status === 413) return reply({error:"Expected a small action."},413);
      return reply({error:"Unknown dock action."},400);
    }
    if (!validOrder(order)) return reply({error:"Unknown dock action."},400);
  } else if (request.method!=="GET") return reply({error:"Use GET or POST."},405);
  const tag=order ? null : request.headers.get("if-none-match");
  const validator=tag && tag.length<=128 ? tag : null;
  const hint=request.headers.get("x-haven-view");
  const base=hint && hint.length<=96 ? hint : null;
  return store.get(dockId(store,n)).fetch("https://dock.internal"+internal+n,{
    method:"POST", body:JSON.stringify({id,order,validator,base}),
  });
}

const colors=["Jade","Amber","Silver","Lilac","Azure","Coral","Opal","Indigo"];
const birds=["Kite","Ibis","Swift","Tern","Wren","Heron","Lark","Finch"];
function callSign(id) {
  return colors[(id-1)%8]+" "+birds[Math.floor((id-1)/8)%8]+" #"+id;
}
const goods=["food","ore","prism"];
function recharge(p,now) {
  const elapsed=Math.floor((now-p.at)/interval);
  if (elapsed>0) {
    p.energy=Math.min(reserve,p.energy+elapsed);
    p.at=p.energy===reserve ? now : p.at+elapsed*interval;
  }
}
const needed = s => 2+Math.min(4,Math.floor(s.lit/3));

function vacate(s,member) {
  s.members=s.members.filter(p=>p!==member);
  for (const p of s.members) if (p.book?.some(entry=>entry.id===member.id)) {
    p.book=p.book.filter(entry=>entry.id!==member.id);
    delete p.seatRevision;
  }
}
function apply(s,owner,o,now) {
  let me=s.members.find(p=>p.owner===owner);
  // Only gathering relies solely on the owner's energy, escrow and stock.
  // A revision identifies a specific membership, never an account to act as.
  if (o.op==="gather" && Object.hasOwn(o,"seatRevision")) {
    requireAction(me,"Join this dock first.",403);
    requireAction(o.seatRevision===me.seatRevision && o.version>=me.seatChangedAt && o.version<=s.version,
      "Your cabin changed. Check your supplies and try again.");
  } else requireAction(o.version===s.version,"The dock changed. Check the latest offers and try again.");
  const tell = text=>{
    s.events.unshift({at:now,text:callSign(me.id)+" "+text});
    s.events.length=Math.min(16,s.events.length);
  };
  if (o.op==="join") {
    requireAction(!me,"You already have a berth.");

    requireAction(!s.departures.some(p=>p.owner===owner && p.until>now),"Wait ten minutes before rejoining.",429);
    if (s.members.length===capacity) {
      const oldest=s.members.reduce((a,b)=>a.active<=b.active ? a : b);
      requireAction(now-oldest.active>=30*86_400_000,"This dock is full. Try another dock.");
      vacate(s,oldest);
    }
    me={owner,id:++s.serial,pet:o.pet,decor:0,energy:reserve,at:now,stars:0,stock:[1,1,1],offer:null,active:now};
    s.members.push(me);
    tell("moved in.");
    return;
  }
  requireAction(me,"Join this dock first.",403);
  requireAction(now-me.active>=0,"Please refresh.");
  me.active=now;
  const other=s.members.find(p=>p.id===o.to);
  if (o.to!==undefined) requireAction(other && other!==me,"Choose another resident.");
  const take = (p,i)=>{
    requireAction(p.stock[i]>0,"You need more "+goods[i]+".");
    p.stock[i]--;
  };
  const add = (p,i)=>{
    // Include reserved offers so their owner can always cancel.
    requireAction(p.stock[i]+Number(p.offer?.give===i)<limit,"That cargo slot is full.");
    p.stock[i]++;
  };
  switch(o.op) {
    case "gather":
      recharge(me,now);
      requireAction(me.energy>0,"Out of energy. One charge returns every minute.");
      if (me.energy===reserve) me.at=now;
      me.energy--;
      add(me,o.good);
      break;
    case "decorate":
      requireAction(me.stars>=o.decor*2,"Contribute to unlock this room.");
      me.decor=o.decor;
      me.pet=o.pet;
      tell("updated their cabin.");
      break;
    case "donate":
      requireAction(s.progress[o.good]<needed(s),"That supply is complete.");
      take(me,o.good);
      me.stars++;
      s.progress[o.good]++;
      if (s.progress.every(n=>n===needed(s))) {
        s.lit++;
        s.progress=[0,0,0];
        tell("lit beacon "+s.lit+" with the crew!");
      } else tell("contributed "+goods[o.good]+" to the beacon.");
      break;
    case "relay": {
      requireAction(o.board===1+s.lit%lastBoard,"The beacon moved to a new board.");
      const game=puzzle(o.board);
      for (const step of o.moves) requireAction(turn(game,parseInt(step,36)),"Invalid move.",400);
      requireAction(powered(game).size===game.tiles.length,"Light every relay first.",400);
      if (me.relay?.round===s.lit) requireAction(game.turns<me.relay.moves,"Your best result is already posted.");
      else me.stars++;
      me.relay={round:s.lit,moves:game.turns};
      tell("lit relay "+o.board+" in "+game.turns+" turns.");
      break;
    }
    case "stamp": {
      const entries=other.book??[];
      const existing=entries.find(entry=>entry.id===me.id);
      requireAction(existing?.kind!==o.kind && (existing || o.kind!==3),"Choose a new greeting.");
      other.book=entries.filter(entry=>entry.id!==me.id);
      if (o.kind!==3) other.book.unshift({id:me.id,kind:o.kind});
      other.book=other.book.slice(0,6);
      break;
    }
    case "clearbook":
      requireAction(me.book?.length,"Your guestbook is empty.");
      me.book=[];
      break;
    case "wave":
      tell("waved to "+callSign(other.id)+".");
      break;
    case "gift":
      take(me,o.good);
      add(other,o.good);
      tell("sent "+goods[o.good]+" to "+callSign(other.id)+".");
      break;
    case "offer":
      requireAction(!me.offer && o.give!==o.want,"Choose two different goods and one offer at a time.");
      take(me,o.give);
      me.offer={give:o.give,want:o.want};
      tell("offered "+goods[o.give]+" for "+goods[o.want]+".");
      break;
    case "cancel": {
      const offer=me.offer;
      requireAction(offer,"There is no offer to cancel.");
      me.offer=null;
      add(me,offer.give);
      break;
    }
    case "trade": {
      const offer=other.offer;
      requireAction(offer,"That offer has ended.");
      take(me,offer.want);
      other.offer=null;
      add(other,offer.want);
      add(me,offer.give);
      tell("traded with "+callSign(other.id)+".");
      break;
    }
    case "leave":
      vacate(s,me);
      s.departures.unshift({owner,until:now+10*interval});
      s.departures=s.departures.filter(p=>p.until>now).slice(0,capacity);
      tell("left the dock.");
      break;
  }
}

// One entry per live Durable Object. A cold start just misses the validator.
// Never cache a Response or one resident's private stock for other readers.
const docks=new WeakMap();
function readDock(sql) {
  const row=sql.exec("SELECT body FROM haven WHERE id=1").toArray()[0];
  return row?JSON.parse(row.body):{members:[],serial:0,lit:0,progress:[0,0,0],events:[],version:0,departures:[]};
}

function publicView(s,now) {
  let expires=Infinity;
  const members=s.members.map(({id,pet,decor,stars,offer,active,relay,book=[]})=>{
    const until=active+5*interval;
    const recent=now<until;
    if (recent) expires=Math.min(expires,until);
    return {book,turns:relay?.round===s.lit?relay.moves:null,id,name:callSign(id),pet,decor,stars,offer,recent};
  });
  return {
    since:now,expires,nonce:crypto.randomUUID(),
    body:{version:s.version,capacity,lit:s.lit,progress:s.progress,board:1+s.lit%lastBoard,
      need:needed(s),events:s.events,members},
  };
}

// Gathering only changes private balances and activity. Reuse the public
// projection when the resident was already recent and no badge expired.
// Keep the old deadline conservatively. Any other commit builds a new view.
function afterGather(previous,state,owner,now) {
  const view=previous?.view;
  if (!view || view.body.version+1!==state.version || now<view.since || now>=view.expires)
    return null;
  const prior=previous.owners.get(owner);
  if (!prior || now>=prior.active+5*interval) return null;
  return {...view,body:{...view.body,version:state.version}};
}

export function dockFrame(storage,owner,order,now,validator=null,base=null) {
  let entry=docks.get(storage);
  const sql=storage.sql;
  if (!entry) sql.exec("CREATE TABLE IF NOT EXISTS haven (id INTEGER PRIMARY KEY, body TEXT NOT NULL)");
  if (!entry || order) {
    // Writes always use an independent copy of the authoritative row. A
    // refused action may have already changed one side of a trade in memory.
    let state;
    try {
      state=storage.transactionSync(()=>{
        const s=readDock(sql);
        if (order) {
          requireAction(owner && validOrder(order),"Invalid action.",400);
          apply(s,owner,order,now);
          s.version++;
          // Rotate the acting seat and any other seat changed by this order.
          // Missing revisions include pre-upgrade residents and guestbooks
          // pruned by vacate(). Reads never rewrite a legacy save.
          for (const p of s.members) {
            if (!p.seatRevision || p.owner===owner ||
                (p.id===order.to && ["gift","trade","stamp"].includes(order.op))) {
              p.seatRevision=crypto.randomUUID();
              p.seatChangedAt=s.version;
            }
          }
          sql.exec("INSERT OR REPLACE INTO haven VALUES (1,?)",JSON.stringify(s));
        }
        return s;
      });
    } catch(error) {
      if (error instanceof Refused) return reply({error:error.message},error.status);
      docks.delete(storage);
      throw error;
    }
    const view=order?.op==="gather" ? afterGather(entry,state,owner,now) : null;
    entry={state,view,owners:new Map(state.members.map(p=>[p.owner,p]))};
    docks.set(storage,entry);
  }
  // A clock change can expire activity badges without a write. Private
  // energy and refill are computed from the last commit for this viewer.
  if (!entry.view || now>=entry.view.expires || now<entry.view.since)
    entry.view=publicView(entry.state,now);
  const {body,nonce}=entry.view;
  const member=entry.owners.get(owner);
  let me=null;
  if (member) {
    const copy={...member};
    recharge(copy,now);
    const {id,pet,decor,stock,stars,energy,offer}=copy;
    me={id,pet,decor,stock,stars,energy,offer,seatRevision:member.seatRevision,
      refill:energy<reserve ? Math.ceil((copy.at+interval-now)/1000) : 0};
  }
  const seat=me ? [me.id,me.energy,me.refill].join("-") : owner ? "visitor" : "guest";
  // A view hint only omits a roster the caller already has. It never
  // authorizes an action or substitutes for the current private projection.
  const view=nonce+"-"+(me?.id ?? seat);
  const etag='W/"haven-'+nonce+'-'+body.version+'-'+seat+'"';
  const headers={"etag":etag,"x-haven-view":view,"cache-control":"private, no-store","x-content-type-options":"nosniff"};
  if (!order && validator===etag) return new Response(null,{status:304,headers});
  if (base===view)
    return Response.json({reuse:view,version:body.version,signedIn:!!owner,me},{headers});
  return Response.json({...body,signedIn:!!owner,me},{headers});
}

export async function serveHaven(state,store,request) {
  const n=dockNumber(new URL(request.url).pathname.slice(internal.length));
  if (!n || state.id.toString()!==dockId(store,n).toString())
    return reply({error:"Unknown dock."},404);
  const {id,order,validator,base}=await request.json();
  return dockFrame(state.storage,id,order,Date.now(),validator,base);
}
