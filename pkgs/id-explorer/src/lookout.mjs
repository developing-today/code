import {neighborhood,validFrame,compactVista} from "../reach/protocol.mjs";

// Eight possible neighbors, independent of sector population. Use the
// ordinary read-only socket at each neighbor. These upstream sockets
// never send poses, so a cycle cannot rebroadcast itself.
export class Lookout {
  constructor(home,store) {
    this.home=home;
    this.store=store;
    this.edges=new Map();
    this.viewers=new Map();
    // A viewer is in the middle, on one of four sides or in a corner.
    // Mark changed views once per group, regardless of boat count.
    this.groups=new Map();
  }
  watch(ws,p) {
    const last=this.viewers.get(ws);
    if(p) {
      const cells=[...neighborhood(p.x,p.y)].filter(z=>z!==this.home.z);
      const patches=p.patch===true;
      const key=(patches?"patch:":"")+cells.join(",");
      if(last?.key===key) return;
      // Acquire before releasing so crossing between adjacent views does
      // not close and reopen a shared upstream socket.
      let group=this.groups.get(key);
      if(!group) {
        group={key,cells,sockets:new Set(),dirty:false,patches,serial:0};
        this.groups.set(key,group);
        for(const z of cells) {
          let edge=this.edges.get(z);
          if(!edge) {
            edge={z,refs:0,retry:700};
            this.edges.set(z,edge);
            void this.listen(edge);
          }
          edge.refs++;
        }
      }
      // New member or changed viewpoint needs a full base. This also
      // repairs all existing clients at the next shared publication.
      group.base=null;
      group.sockets.add(ws);
      this.viewers.set(ws,group);
    } else {
      // The middle view has an empty key but still needs to be removed.
      if(!last) return;
      this.viewers.delete(ws);
    }
    if(!last) return;
    last.sockets.delete(ws);
    if(last.sockets.size) return;
    this.groups.delete(last.key);
    for(const z of last.cells) {
      const edge=this.edges.get(z);
      if(--edge.refs===0) {
        this.edges.delete(z);
        clearTimeout(edge.timer);
        clearInterval(edge.alive);
        edge.socket?.close();
      }
    }
    if(!this.viewers.size) {
      clearTimeout(this.timer);
      this.timer=null;
      this.local=null;
    }
  }
  async listen(edge) {
    const current=()=>this.edges.get(edge.z)===edge;
    let ws,ended=false;
    const lost=()=>{
      if(ended || !current()) return;
      ended=true;
      clearInterval(edge.alive);
      const hadFrame=!!edge.frame;
      edge.frame=edge.socket=null;
      if(hadFrame) this.refresh(null,edge.z);
      edge.timer=setTimeout(()=>this.listen(edge),edge.retry+Math.random()*400);
      edge.retry=Math.min(20000,edge.retry*2);
      try { ws?.close(); } catch {}
    };
    try {
      const result=await this.store.get(this.store.idFromName("aurora:v1:"+edge.z))
        .fetch("https://reach.internal/try/reach/ws?z="+edge.z,{headers:{Upgrade:"websocket","X-Reach-Lookout":"1"}});
      ws=result.webSocket;
      if(!ws) { await result.body?.cancel(); lost(); return; }
      if(!current()) { ws.accept(); ws.close(); return; }
      edge.socket=ws;
      let seen=Date.now();
      ws.addEventListener("message",e=>{
        if(!current() || ended) return;
        try {
          if(typeof e.data!=="string" || e.data.length>8192) return lost();
          seen=Date.now();
          if(e.data===edge.frame) return;
          const f=JSON.parse(e.data);
          if(f?.t==="pong") return;
          if(!validFrame(f,edge.z)) return lost();
          edge.frame=e.data;
          edge.retry=700;
          this.refresh(null,edge.z);
        } catch { lost(); }
      });
      ws.addEventListener("close",lost);
      ws.addEventListener("error",lost);
      ws.accept();
      edge.alive=setInterval(()=>{
        if(Date.now()-seen>45000) return lost();
        try { ws.send('{"t":"ping"}'); } catch { lost(); }
      },15000);
    } catch { lost(); }
  }
  // A home update reaches everyone. Neighbor changes mark only views
  // that include the sector. A changed roster or lost upstream always
  // yields a full replacement, even for clients accepting compact updates.
  refresh(local,z) {
    if(!this.viewers.size) return;
    if(local) this.local=local;
    if(!this.local) return;
    for(const group of this.groups.values()) {
      if(local || group.cells.includes(z)) group.dirty=true;
    }
    if(this.timer) return;
    this.timer=setTimeout(()=>{
      this.timer=null;
      for(const group of this.groups.values()) {
        if(!group.dirty) continue;
        group.dirty=false;
        const frames=[this.local];
        for(const cell of group.cells) {
          const frame=this.edges.get(cell)?.frame;
          if(frame) frames.push(frame);
        }
        let text;
        if(group.patches) {
          const key=group.serial=(group.serial+1)&0x7fffffff;
          const current={t:"vista",key,frames:frames.map((raw,i)=>
            group.raw?.[i]===raw ? group.previous[i] : JSON.parse(raw))};
          text=JSON.stringify(compactVista(current,group.base));
          group.raw=frames;
          group.previous=current.frames;
          group.base=current;
        } else text='{"t":"vista","frames":['+frames.join(",")+']}';
        for(const ws of group.sockets) this.home.send(ws,text);
      }
    },65);
  }
}
