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
