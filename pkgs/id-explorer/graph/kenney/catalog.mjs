// These are public metadata labels. Only the Worker resolves the pinned bytes.
export const pathBase='/try/sprites/kenney/';
export const mirror='3694c6879e487c108f55677be7dd2ca75b07cc3b';
export const nameOf=path=>'kenney/'+path.toLowerCase().replace(/[^a-z0-9_./-]+/g,'-');
export const isKenney=name=>typeof name==='string' && name.length<=240 &&
  /^kenney\/(?:2d|ui|icons)\/(?:[a-z0-9_.-]+\/)+[a-z0-9_.-]+\.png$/.test(name) &&
  !name.split('/').some(p=>p==='.' || p==='..');
// Separate hash shards avoid parsing all 48k source paths to serve a single icon.
export function shard(name){
  let hash=2166136261;
  for(let i=0;i<name.length;i++)hash=Math.imul(hash^name.charCodeAt(i),16777619);
  return (hash&255).toString(16).padStart(2,'0');
}
export function fit(w,h){
  // At most 84k RGBA hex strings, including quotes and commas, fit in 1 MiB.
  const scale=Math.min(1,512/Math.max(w,h),Math.sqrt(84000/(w*h)));
  return {width:Math.max(1,Math.floor(w*scale)),height:Math.max(1,Math.floor(h*scale))};
}
export function classify(name){
  if(name.startsWith('kenney/icons/'))return 'icon';
  if(name.startsWith('kenney/ui/'))return 'ui';
  if(/\/pattern-pack/.test(name))return 'pattern';
  if(/\/(?:tile|terrain|ground|block)/.test(name))return 'tile';
  if(/\/(?:character|player|hero)/.test(name))return 'hero';
  if(/\/(?:animal|fish|monster|enem)/.test(name))return 'creature';
  if(/\/(?:car-|vehicle|ship|truck)/.test(name))return 'vehicle';
  if(/\/(?:particle|explosion|effect)/.test(name))return 'effect';
  return 'sprite';
}
function card([path,title,w,h]){
  const name=nameOf(path);
  const parts=path.split('/');
  return {
    name,slot:classify(name),title,pack:parts[1],kind:parts[0],frames:1,
    ...fit(w,h),sourceWidth:w,sourceHeight:h,
    get src(){return '/try/sprites/kenney.png?name='+encodeURIComponent(this.name);},
  };
}
const requests=new WeakMap();
export async function kenneyCatalog(send=fetch){
  if(requests.has(send))return requests.get(send);
  const pending=(async()=>{
    const response=await send(pathBase+'catalog.json',{mode:'same-origin',credentials:'omit',redirect:'error'});
    if(!response.ok)throw Error('Kenney index unavailable');
    const rows=await response.json();
    if(!Array.isArray(rows)||rows.length>50000)throw Error('Invalid Kenney index');
    const cards=[];
    for(let i=0;i<rows.length;i++){
      cards.push(card(rows[i]));
      if(i%2048===2047)await new Promise(resolve=>setTimeout(resolve,0));
    }
    return cards;
  })().catch(error=>{requests.delete(send);throw error;});
  requests.set(send,pending);
  return pending;
}
