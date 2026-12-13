// One address space shared by Roc, the native Worker and private crews.
export const span = 4096;
export const wrap = n => ((n % span) + span) % span;
export const delta = (a, b) => wrap(a - b + span/2) - span/2;
export const cell = n => Number.isInteger(n) && n>=0 && n<span;
export const sector = (x, y) => (wrap(y)>>6)*64 + (wrap(x)>>6);
export const maskOf = (x,y) => (x%16===8 && y%16===8) ?
  1 << (((y>>4)&3)*4+((x>>4)&3)) : 0;
export const validMask = m => Number.isInteger(m) && m>=0 && m<=65535;
export function validPose(p) {
  return p?.t==="pose" && typeof p.id==="string" && /^[a-f0-9]{16}$/.test(p.id)
    && cell(p.x) && cell(p.y) && Number.isInteger(p.c) && p.c>=0 && p.c<6
    && Number.isInteger(p.h) && p.h>=0 && p.h<4 && Number.isSafeInteger(p.seq) && p.seq>=0;
}
// At most four sectors touch a 30-cell radius, including opposite map edges.
export function neighborhood(x,y) {
  return new Set([sector(x,y),sector(x-30,y-30),sector(x+30,y-30),
    sector(x-30,y+30),sector(x+30,y+30)]);
}
export function label(z) {
  const col=z%64;
  return (col>=26 ? String.fromCharCode(64+Math.floor(col/26)) : "") +
    String.fromCharCode(65+col%26)+(1+Math.floor(z/64));
}
export function validFrame(f,z) {
  return f?.t==="frame" && f.z===z && validMask(f.mask) &&
    Number.isSafeInteger(f.seq) && f.seq>=0 && Number.isInteger(f.n) && f.n>=0 && f.n<=128 &&
    Array.isArray(f.players) && f.players.length===Math.min(64,f.n) &&
    f.players.every(row=>Array.isArray(row) && row.length===5 &&
      validPose({t:"pose",id:row[0],x:row[1],y:row[2],h:row[3],c:row[4],seq:0}) &&
      sector(row[1],row[2])===z);
}

// Optional compact vistas for a reliable, ordered socket. The full roster
// establishes the identity at each index. One integer then describes one
// boat: [index:6 | color:3 | heading:2 | local y:6 | local x:6].
const fits=(n,size)=>Number.isInteger(n) && n>=0 && n<size;
const attributes=([,x,y,h,c])=>(c<<14)|(h<<12)|((y&63)<<6)|(x&63);
const sameRoster=(frame,prior)=>frame.z===prior.z && frame.seq>=prior.seq &&
  frame.n===prior.n && frame.players.every(([id],i)=>prior.players[i][0]===id);

export function compactVista(current,previous) {
  const {frames,key}=current;
  if(!previous || previous.key+1!==key || frames.length!==previous.frames.length) return current;
  const changes=[];
  for(let i=0;i<frames.length;i++) {
    const row=frames[i],before=previous.frames[i];
    if(row===before) continue;
    if(!sameRoster(row,before)) return current;
    const edits=[i,row.seq,row.mask];
    for(let j=0;j<row.players.length;j++) {
      const value=attributes(row.players[j]);
      if(value!==attributes(before.players[j])) edits.push((j<<17)|value);
    }
    if(edits.length>3 || row.seq!==before.seq || row.mask!==before.mask) changes.push(edits);
  }
  return {t:"patch",base:previous.key,key,changes};
}

// Reconstruct without mutating the last good view. A malformed packet
// invalidates this stream. Reconnection always starts from a full roster.
export function expandVista(packet,previous) {
  const bad=()=>{throw new Error("Invalid sector update");};
  if(packet?.t==="vista") {
    const {frames,key}=packet;
    if(!Array.isArray(frames) || frames.length<1 || frames.length>4 ||
       (key!==undefined && !fits(key,0x80000000)) ||
       !frames.every(f=>cell(f?.z) && validFrame(f,f.z)) ||
       new Set(frames.map(f=>f.z)).size!==frames.length) bad();
    return packet;
  }
  if(packet?.t!=="patch" || !previous || !fits(packet.base,0x80000000) ||
     packet.base!==previous.key || packet.key!==packet.base+1 || !fits(packet.key,0x80000000) ||
     !Array.isArray(packet.changes) || packet.changes.length>previous.frames.length) bad();
  const frames=previous.frames.slice();
  let last=-1;
  for(const edit of packet.changes) {
    if(!Array.isArray(edit) || edit.length<3 || edit.length>67) bad();
    const [i,seq,mask]=edit;
    if(!fits(i,frames.length) || i<=last || !validMask(mask) ||
       !Number.isSafeInteger(seq) || seq<frames[i].seq) bad();
    last=i;
    const old=frames[i],players=old.players.slice();
    let slot=-1;
    for(let k=3;k<edit.length;k++) {
      const value=edit[k], j=value>>>17, c=(value>>>14)&7;
      if(!fits(value,1<<23) || j<=slot || j>=players.length || c>5) bad();
      slot=j;
      players[j]=[old.players[j][0],(old.z%64)*64+(value&63),
        (old.z>>6)*64+((value>>6)&63),(value>>12)&3,c];
    }
    frames[i]={...old,seq,mask,players};
  }
  return {t:"vista",key:packet.key,frames};
}
