import {expandVista,cell, delta, maskOf, neighborhood, sector, validMask, validPose} from "./protocol.mjs";
import {mesh} from "./mesh.mjs";

const key = () => [...crypto.getRandomValues(new Uint8Array(8))]
  .map(i=>i.toString(16).padStart(2,"0")).join("");

export function meeting(fragment) {
  const params = new URLSearchParams(fragment.replace(/^#/,""));
  const raw = params.get("meet") ?? "";
  if (!/^(0|[1-9]\d{0,3}),(0|[1-9]\d{0,3})$/.test(raw)) return null;
  const [x,y]=raw.split(",").map(Number);
  return cell(x) && cell(y) ? {x,y} : null;
}

// Each transport owns an independent chart. Unsigned private gossip may
// never fill public lights or change the Roc player's score or course.
export class Water {
  constructor(mode, hooks, invite) {
    this.mode=mode;
    this.hooks=hooks;
    this.id=key();
    this.lights=new Map();
    this.links=new Map();
    this.crew=new Map();
    this.seq=0;
    this.sent=0;
    this.closed=false;
    if (mode==="host") {
      this.peer=mesh({invite,onTicket:hooks.ticket,onStatus:hooks.status,
        onMessage:msg=>this.incoming(msg),onPeers:n=>{
          if(!this.closed && n && this.me) this.announce(true);
        }});
    }
    if(mode!=="offline") this.timer=setInterval(()=>this.tick(),125);
  }
  incoming(msg) {
    if(this.closed || !this.me) return;
    if(msg.t==="pose" && validPose(msg) && msg.id!==this.id) {
      const prev=this.crew.get(msg.id);
      if(prev && prev.seq>=msg.seq) return;
      this.crew.delete(msg.id);
      this.crew.set(msg.id,{...msg,seen:Date.now()});
      if(this.crew.size>256) this.crew.delete(this.crew.keys().next().value);
    } else if(msg.t==="lights" && cell(msg.z) && validMask(msg.mask)) {
      this.lights.set(msg.z,(this.lights.get(msg.z)??0)|msg.mask);
    } else if(msg.t==="ask" && this.lights.get(msg.z)) {
      this.peer.send({t:"lights",z:msg.z,mask:this.lights.get(msg.z)});
    }
  }
  nearby() {
    const out=new Map();
    const collect=p=>{
      if(p.id!==this.id && Math.abs(delta(p.x,this.me.x))<=30 &&
         Math.abs(delta(p.y,this.me.y))<=30) out.set(p.id,p);
    };
    for(const f of this.links.get(this.z)?.frames??[]) {
      for(const [id,x,y,h,c] of f.players) collect({id,x,y,h,c});
    }
    for(const p of this.crew.values()) collect(p);
    return [...out.values()];
  }
  move(boat) {
    const z=sector(boat.x,boat.y), entered=this.z!==z;
    this.me={...boat,id:this.id};
    this.z=z;
    this.dirty=true;
    const bit=maskOf(boat.x,boat.y);
    if(this.mode==="cloud") {
      this.sync();
      if (entered || bit) this.announce(true);
    } else {
      if(bit) {
        const mask=(this.lights.get(z)??0)|bit;
        this.lights.set(z,mask);
        this.peer?.send({t:"lights",z,mask});
      }
      if(entered) this.peer?.send({t:"ask",z});
      if(entered || bit) this.announce(true);
    }
  }
  sync() {
    const now=Date.now();
    // Adjacent feeds are shared at the sector. Keep only one socket
    // even where four sectors meet.
    for(const [z,conn] of this.links) if(z!==this.z) {
      this.links.delete(z);
      conn.ws?.close();
    }
    const conn=this.links.get(this.z)??{retry:0,delay:650};
    if(!conn.ws && conn.retry<=now) this.open(this.z,conn);
  }
  open(z,conn) {
    this.links.set(z,conn);
    const url=new URL("./ws",location.href);
    url.protocol=url.protocol==="https:" ? "wss:" : "ws:";
    url.search="?z="+z;
    const lost=code=>{
      conn.ws=null;
      conn.frames=null;
      conn.base=null;
      conn.view=null;
      conn.pending=null;
      conn.retry=Date.now()+conn.delay+Math.random()*500;
      conn.delay=Math.min(20000,conn.delay*2);
      if(this.z===z && !this.closed) this.hooks.status(code===4008 ?
        "This sector is full. Sail on or wait for a berth." : "Reconnecting to the public ocean…");
    };
    let ws;
    try { ws=new WebSocket(url); } catch { lost(0); return; }
    conn.ws=ws;
    const current=()=>!this.closed && this.links.get(z)?.ws===ws;
    conn.last=conn.ping=Date.now();
    ws.onopen=()=>{
      if (!current()) return;
      if (this.z===z) this.announce(true);
    };
    ws.onclose=e=>{ if(current()) lost(e.code); };
    ws.onerror=()=>ws.close();
    ws.onmessage=ev=>{
      if(!current()) return;
      if(typeof ev.data!=="string" || ev.data.length>16384) return ws.close();
      let f;
      try { f=JSON.parse(ev.data); } catch { ws.close(); return; }
      conn.last=Date.now();
      if(f?.t==="pong") return;
      let view;
      try {
        view=expandVista(f?.t==="vista" || f?.t==="patch" ? f : {t:"vista",frames:[f]},conn.base);
      } catch { return ws.close(); }
      const frames=view.frames;
      if(frames[0].z!==z) return ws.close();
      conn.base=view;
      f=frames[0];
      if(conn.view && f.seq<conn.view.seq) return;
      const want=neighborhood(this.me.x,this.me.y);
      conn.frames=frames.filter(row=>want.has(row.z));
      for(const row of conn.frames) this.lights.set(row.z,row.mask);
      conn.view=f;
      if(this.z===z) {
        if(f.players.some(p=>p[0]===this.id && p[1]===conn.x && p[2]===conn.y)) {
          conn.pending=null;
          conn.delay=650;
        }
        this.hooks.status("Public ocean · "+f.n+" of 128 local berths in use."+
          (f.n>64 ? " Showing a rotating sample." : ""));
      }
    };
  }
  announce(force=false) {
    const now=Date.now();
    if(!force && (!this.dirty || now-this.sent<240)) return;
    const {x,y,h,c}=this.me;
    const msg={t:"pose",x,y,h,c,id:this.id,seq:++this.seq};
    if(this.peer) {
      if(!this.peer.send(msg)) return;
    } else {
      const conn=this.links.get(this.z);
      if(conn?.ws?.readyState!==1 || conn.ws.bufferedAmount>8192) return;
      // Under load collapse intermediate moves into the newest position.
      // Entering a beacon always gets priority over ordinary sailing.
      if(!force && conn.pending && now-conn.pending<1100) return;
      msg.watch=true;
      msg.patch=true;
      conn.pending=now;
      conn.x=x;
      conn.y=y;
      conn.ws.send(JSON.stringify(msg));
    }
    this.sent=now;
    this.dirty=false;
  }
  tick() {
    if(!this.me || this.closed) return;
    const now=Date.now();
    if(this.mode==="cloud") {
      this.sync();
      for(const conn of this.links.values()) {
        if(!conn.ws) continue;
        if(now-conn.last>45000) conn.ws.close();
        else if(conn.ws.readyState===1 && now-conn.ping>15000) {
          conn.ws.send('{"t":"ping"}');
          conn.ping=now;
        }
      }
    }
    for (const [id,p] of this.crew) if(now-p.seen>15500) this.crew.delete(id);
    this.announce(!!this.peer && now-this.sent>=4500);
  }
  close() {
    this.closed=true;
    clearInterval(this.timer);
    this.peer?.close();
    for(const conn of this.links.values()) conn.ws?.close();
    this.links.clear();
    this.crew.clear();
  }
}
