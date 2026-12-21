import {Lookout} from "./lookout.mjs";
import {cell, sector, validPose, maskOf} from "../reach/protocol.mjs";

export const path = "/try/reach/ws";
const reject = (status, message) => new Response(message,{status,headers:{"Cache-Control":"no-store"}});
const zone = url => {
  const params=new URL(url).searchParams;
  const key=params.get("z");
  return params.size===1 && /^(0|[1-9][0-9]{0,3})$/.test(key) && cell(Number(key)) ? Number(key) : -1;
};
export function routeReach(request, store) {
  if (request.method!=="GET") return reject(405,"Use GET");
  if (request.headers.get("Upgrade")?.toLowerCase()!=="websocket") return reject(426,"Use WebSocket");
  const url=new URL(request.url);
  if (request.headers.get("Origin")!==url.origin) return reject(403,"Open Aurora Reach on this origin");
  const z=zone(url);
  if (z<0) return reject(400,"Unknown sector");
  // The URL determines the one authoritative object. Never pass cookies,
  // invite tokens or player data to a shared sector.
  return store.get(store.idFromName("aurora:v1:"+z)).fetch("https://reach.internal"+path+"?z="+z,
    {headers:{Upgrade:"websocket"}});
}

// A sector's socket set and actor map are strictly bounded. Only a newly lit
// beacon writes to SQLite. Synchronous SQL serializes the OR before broadcast.
export class FleetWater {
  constructor(z,sql,store) {
    this.lookout=new Lookout(this,store);
    this.z=z;
    this.sql=sql;
    sql.exec("CREATE TABLE IF NOT EXISTS reach_lights (slot INTEGER PRIMARY KEY, mask INTEGER NOT NULL)");
    this.mask=sql.exec("SELECT mask FROM reach_lights WHERE slot=1").toArray()[0]?.mask ?? 0;
    this.members=new Map();
    this.boats=new Map();
    this.seq=0;
    this.offset=0;
  }
  view() {
    const all=Array.from(this.boats.values(),a=>a.row);
    const players=all.length<=64 ? all : Array.from({length:64},(_,i)=>all[(this.offset+i)%all.length]);
    return JSON.stringify({t:"frame",z:this.z,seq:this.seq,mask:this.mask,n:all.length,players});
  }
  changed() {
    if (!this.flush && this.members.size) {
      this.flush=setTimeout(()=>{
        this.flush=null;
        this.seq++;
        // Serialize once regardless of the number of recipients. A rotating
        // sample bounds fanout at a crowded stop without hiding a boat forever.
        this.offset=(this.offset+64)%Math.max(1,this.boats.size);
        const frame=this.view();
        for(const ws of this.members.keys()) if(!this.lookout.viewers.has(ws)) this.send(ws,frame);
        this.lookout.refresh(frame);
        if(this.boats.size>64) this.changed();
      },200);
    }
  }
  drop(ws,code=1000,why="") {
    const entry=this.members.get(ws);
    if (!entry) return;
    this.members.delete(ws);
    this.lookout.watch(ws,null);
    if (entry.row) this.boats.delete(entry.row[0]);
    if (!this.members.size) {
      clearTimeout(this.flush);
      clearInterval(this.sweep);
      this.flush=this.sweep=null;
    } else if (entry.row) this.changed();
    try { ws.close(code,why); } catch { /* already closed */ }
  }
  send(ws,text) {
    try {
      if (ws.bufferedAmount>32768) return this.drop(ws,4009,"Slow receiver");
      ws.send(text);
    } catch { this.drop(ws); }
  }
  receive(ws,raw) {
    const a=this.members.get(ws);
    if(!a) return;
    const now=Date.now();
    a.credit=Math.min(12,a.credit+Math.max(0,now-a.last)*0.008);
    a.last=now;
    if(a.credit<1) return this.drop(ws,4007,"Too many updates");
    a.credit--;
    if(typeof raw!=="string" || raw.length>256) return this.drop(ws,4000,"Bad packet");
    let p;
    try { p=JSON.parse(raw); } catch { return this.drop(ws,4000,"Bad packet"); }
    if (p?.t==="ping") return this.send(ws,'{"t":"pong"}');
    if (p?.t==="watch") {
      if (a.row) {
        this.boats.delete(a.row[0]);
        a.row=null;
        this.lookout.watch(ws,null);
        this.changed();
      }
      return;
    }
    if (!validPose(p) || sector(p.x,p.y)!==this.z) return this.drop(ws,4000,"Invalid position");
    if (a.row && a.row[0]!==p.id) return this.drop(ws,4000,"One boat per connection");
    if (p.seq<=a.seq) return;
    if (!a.row) {
      if (this.boats.has(p.id)) return this.drop(ws,4006,"Boat already present");
      if (this.boats.size>=128) return this.drop(ws,4008,"Crowded sector");
      this.boats.set(p.id,a);
    }
    a.seq=p.seq;
    a.row=[p.id,p.x,p.y,p.h,p.c];
    this.lookout.watch(ws,p.watch===true?p:null);
    const lights=this.mask|maskOf(p.x,p.y);
    if(lights!==this.mask) {
      this.sql.exec("INSERT OR REPLACE INTO reach_lights(slot,mask) VALUES(1,?)",lights);
      this.mask=lights;
    }
    this.changed();
  }
  add(ws, isLookout = false) {
    const now=Date.now();
    this.members.set(ws,{last:now,credit:12,seq:-1,row:null,isLookout});
    ws.addEventListener("message",e=>{
      try { this.receive(ws,e.data); } catch { this.drop(ws,4010,"Sector busy"); }
    });
    for (const event of ["close","error"]) ws.addEventListener(event,()=>this.drop(ws));
    if (!this.sweep) this.sweep=setInterval(()=>{
      const deadline=Date.now()-75000;
      for (const [client,entry] of this.members) if(entry.last<deadline) this.drop(client,4001,"Idle");
    },15000);
    this.send(ws,this.view());
  }
}
export function serveReach(host, state, request) {
  const url=new URL(request.url);
  const z=zone(url);
  if (url.origin!=="https://reach.internal") return reject(404,"Unknown origin");
  if (z<0 || request.headers.get("Upgrade")?.toLowerCase()!=="websocket") return reject(400,"Missing sector");
  const sea=host.water ??= new FleetWater(z,state.storage.sql,host.env.STORE);
  if(sea.z!==z) return reject(409,"Wrong sector");
  const isLookout=request.headers.get("X-Reach-Lookout")==="1";
  let publicCount=0, lookoutCount=0;
  for (const entry of sea.members.values()) {
    if (entry.isLookout) lookoutCount++;
    else publicCount++;
  }
  if (isLookout ? lookoutCount>=8 : publicCount>=256) return reject(503,"Sector busy");
  const [client,server]=Object.values(new WebSocketPair());
  server.accept();
  sea.add(server,isLookout);
  return new Response(null,{status:101,webSocket:client});
}
