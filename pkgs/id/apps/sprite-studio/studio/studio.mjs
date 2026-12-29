import {bulkImport,MAX_IMPORT} from './bulk.mjs';
import {kenneyCatalog} from '../../../../id-explorer/graph/kenney/catalog.mjs';
import {matches,searchWords,createCatalog} from '../../../../id-explorer/graph/sdk.mjs';
import {discussionURL} from '../../../../id-explorer/community/discussion.mjs';
import {readShelf,keepDrawing,deleteDrawing} from './shelf.mjs';
import {spriteAuthor,spriteLink,loadSprite,listSprites,publishSprite,referenceSprite,resolveCatalog} from '../../../../id-explorer/graph/sprites.mjs';
import {art,palettes} from '../../../packages/id-sprites/web/art.mjs';
import {Library,validate,verified,readURL,hashOf,diff,fileBytes,encode,frameIndex,sliceSheet,compatible} from '../../../packages/id-sprites/web/assets.mjs';
import {paint,paintAtlas,shade,effects,fromPixels,decodeImage} from '../../../packages/id-sprites/web/paint.mjs';
import {graphPlan,coreGraph,graphReader} from '../../../packages/id-sprites/web/graph.mjs';
import {openPack} from '../../../packages/id-sprites/tools/kenney/import-zip.mjs';

const $ = id=>document.getElementById(id);
const el = (tag,txt='')=>Object.assign(document.createElement(tag),{textContent:txt});
const option=(id,text,value=text)=>$(id).add(new Option(text,value));
const caption=s=>s.split('/').pop().replaceAll('-',' ').replace(/^./,s=>s.toUpperCase());
const lib = new Library({decodeImage});
const stock = [...art];
const demoPath = location;
const demoAssets = demoPath.pathname.endsWith('/try/sprites/') ? './assets/' : '../../../packages/id-sprites/tools/kenney/';
const saved = new Map();
const online=location.pathname==='/try/sprites/' &&
  document.body.hasAttribute('data-launchpad');
const initialLink=new URL(location.href).searchParams.get('sprite');
const ancestry=new Map();
let publishedId=null,parentId=null,selection=0,initialSelection=0;
if(online)for(const id of ['galleryBtn','share','home'])$(id).hidden=false;
const clone = obj=>structuredClone(obj);
const defaultInk = '#ffc94c';
const ZOOMS = [0.5, 0.75, 1, 1.5, 2, 3, 4];
let zoomIdx = 2;
const pixelCursor = { x: 0, y: 0, visible: false };
let brush='Pen', ink=defaultInk, playing=false, epoch=0, frame=0;
let base, sprite, sources, before=[], after=[], dirty=false, packs=[], pack, drag, dragFallback=null;
function clearDragFallback(){
  if(!dragFallback)return;
  const stopFallback=dragFallback;
  dragFallback=null;
  stopFallback();
}
function abortDrag(){
  if(!drag)return;
  const id=drag.id;
  drag=null;
  clearDragFallback();
  const c=$('draw');
  try{if(c.hasPointerCapture?.(id))c.releasePointerCapture?.(id);}catch{}
}

function say(text,bad=false) {
  const node=$('sharing').open ? $('sharingMsg') : $('gallery').open ? $('galleryMsg') :
    $('load').open ? $('loadmsg') : $('send').open ? $('sendmsg') : $('status');
  node.textContent=text;node.classList.toggle('error',bad);
}
function guard(fn) {
  return async e=>{try{await fn(e);}catch(error){say(error.message,true);}};
}
const on=(id,fn)=>$(id).onclick=guard(fn);
function freshName(s,prefix='user/') {
  const leaf=s.split('/').pop().replace(/[^a-zA-Z0-9._-]/g,'-').slice(0,100);
  const name=prefix+(!leaf||leaf==='.'||leaf==='..'?'sprite':leaf);
  if(!lib.entries.has(name))return name;
  let i=2;while(lib.entries.has(name+'-'+i))i++;
  return name+'-'+i;
}
function options(time=0) {
  return {theme:$('theme').value,effect:$('effect').value,time,shift:+$('shift').value};
}
function resetLook() {
  $('theme').value='grove';$('effect').value='natural';$('shift').value=0;$('degrees').textContent='0°';
}
function select(newBase, edited=newBase, indexes, parent=ancestry.get(newBase.name)??null, shared=false) {
  endDrag();
  if(dirty&&!confirm('Leave this edit? Save a copy first to keep it.'))return;
  abortDrag();
  base=newBase; sprite=clone(edited);
  parentId=parent;publishedId=shared?parent:null;
  const implicit=selection===0;
  if(selection++)address(publishedId);
  pendingParent=null;
  $('gallery').close();
  showRevision(publishedId);
  if(!implicit && online && !shared && !parent && stock.includes(newBase)){
    cacheSelected(newBase,edited===newBase);
  }
  $('removeLocal').hidden=saved.get(base.name)!==base;
  localPilot($('removeLocal').hidden?null:base.name);
  sources=indexes??sprite.frames.map((_,i)=>i);
  frame=0;before=[];after=[];dirty=false;
  pixelCursor.x=Math.floor(sprite.width/2);
  pixelCursor.y=Math.floor(sprite.height/2);
  resetLook();stop();refresh();
  $('title').textContent=caption(sprite.name);
  $('name').value=freshName(sprite.name);
  $('hint').textContent=base.name+' · '+base.slot+' slot';
  $('load').close();
  for(const b of $('grid').querySelectorAll('button'))b.classList.toggle('active',b.title===base.name);
  closeBank();
  say('Ready');
}
function localPilot(name){
  $('playLocal').hidden=!online||!name;
  $('playLocal').onclick=guard(()=>playInPacifism('localSprite',name));
}
function playInPacifism(type,name){
  if(!name||!online)return;
  endDrag();
  if(dirty&&!confirm('Leave this edit? Save a copy first to keep it.'))return;
  sessionStorage.setItem('id.studio.pilot.v1',name);
  location.assign('/try/player/?app=pacifism#'+type);
}
on('playPack',()=>playInPacifism('pack',$('packFilter').value));
let indexPromise, page=0, browsing=0, typing, picking=false;
const pageSize=24, picks=new Map(), labels=new WeakMap();
const pinnedKey='id.sprite-studio.packs.v1';
let pinned=new Set();
try{pinned=new Set(JSON.parse((globalThis.idSaveStorage??localStorage).getItem(pinnedKey)||'[]'));}catch{}
function expandBank(){ $('bank').classList.add('expanded'); }
function closeBank(){
  $('bank').classList.remove('expanded');
  if(innerWidth<=670 && scrollY>150)$('title').scrollIntoView({block:'start'});
}
function changeGroup(group,query='',slug=''){
  $('group').value=group;$('search').value=query;$('packFilter').value=slug;
  picks.clear();picking=false;
  expandBank();resetCatalog();
}
function inventory(){
  if(!indexPromise)indexPromise=kenneyCatalog().then(async entries=>{
    const groups=new Map();
    // Build once, in chunks so keyboard and drawing events stay responsive.
    for(let i=0;i<entries.length;i++){
      const item=entries[i],slug=item.name.split('/')[2];
      if(!groups.has(slug))groups.set(slug,{slug,title:item.pack,items:[]});
      groups.get(slug).items.push(item);
      labels.set(item,[item.name,item.title,item.slot,item.pack].join(' ').toLowerCase().replace(/[-_./]+/g,' '));
      if(i%2048===2047)await new Promise(resolve=>setTimeout(resolve,0));
    }
    const options=[...groups.values()].sort((a,b)=>a.title.localeCompare(b.title));
    for(const p of options)option('packFilter',p.title+' ('+p.items.length+')',p.slug);
    return {groups,entries};
  }).catch(err=>{indexPromise=null;throw err;});
  return indexPromise;
}
function resetCatalog(){clearTimeout(typing);page=0;browse();}
function rangeMenu(id,items){
  const input=$(id);
  input.replaceChildren();
  input.hidden=items.length<=MAX_IMPORT;
  if(input.hidden)return;
  for(let start=0;start<items.length;start+=MAX_IMPORT)
    option(id,'Images '+(start+1)+'–'+Math.min(start+MAX_IMPORT,items.length)+' of '+items.length,start);
}
function batchItems(id,items){
  const first=+$(id).value;
  return items.slice(first,first+MAX_IMPORT);
}
function choosePack(slug){
  changeGroup('external','',slug);
}
function directory(groups){
  const list=new Map(packs.map(pack=>[pack.slug,{...pack,items:[]}]));
  for(const [slug,group] of groups)list.set(slug,{...list.get(slug),...group});
  const town=list.get('tiny-town');
  if(town&&!town.items.length)town.items=stock.filter(s=>s.name.startsWith('kenney/tiny-town/'));
  return [...list.values()].sort((a,b)=>Number(!!b.items.length)-Number(!!a.items.length)||a.title.localeCompare(b.title));
}

// A page owns one bounded preview queue. Discard pending loads on navigation,
// retry transient failures once, then offer a retry for just the failed tiles.
function previews(token){
  const jobs=[],failed=[];
  let running=0;
  const retry=$('retry');
  function pump(){
    if(token!==browsing)return;
    while(running<5&&jobs.length){
      const job=jobs.shift(),{pic,note,src}=job;
      running++;pic.dataset.state='loading';pic.hidden=false;note.hidden=true;
      pic.onload=()=>finish(true);
      pic.onerror=()=>finish(false);
      pic.src=src;
      function finish(ok){
        if(token!==browsing)return;
        pic.onload=pic.onerror=null;
        running--;
        if(!ok&&!job.attempt++){
          setTimeout(()=>{jobs.push(job);pump();},400);
        }else if(!ok){
          failed.push(job);
          pic.hidden=true;note.hidden=false;
          retry.hidden=false;retry.textContent='Retry previews ('+failed.length+')';
        }else delete pic.dataset.state;
        pump();
      }
    }
  }
  retry.onclick=()=>{
    retry.hidden=true;
    for(const job of failed.splice(0)){job.attempt=0;jobs.push(job);}
    pump();
  };
  function append(parent,item){
    if(!item.src){const canvas=el('canvas');paint(canvas,item);parent.append(canvas);return;}
    const pic=el('img'),note=el('small','No preview');
    note.className='missing';note.hidden=true;
    pic.alt='';pic.loading='lazy';pic.decoding='async';pic.referrerPolicy='no-referrer';
    parent.append(pic,note);
    jobs.push({pic,note,src:item.src,attempt:0});
  }
  return {append,pump};
}

const graphKey=/^content\/raw-blake3-256\.[a-f0-9]{64}$/i;
const shaKey=/^(?:sha256:)?([a-f0-9]{64})$/i;
function browse(){
  const token=++browsing;
  const group=$('group').value,query=$('search').value.trim().toLowerCase();
  const words=searchWords(query);
  const slug=$('packFilter').value, listing=group==='packs'||group==='pinned';
  const grid=$('grid');
  for(const pic of grid.querySelectorAll('img[data-state]'))pic.removeAttribute('src');
  grid.replaceChildren();
  $('resetSearch').hidden=!query&&!slug&&group==='all';
  for(const id of ['bulkTools','choices','packTools','playPack','packFilter','retry','pages'])$(id).hidden=true;
  $('caption').textContent='';
  // Revisions are looked up directly, outside the name and tag index.
  // Wait for an explicit tap or Enter before making any graph request.
  const byId=graphKey.test(query);
  if((byId&&online&&group!=='saved')||shaKey.test(query)){
    $('count').textContent=byId?'Graph ID':'SHA-256';
    $('caption').textContent='Tap to open or press Enter.';
    const row=el('div'),button=el('button',byId?'Open graph sprite':'Look up SHA-256');
    row.className='pack';
    button.type='button';
    button.onclick=guard(async()=>{
      if(token!==browsing||$('search').value.trim().toLowerCase()!==query)return;
      button.disabled=true;
      try{await openSearch();}
      catch(error){
        if(token===browsing)$('caption').textContent=error.message;
      }finally{button.disabled=false;}
    });
    row.append(button);grid.append(row);
    return;
  }
  const local=listing||group==='external'||slug?[]:(
    group==='saved'?[...saved.values()]:group==='all'?[...saved.values(),...stock]:
      stock.filter(s=>s.name.startsWith(group+'/'))).filter(s=>matches(s,words));
  const include=online&&(listing||group==='external'||group==='all');
  if(!include){render([],new Map());return;}
  $('count').textContent='Searching…';
  inventory().then(({entries,groups})=>{
    if(token!==browsing)return;
    render(entries,groups);
  }).catch(()=>{
    if(token!==browsing)return;
    render([],new Map());
    $('caption').textContent='Catalog unavailable. You can still import a ZIP or use included artwork.';
    $('retry').hidden=false;$('retry').textContent='Retry catalog';$('retry').onclick=browse;
  });

  function render(entries,groups){
    const previewsForPage=previews(token);
    const current=groups.get(slug);
    const candidates=current?.items??entries;
    const remote=listing?[]:!words.length?candidates:candidates.filter(item=>{
      const label=labels.get(item);
      return words.every(term=>label.includes(term));
    });
    const packsOnly=listing||(group==='all'&&query&&!local.length&&!remote.length);
    const collections=packsOnly?directory(groups).filter(p=>
      (group!=='pinned'||pinned.has(p.slug))&&matches(p,words)):[];
    const total=packsOnly?collections.length:local.length+remote.length;
    const size=include||group==='saved'||packsOnly?pageSize:Math.max(total,1);
    const n=Math.max(1,Math.ceil(total/size));
    page=Math.min(page,n-1);
    const start=page*size,offset=Math.max(0,start-local.length);
    const localPage=local.slice(start,start+size);
    const remotePage=remote.slice(offset,offset+size-localPage.length);
    $('count').textContent=total.toLocaleString()+(packsOnly?' packs':' sprites');
    $('pages').hidden=n<2;
    $('catalogPrev').disabled=!page;$('catalogNext').disabled=page+1>=n;
    $('pageNumber').textContent=(page+1).toLocaleString()+' / '+n.toLocaleString();
    $('packFilter').hidden=!groups.size||listing;
    $('packTools').hidden=!current;
    $('playPack').hidden=!current;
    $('pinPack').ariaPressed=String(pinned.has(slug));
    $('pinPack').textContent=pinned.has(slug)?'✓ My packs':'+ My packs';
    $('caption').textContent=packsOnly?'Tap a pack to browse its images.':
      current?'My packs saves an online shortcut. Add images to keep local copies.':
      'Tap a sprite to edit it.';
    if(packsOnly)for(const p of collections.slice(start,start+size))packCard(p);
    else for(const s of localPage.concat(remotePage))card(s);
    if(!total)grid.append(el('small',group==='pinned'&&!pinned.size?
      'Open a pack and tap + My packs to keep it here.':'No matches. Try fewer words or reset the filters.'));
    grid.scrollTop=0;
    previewsForPage.pump();
    $('bulkTools').hidden=!remotePage.length&&!picking;
    $('selectMany').onclick=()=>{picking=!picking;picks.clear();updateChoices();};
    $('pickPage').onclick=()=>{
      const all=remotePage.every(item=>picks.has(item.name));
      for(const s of remotePage)if(all)picks.delete(s.name);else if(picks.size<MAX_IMPORT)picks.set(s.name,s);
      updateChoices();
    };
    $('copyPicks').onclick=guard(()=>addCopies({catalog:[...picks.values()]},slug));
    $('addPack').onclick=guard(()=>addCopies({catalog:batchItems('ranges',remote)},slug));
    rangeMenu('ranges',current?remote:[]);
    updateChoices();

    function updateChoices(){
      $('selectMany').ariaPressed=String(picking);
      $('selectMany').textContent=picking?'Cancel':'Select';
      $('choices').hidden=!picking;
      $('pickPage').disabled=!remotePage.length;
      $('pickPage').textContent=remotePage.every(s=>picks.has(s.name))?'Clear page':'Select page';
      $('copyPicks').textContent='Add '+picks.size;
      $('copyPicks').disabled=!picks.size;
      $('addPack').hidden=picking||!current||!remote.length;
      $('ranges').hidden=picking||!current||remote.length<=MAX_IMPORT;
      $('addPack').textContent=remote.length>MAX_IMPORT?'Add range':
        (words.length?'Add matches':'Add pack')+' ('+remote.length+')';
      for(const button of grid.querySelectorAll('button[title]')){
        const eligible=button.hasAttribute('data-catalog');
        button.disabled=picking&&(!eligible||picks.size>=MAX_IMPORT&&!picks.has(button.title));
        if(picking&&eligible)button.ariaPressed=String(picks.has(button.title));
        else button.removeAttribute('aria-pressed');
      }
    }
    function packCard(p){
      const row=el('div');row.className='pack';
      const b=el('button'),title=el('strong',p.title);
      b.dataset.pack=p.slug;
      if(p.items.length){
        previewsForPage.append(b,p.items[0]);
        title.append(el('small',p.items.length.toLocaleString()+' images →'));
        b.onclick=()=>p.items[0].src?choosePack(p.slug):changeGroup('kenney');
      }else{
        title.append(el('small','Import ZIP…'));
        b.onclick=()=>$('import').click();
      }
      b.append(title);row.append(b);
      if(p.url){
        const link=el('a','↗');
        link.href='https://kenney.nl/assets/'+encodeURIComponent(p.slug);
        link.target='_blank';link.rel='noopener noreferrer';link.ariaLabel='Get '+p.title+' from Kenney';
        row.append(link);
      }
      grid.append(row);
    }
    function card(s){
      const b=el('button');
      b.title=s.name;b.setAttribute('aria-label',s.name);b.classList.toggle('active',s.name===base?.name);
      if(s.src)b.dataset.catalog='';
      previewsForPage.append(b,s);
      b.append(el('span',caption(s.name).replace(/\.png$/i,'')));
      b.onclick=guard(async()=>{
        if(picking){
          if(picks.has(s.name))picks.delete(s.name);else picks.set(s.name,s);
          updateChoices();return;
        }
        if(!s.src){select(s);return;}
        b.disabled=true;
        const previous=selection;
        $('caption').textContent='Opening '+s.name+'…';
        try{
          const {sprite:entry,id}=await resolveCatalog(s.name);
          if(previous!==selection||token!==browsing)return;
          select(entry,entry,undefined,id,true);
          $('caption').textContent=s.name;
        }catch(error){
          if(token===browsing)$('caption').textContent=error.message;
          throw error;
        }finally{b.disabled=false;}
      });
      grid.append(b);
    }
  }
}
on('pinPack',()=>{
  const slug=$('packFilter').value,next=new Set(pinned);
  if(next.has(slug))next.delete(slug);else next.add(slug);
  try{(globalThis.idSaveStorage??localStorage).setItem(pinnedKey,JSON.stringify([...next]));}
  catch{$('caption').textContent='Unable to save pack shortcuts on this device.';return;}
  pinned=next;
  $('pinPack').ariaPressed=String(pinned.has(slug));
  $('pinPack').textContent=pinned.has(slug)?'✓ My packs':'+ My packs';
  $('caption').textContent=pinned.has(slug)?'Saved in My packs. Images need a connection until you add them.':'Removed from My packs.';
});
on('clearPack',()=>changeGroup('external',$('search').value));
on('catalogPrev',()=>{if(page>0)page--;browse();});
on('catalogNext',()=>{page++;browse();});
on('resetSearch',()=>changeGroup('all'));
on('packMode',()=>changeGroup('packs',$('search').value));
on('bankjump',event=>{event.preventDefault();expandBank();$('bank').scrollIntoView();$('search').focus();});
on('closeBank',closeBank);
on('onlinePacks',()=>{$('load').close();changeGroup('packs');$('bank').scrollIntoView();});
$('packFilter').onchange=()=>{
  const slug=$('packFilter').value;
  if(slug)choosePack(slug);else changeGroup('external',$('search').value);
};
function showRevision(id){
  $('assetRef').hidden=!id;
  $('assetID').value=id||'';
  $('discuss').hidden=!id;
  $('pilot').hidden=!id||!isPilot(sprite);
  if(id){
    $('discuss').href=discussionURL(id);
    $('pilot').href=spriteLink(id,true);
  }
}
on('copyID',async()=>{
  $('assetID').select();
  try{await navigator.clipboard.writeText($('assetID').value);say('Graph ID copied');}
  catch{say('Select Copy on the highlighted ID.');}
});
let pendingParent=null, editGeneration=0;
function cacheSelected(entry,untouched){
  const at=selection,version=editGeneration;
  pendingParent=referenceSprite(entry.name).then(id=>{
    if(selection!==at)return;
    parentId=id;
    if(untouched&&version===editGeneration){
      publishedId=id;showRevision(id);address(id);
    }
  }).catch(error=>{
    if(selection===at)$('caption').textContent='Editing offline. '+error.message;
  });
}
function snapshot(){return {sprite:clone(sprite),sources:[...sources],frame};}
function invalidate(){
  editGeneration++;
  localPilot(null);
  if(publishedId){publishedId=null;showRevision(null);address(null);}
  dirty=true;
}
function checkpoint(){
  before.push(snapshot());after=[];
  if(before.length>Math.min(32,Math.floor(1600000/(sprite.width*sprite.height*sprite.frames.length))))before.shift();
  $('undo').disabled=!before.length;$('redo').disabled=!after.length;
  invalidate();
}
function restore(from,to){
  if(!from.length)return;
  abortDrag();stop();to.push(snapshot());({sprite,sources,frame}=from.pop());invalidate();refresh();say('Edit restored');
}
function updatePixelCursor(){
  if(!sprite)return;
  const {width,height}=sprite;
  pixelCursor.x=Math.max(0,Math.min(width-1,pixelCursor.x));
  pixelCursor.y=Math.max(0,Math.min(height-1,pixelCursor.y));
  const box=$('pixelCursor');
  if(!box)return;
  box.hidden=!pixelCursor.visible||playing;
  box.style.left=(pixelCursor.x/width*100)+'%';
  box.style.top=(pixelCursor.y/height*100)+'%';
  box.style.width=(100/width)+'%';
  box.style.height=(100/height)+'%';
}
function view(){
  const {width,height}=sprite;
  paint($('draw'),sprite,frame);
  const onion=$('onion').ariaPressed==='true' && frame>0 && !playing;
  $('ghost').hidden=!onion;if(onion)paint($('ghost'),sprite,frame-1);
  $('lines').hidden=$('linesBtn').ariaPressed!=='true' || width>96 || height>96 || playing;
  $('lines').style.backgroundSize=(100/width)+'% '+(100/height)+'%';
  const zoom=ZOOMS[zoomIdx];
  const baseWidth='min(100%, '+Math.min(62,51*width/height)+'dvh)';
  $('stage').style.aspectRatio=width+'/'+height;
  $('stage').style.width=zoom===1?baseWidth:'calc('+baseWidth+' * '+zoom+')';
  $('zoomLevel').textContent=Math.round(zoom*100)+'%';
  $('zoomOut').disabled=zoomIdx===0;
  $('zoomIn').disabled=zoomIdx===ZOOMS.length-1;
  updatePixelCursor();
  $('pos').textContent=(frame+1)+' / '+sprite.frames.length;
  $('ms').value=sprite.frames[frame].ms;
  for(const [i,b] of [...$('film').children].entries())b.classList.toggle('active',i===frame);
  $('left').disabled=frame===0;$('right').disabled=frame===sprite.frames.length-1;
}
function refresh(){
  $('film').replaceChildren();
  sprite.frames.forEach(({ms},i)=>{
    const b=el('button'),pic=el('canvas');
    b.title='Frame '+(i+1);paint(pic,sprite,i);b.append(pic,el('span',ms+' ms'));
    b.onclick=()=>{endDrag();stop();frame=i;view();};$('film').append(b);
  });
  $('undo').disabled=!before.length;$('redo').disabled=!after.length;
  $('del').disabled=sprite.frames.length===1;
  $('dim').textContent=sprite.width+' × '+sprite.height+' px · '+sprite.frames.length+' frames';
  $('length').textContent=sprite.frames.reduce((n,f)=>n+f.ms,0)+' ms';
  $('swap').replaceChildren();option('swap','Current edit','');
  for(const other of lib.entries.values())if(compatible(sprite,other))option('swap',other.name,other.name);
  $('applySwap').disabled=true;
  view();
}
function stop(){
  playing=false;$('play').textContent='▶ Play';
  if(sprite)view();
}
on('undo',()=>restore(before,after));on('redo',()=>restore(after,before));
on('play',()=>{
  endDrag();
  if(playing){stop();return;}
  playing=true;epoch=performance.now()-sprite.frames.slice(0,frame).reduce((sum,f)=>sum+f.ms,0);
  $('play').textContent='Ⅱ Pause';view();
});
function edit(fn){
  abortDrag();stop();checkpoint();fn();refresh();say('Editing');
}
function insert(blank){
  if(sprite.frames.length>=120 || sprite.width*sprite.height*(sprite.frames.length+1)>600000)
    throw Error('Frame limit reached');
  edit(()=>{
    const cel=clone(sprite.frames[frame]);
    if(blank)cel.pixels.fill('');
    sprite.frames.splice(frame+1,0,cel);sources.splice(frame+1,0,sources[frame]);frame++;
  });
}
on('copy',()=>insert(false));on('blank',()=>insert(true));
on('del',()=>edit(()=>{sprite.frames.splice(frame,1);sources.splice(frame,1);frame=Math.max(0,frame-1);}));
function move(n){edit(()=>{for(const list of [sprite.frames,sources])[list[frame],list[frame+n]]=[list[frame+n],list[frame]];frame+=n;});}
on('left',()=>move(-1));on('right',()=>move(1));
$('ms').onchange=()=>{
  const text=String($('ms').value??'').trim();
  const raw=text?Number(text):NaN;
  if(!Number.isFinite(raw)){$('ms').value=sprite.frames[frame].ms;return;}
  const v=Math.max(20,Math.min(10000,Math.round(raw)));
  edit(()=>sprite.frames[frame].ms=v);
};
on('clear',()=>edit(()=>sprite.frames[frame].pixels.fill('')));
on('mirror',()=>edit(()=>{
  const {width:w}=sprite,p=sprite.frames[frame].pixels;
  sprite.frames[frame].pixels=p.map((_,i)=>p[i-i%w+w-1-i%w]);
}));
for(const id of ['linesBtn','onion'])on(id,()=>{$(id).ariaPressed=String($(id).ariaPressed!=='true');view();});
function tool(name){
  endDrag();
  brush=name;
  for(const b of document.querySelectorAll('[data-tool]'))b.ariaPressed=String(b.dataset.tool===name);
  $('cursorAct').textContent=name==='Pen'?'Paint':name;
}
for(const b of document.querySelectorAll('[data-tool]'))b.onclick=()=>tool(b.dataset.tool);
function setZoom(nextIdx){
  zoomIdx=Math.max(0,Math.min(ZOOMS.length-1,nextIdx));
  if(sprite)view();
}
on('zoomOut',()=>setZoom(zoomIdx-1));
on('zoomIn',()=>setZoom(zoomIdx+1));
function movePixelCursor(dx,dy){
  if(!sprite)return;
  pixelCursor.visible=true;
  $('cursorToggle').ariaPressed='true';
  $('pixelPad').hidden=false;
  pixelCursor.x=Math.max(0,Math.min(sprite.width-1,pixelCursor.x+dx));
  pixelCursor.y=Math.max(0,Math.min(sprite.height-1,pixelCursor.y+dy));
  $('xy').textContent=pixelCursor.x+', '+pixelCursor.y;
  updatePixelCursor();
}
function applyBrushAt(x,y){
  if(!sprite)return;
  stop();
  const w=sprite.width,i=y*w+x,p=sprite.frames[frame].pixels;
  if(brush==='Pick'){setInk(p[i]);return;}
  if(brush==='Fill'){
    const target=p[i];if(target===ink)return;
    edit(()=>{
      const q=[i];p[i]=ink;
      while(q.length){
        const j=q.pop();
        for(const k of [j-w,j+w,j%w?j-1:-1,j%w===w-1?-1:j+1]){
          if(p[k]===target){p[k]=ink;q.push(k);}
        }
      }
    });
    return;
  }
  edit(()=>{
    sprite.frames[frame].pixels[i]=brush==='Erase'?'':ink;
  });
}
on('cursorToggle',()=>{
  pixelCursor.visible=!pixelCursor.visible;
  $('cursorToggle').ariaPressed=String(pixelCursor.visible);
  $('pixelPad').hidden=!pixelCursor.visible;
  if(pixelCursor.visible && sprite)$('xy').textContent=pixelCursor.x+', '+pixelCursor.y;
  updatePixelCursor();
});
on('cursorUp',()=>movePixelCursor(0,-1));
on('cursorLeft',()=>movePixelCursor(-1,0));
on('cursorDown',()=>movePixelCursor(0,1));
on('cursorRight',()=>movePixelCursor(1,0));
on('cursorAct',()=>{
  if(!sprite)return;
  pixelCursor.visible=true;
  updatePixelCursor();
  applyBrushAt(pixelCursor.x,pixelCursor.y);
});
function setInk(color){
  if(!color){tool('Erase');return;}
  ink=color;$('hex').textContent=color;$('color').value=color.slice(0,7);tool('Pen');
  for(const b of $('palette').children)b.classList.toggle('active',b.title===color);
}
for(const color of palettes.grove) {
  const b=el('button');b.style.background=color;b.title=color;
  b.setAttribute('aria-label','Ink '+color);b.onclick=()=>setInk(color);$('palette').append(b);
}
$('color').oninput=()=>setInk($('color').value);
function point(e){
  if(!sprite)return null;
  const r=$('draw').getBoundingClientRect(),{width:w,height:h}=sprite;
  if(!Number.isFinite(r.width)||r.width<=0||!Number.isFinite(r.height)||r.height<=0||!(w>0)||!(h>0))return null;
  if(!Number.isFinite(e.clientX)||!Number.isFinite(e.clientY)||!Number.isFinite(r.left)||!Number.isFinite(r.top))return null;
  const x=Math.max(0,Math.min(w-1,Math.floor((e.clientX-r.left)/r.width*w)));
  const y=Math.max(0,Math.min(h-1,Math.floor((e.clientY-r.top)/r.height*h)));
  pixelCursor.x=x;
  pixelCursor.y=y;
  if(pixelCursor.visible)updatePixelCursor();
  $('xy').textContent=x+', '+y;
  return {x,y};
}
const canvas=$('draw');
canvas.onpointerdown=e=>{
  if(drag || !e.isPrimary || (e.button!==undefined && e.button!==0))return;
  const pt=point(e);if(!pt)return;
  e.preventDefault();stop();
  const {x,y}=pt,w=sprite.width,i=y*w+x,p=sprite.frames[frame].pixels;
  if(brush==='Pick'){setInk(p[i]);return;}
  if(brush==='Fill'){
    const target=p[i];if(target===ink)return;
    edit(()=>{
      const q=[i];p[i]=ink;
      while(q.length){
        const j=q.pop();
        for(const k of [j-w,j+w,j%w?j-1:-1,j%w===w-1?-1:j+1]){
          if(p[k]===target){p[k]=ink;q.push(k);}
        }
      }
    });
    return;
  }
  let captured=false;
  if(typeof canvas.setPointerCapture==='function'){
    try{canvas.setPointerCapture(e.pointerId);captured=true;}catch{}
  }
  checkpoint();
  drag={x,y,id:e.pointerId};
  if(!captured){
    const host=typeof window!=='undefined'?window:globalThis;
    if(typeof host?.addEventListener==='function'){
      host.addEventListener('pointerup',endDrag);
      host.addEventListener('pointercancel',endDrag);
      dragFallback=()=>{
        host.removeEventListener?.('pointerup',endDrag);
        host.removeEventListener?.('pointercancel',endDrag);
      };
    }
  }
  p[i]=brush==='Erase'?'':ink;view();
};
canvas.onpointermove=e=>{
  if(drag&&drag.id!==e.pointerId)return;
  const pt=point(e);
  if(!pt||!drag)return;
  const {x,y}=pt;
  const dx=x-drag.x,dy=y-drag.y,n=Math.max(Math.abs(dx),Math.abs(dy));
  for(let step=1;step<=n;step++){
    const i=Math.round(drag.y+dy*step/n)*sprite.width+Math.round(drag.x+dx*step/n);
    sprite.frames[frame].pixels[i]=brush==='Erase'?'':ink;
  }
  drag.x=x;drag.y=y;view();
};
function endDrag(e){
  if(!drag)return;
  if(e&&e.pointerId!==undefined&&drag.id!==e.pointerId)return;
  const id=drag.id;
  drag=null;
  clearDragFallback();
  try{if(canvas.hasPointerCapture?.(id))canvas.releasePointerCapture?.(id);}catch{}
  refresh();say('Editing');
}
canvas.onpointerup=endDrag;
canvas.onpointercancel=endDrag;
canvas.onlostpointercapture=endDrag;
if(typeof window!=='undefined'&&typeof window.addEventListener==='function'){
  window.addEventListener('blur',()=>endDrag());
  window.addEventListener('pagehide',()=>endDrag());
}
document.addEventListener('visibilitychange',()=>{if(document.hidden)endDrag();});
document.addEventListener('keydown',e=>{
  const target=e.target,tag=target?.tagName||'';
  if(document.querySelector('dialog[open]') || /^(INPUT|SELECT|TEXTAREA)$/i.test(tag) || Boolean(target?.isContentEditable))return;
  if(e.ctrlKey||e.metaKey){
    const k=e.key.toLowerCase();
    if(k==='z'||k==='y'){e.preventDefault();$(e.shiftKey||k==='y'?'redo':'undo').click();}
  }else if(e.key===' '&&tag.toUpperCase()!=='BUTTON'){e.preventDefault();$('play').click();}
});
$('shift').oninput=()=>$('degrees').textContent=$('shift').value+'°';
$('swap').onchange=()=>$('applySwap').disabled=!$('swap').value;
on('applySwap',()=>{
  if(!$('swap').value)return;
  const s=lib.get($('swap').value);
  if(!compatible(sprite,s))throw Error('Choose a compatible swap');
  edit(()=>{sprite.frames=clone(s.frames);});
});
on('bake',()=>edit(()=>{
  let t=0;
  sprite.frames=sprite.frames.map(({ms},i)=>{
    const pixels=fromPixels(shade(sprite,i,options(t)));t+=ms;return {ms,pixels};
  });
  resetLook();
}));
const temp=el('canvas'),ctx=$('preview').getContext('2d');
ctx.imageSmoothingEnabled=false;
function scene(time){
  const target=$('swap').value ? lib.get($('swap').value):sprite;
  const i=frameIndex(target,time), p=palettes[$('theme').value];
  const rect=(x,y,w,h,c)=>{ctx.fillStyle=p[c];ctx.fillRect(x,y,w,h);};
  rect(0,0,128,66,18);
  for(let x=0;x<128;x+=2){
    const y=Math.round(30+6*Math.sin(x/12)+3*Math.cos(x/5));
    rect(x,y,2,66-y,14);
    if(x%10===0)rect(x,(x*x+7)%22,1,1,21);
  }
  rect(0,51,128,15,15);rect(0,51,128,2,16);
  for(let x=0;x<128;x+=5)rect(x,54+x*x%11,2,1,14);
  function stamp(name,x,y,size){
    const s=lib.entries.get(name);
    if(s){paint(temp,s,frameIndex(s,time),{theme:$('theme').value});ctx.drawImage(temp,x,y,size,size);}
  }
  stamp('tree/pine',-5,5,48);stamp('tree/oak',88,9,44);
  paint(temp,target,i,options(time));
  if(['pattern','terrain','path'].includes(target.name.split('/')[0])){
    for(let x=0;x<128;x+=32)for(let y=0;y<66;y+=32)ctx.drawImage(temp,x,y,32,32);
  }else{
    const scale=Math.min(56/target.width,48/target.height),w=Math.round(scale*target.width),h=Math.round(scale*target.height);
    rect(48,54,32,3,14);ctx.drawImage(temp,64-Math.floor(w/2),56-h,w,h);
  }
}
let last=-100;
function animate(time){
  if(time-last>=32){
    if(playing){
      const next=frameIndex(sprite,time-epoch);
      if(next!==frame){frame=next;view();}
    }
    scene(time);last=time;
  }
  requestAnimationFrame(animate);
}

function exportSprite(){
  return validate({...sprite,name:$('name').value.trim()});
}
function download(name,bytes,type='application/json'){
  const a=el('a'), url=URL.createObjectURL(new Blob([bytes],{type}));
  a.download=name.replaceAll('/','-');a.href=url;a.click();
  setTimeout(()=>URL.revokeObjectURL(url),15000);
}
function png(sheet) {
  const count=sheet?sprite.frames.length:1;
  const cols=Math.min(count,Math.floor(8192/sprite.width));
  const c=el('canvas');c.width=cols*sprite.width;c.height=Math.ceil(count/cols)*sprite.height;
  const ctx=c.getContext('2d');let time=0;
  for(let i=0;i<count;i++){
    paint(temp,sprite,sheet?i:frame,options(time));time+=sprite.frames[i].ms;
    ctx.drawImage(temp,i%cols*sprite.width,Math.floor(i/cols)*sprite.height);
  }
  c.toBlob(blob=>download(sprite.name+(sheet?'-sheet':'-frame')+'.png',blob,'image/png'));
}
on('export',async()=>{
  endDrag();
  $('sendmsg').textContent='';$('hash').textContent='';
  $('atlasGroup').replaceChildren();
  option('atlasGroup','All originals','all');
  if(base.tileset)option('atlasGroup',caption(base.tileset)+' · all 16 masks','tiles');
  $('send').showModal();
  $('hash').textContent='Base · '+base.name+' · sha256:'+await hashOf(base);
});
on('full',()=>{const s=exportSprite();download(s.name+'.json',encode(s));});
on('patch',async()=>{
  const p=await diff(base,sprite,sources);
  const native=art.includes(base)&&p.frames.length<=10&&p.frames.every(f=>f.edits.every(e=>Number.isInteger(e[1])));
  say(native?'IDSP1 · indexed inks, ready for the Roc editor':'IDSP1 · use this patch with its base in the web editor or generator');
  download(sprite.name+'.idsp.json',JSON.stringify(p));
});
on('sheet',()=>png(true));on('still',()=>png(false));
on('plan',async()=>{
  const s=exportSprite();download(s.name+'.graph.json',JSON.stringify(await graphPlan(s.name,encode(s)),null,2));
  say('Proposal downloaded. No graph was changed.');
});
function atlas(png) {
  const tile=base.tileset;
  const selected=$('atlasGroup').value==='tiles' && tile
    ? art.filter(a=>a.tileset===tile).sort((a,b)=>a.mask-b.mask) : art;
  const {layout,sheet}=paintAtlas(selected,$('theme').value,selected===art?32:4);
  const label='id-'+(selected===art?'originals':tile)+'-'+layout.theme;
  if(png)sheet.toBlob(blob=>download(label+'.png',blob,'image/png'));
  else download(label+'.atlas.json',JSON.stringify({...layout,image:label+'.png'}));
}
on('atlasPng',()=>atlas(true));
on('atlasMap',()=>atlas(false));
on('pack',()=>download('id-originals.json',JSON.stringify(art)));
on('save',async()=>{
  endDrag();
  const label=prompt(globalThis.idSaveStorage?'Save a private copy as':'Save a local copy as',freshName(sprite.name));
  if(!label)return;
  const s=validate({...sprite,name:label.trim()});
  if(lib.entries.has(s.name))throw Error('Choose a fresh name');
  const item=JSON.parse(new TextDecoder().decode(encode(s)));
  const at=selection,edit=editGeneration;
  await pendingParent;
  if(selection!==at||edit!==editGeneration)throw Error('Drawing changed. Please save again.');
  await keepDrawing(item,parentId);
  ancestry.set(item.name,parentId);
  saved.set(item.name,await lib.add(item));dirty=false;
  localPilot(item.name);
  changeGroup('saved');refresh();say('Saved '+item.name);
});
on('new',()=>{
  const scout=lib.get('hero/scout');
  select(scout,{...scout,name:freshName('blank'),frames:[{ms:110,pixels:Array(576).fill('')}]},[0]);
});
on('basefile',()=>download(base.name+'.base.json',encode(base)));
on('import',()=>{endDrag();$('loadmsg').textContent='';$('load').showModal();});
for(const b of document.querySelectorAll('[data-close]'))b.onclick=()=>b.closest('dialog').close();
const pin=()=>$('pin').value.trim();
async function loadBytes(key,filename='asset',nested=false){
  const name=freshName(filename.replace(/\.[^.]+$/,''));
  const isDoc=[123,32,10,13,9].includes(key[0]);
  if(isDoc){
    const data=JSON.parse(new TextDecoder().decode(key));
    if(data.operations){
      if(nested)throw Error('Nested graph proposals are unsupported');
      const read=graphReader(data),payload=await read(data.operations[0].label);
      return loadBytes(payload,filename.replace(/\.graph$/,''),true);
    }
    if(data.v==='IDSP1'){
      const s=await lib.resolve({source:'bytes',key,pin:pin(),name});
      select(lib.get(data.base),s,data.frames.map(f=>f.source));return;
    }
  }
  const raw=await lib.resolve({source:'bytes',key,pin:pin(),slot:$('slot').value});
  // Keep names from exported JSON, so a subsequent base-relative edit can be resolved.
  const s=isDoc ? raw : {...raw,name};
  const loaded=await lib.add(s);
  select(loaded);
}
// Keep the original single-file picker usable in older Android shells.
const oldPicker=/IDLaunchpadAndroid\//.test(navigator.userAgent)&&!/IDMultiPick\//.test(navigator.userAgent);
if(oldPicker){
  $('file').multiple=false;
  $('fileLabel').textContent='Choose an image, ZIP or sprite file';
  $('fileHint').textContent='Use Open ZIP for several images at once on this version of Launchpad.';
}
$('folderButton').hidden=oldPicker||!('webkitdirectory' in $('folder'));
on('folderButton',()=>$('folder').click());
on('zipButton',()=>$('zip').click());
let controller;
function cancelBatch(){
  if(!controller)return;
  controller.abort();
  $('cancelBatch').disabled=true;
  $('batchStatus').textContent='Canceling…';
}
on('cancelBatch',cancelBatch);
$('batch').oncancel=e=>{if(controller){e.preventDefault();cancelBatch();}};
on('doneBatch',()=>$('batch').close());
on('viewSaved',()=>{
  $('batch').close();$('load').close();changeGroup('saved');$('bank').scrollIntoView();
});
async function addCopies(source,folder=''){
  if(controller)return;
  controller=new AbortController();
  $('batchTitle').textContent='Adding to My sprites';
  $('batchStatus').textContent='Preparing images…';
  $('batchErrors').textContent='';
  $('progress').removeAttribute('value');
  $('progress').hidden=$('cancelBatch').hidden=$('cancelBatch').disabled=false;
  $('doneBatch').hidden=$('viewSaved').hidden=true;
  $('batch').showModal();
  const slug=folder.toLowerCase().replace(/[^a-z0-9]+/g,'-').replace(/^-|-$/g,'').slice(0,80);
  try{
    const result=await bulkImport(source,{
      library:lib,slot:$('slot').value,pin:Array.isArray(source)?pin():'',signal:controller.signal,
      freshName:name=>freshName(name,slug?'user/'+slug+'/':'user/'),
      async save(item,filename,parent){
        await keepDrawing(item,parent);
        ancestry.set(item.name,parent);
        saved.set(item.name,await lib.add(item));
        picks.delete(filename);
      },
      onProgress({done,total,name,failed}){
        $('progress').max=total;$('progress').value=done;
        $('batchStatus').textContent=done+' / '+total+' · '+name+(failed?' · '+failed+' failed':'');
      },
    });
    $('batchTitle').textContent=result.canceled?'Import canceled':result.saved?'Saved on this device':'No images added';
    $('batchStatus').textContent=result.saved+' of '+result.total+' added to My sprites'+(result.failed?' · '+result.failed+' failed':'');
    $('batchErrors').textContent=result.errors.join('\n');
    $('viewSaved').hidden=!result.saved;
    if(result.saved){
      if(!picks.size)picking=false;
      refresh();browse();
    }
  }catch(error){
    $('batchTitle').textContent='Could not finish import';
    $('batchStatus').textContent=error.message;
  }finally{
    controller=null;
    $('progress').hidden=$('cancelBatch').hidden=true;
    $('doneBatch').hidden=false;
  }
}
$('file').onchange=guard(async e=>{
  const files=Array.from(e.target.files);e.target.value='';
  const [file]=files;if(!file)return;
  if(files.length>1)return addCopies(files);
  if(/\.zip$/i.test(file.name))return readZip(file);
  if(/\.json$/i.test(file.name)&&(await file.slice(0,64).text()).trimStart().startsWith('['))return addCopies(files);
  await loadBytes(await fileBytes(file),file.name);
});
function readRemote(url){
  if(!demoPath.pathname.endsWith('/try/sprites/'))return readURL(url);
  return new Promise((resolve,reject)=>{
    const worker=new Worker('./url-reader.mjs',{type:'module'});
    const finish=(error,bytes)=>{
      clearTimeout(timer);worker.terminate();
      if(error)reject(Error(error));else resolve(bytes);
    };
    const timer=setTimeout(()=>finish('Download timed out. Try a local file.'),20000);
    worker.onerror=()=>finish('URL reader unavailable. Try a local file.');
    worker.onmessage=({data})=>finish(data.error,data.bytes);
    worker.postMessage(url);
  });
}
on('fetch',async()=>{
  const url=$('url').value.trim(),start=selection;
  const source=new URL(url);
  if(source.protocol!=='https:' || source.username || source.password)
    throw Error('Use HTTPS without credentials.');
  $('fetch').disabled=true;
  $('loadmsg').textContent='Downloading…';
  try{
    const bytes=await readRemote(url);
    if(!$('load').open || selection!==start || $('url').value.trim()!==url)return;
    await loadBytes(bytes,source.pathname.split('/').pop()||'download');
    $('url').value='';
  }catch(error){throw Error(error.message+' Check CORS access and the source hash.');}
  finally{$('fetch').disabled=false;}
});
on('read',async()=>{
  const reader=coreGraph({owner:$('owner').value.trim()});
  await loadBytes(await reader.read($('key').value.trim()),'graph-asset');
});
on('slice',async()=>{
  const w=+$('tw').value,h=+$('th').value;
  if(!Number.isInteger(w)||!Number.isInteger(h)||w<1||h<1||sprite.width%w||sprite.height%h||
    sprite.width*sprite.height/(w*h)>120)throw Error('Use an evenly divisible grid of up to 120 frames');
  const rects=[];
  for(let y=0;y<sprite.height;y+=h)for(let x=0;x<sprite.width;x+=w)rects.push({x,y,w,h});
  const result=sliceSheet(sprite,rects,freshName('clip'),$('slot').value);
  select(await lib.add(result));
});
function filterPack(){
  const words=searchWords($('packSearch').value);
  const filtered=pack.assets.filter(a=>matches(a,words));
  $('entries').replaceChildren();
  for(const row of filtered)option('entries',row.name,row.index);
  $('entries').onchange();
  rangeMenu('zipRanges',filtered);
  $('use').disabled=$('addZip').disabled=!filtered.length;
  $('addZip').textContent=filtered.length>MAX_IMPORT?'Add range to My sprites':
    'Add '+(words.length?'matches':'pack')+' ('+filtered.length+') to My sprites';
  $('addZip').onclick=guard(()=>addCopies({assets:batchItems('zipRanges',filtered),read:pack.read},pack.slug));
}
function showPack(p,slug){
  const assets=p.assets.filter(a=>/\.(png|gif|webp|jpe?g)$/i.test(a.name)).map((a,index)=>({...a,index}));
  if(!assets.length)throw Error('No supported images in this pack');
  pack={assets,read:p.read,slug};
  $('zipDetails').hidden=false;$('packName').textContent=slug;
  $('packSearch').value='';
  filterPack();say(assets.length+' images. Save the whole pack or search to add only matches.');
}
async function readZip(file){
  if(!file)return;
  const slug=file.name.toLowerCase().replace(/\.zip$/,'').replace(/^kenney[_-]/,'').replace(/[^a-z0-9]+/g,'-').replace(/^-|-$/g,'')||'local';
  $('zipDetails').hidden=true;
  say('Reading ZIP…');
  if(pin())await verified(await fileBytes(file),pin());
  showPack(await openPack(file,slug),slug);
}
$('zip').onchange=guard(async e=>{
  const file=e.target.files[0];e.target.value='';await readZip(file);
});
$('packSearch').oninput=filterPack;
$('folder').onchange=guard(async e=>{
  const selected=Array.from(e.target.files);e.target.value='';
  if(!selected.length)return;
  const folder=selected[0].webkitRelativePath.split('/')[0];
  const files=new Map(selected.map(f=>[f.webkitRelativePath.split('/').slice(1).join('/'),f]));
  if(!files.has('manifest.json'))return addCopies(selected.filter(f=>/\.(png|gif|webp|jpe?g|json)$/i.test(f.name)),folder);
  const manifest=JSON.parse(new TextDecoder().decode(await fileBytes(files.get('manifest.json'))));
  if(!Array.isArray(manifest.assets)||manifest.assets.length>20000)throw Error('Invalid manifest');
  showPack({assets:manifest.assets,read:path=>fileBytes(files.get(path))},folder);
});
$('entries').onchange=()=>{
  $('regions').replaceChildren();option('regions','Full sheet','');
  if($('entries').value==='')return;
  pack.assets[+$('entries').value]?.frames?.forEach((r,i)=>option('regions',r.name,i));
};
on('use',async()=>{
  const row=pack?.assets[+$('entries').value];if(!row)throw Error('Select a pack first');
  const r=$('regions').value;
  const s=await lib.fromPack(row,pack.read,r===''?undefined:row.frames[+r],$('slot').value);
  if(r!=='')s.name+='/'+r;
  select(await lib.add(s));
});
$('group').onchange=()=>changeGroup($('group').value);
$('group').onclick=expandBank;
$('search').onfocus=expandBank;
$('search').oninput=()=>{
  expandBank();
  clearTimeout(typing);
  typing=setTimeout(resetCatalog,40);
};
$('search').onkeydown=guard(async e=>{
  if(e.key!=='Enter'||e.isComposing)return;
  e.preventDefault();
  await openSearch();
});
async function openSearch(){
  const value=$('search').value.trim();
  if(!value)return;
  const previous=selection,group=$('group').value;
  const current=()=>selection===previous && $('search').value.trim()===value && $('group').value===group;
  const pin=shaKey.exec(value)?.[1]?.toLowerCase();
  if(!pin&&!lib.entries.has(value)&&!graphKey.test(value)&&!value.startsWith('kenney/')){
    resetCatalog();$('search').blur();return;
  }
  if(pin || lib.entries.has(value) || !online || $('group').value==='saved'){
    const entry=await lib.resolve(pin?'sha256:'+pin:value).catch(error=>{
      if(!pin || !online || group==='saved')throw error;
    });
    if(!current())return;
    if(entry){select(entry);return;}
  }
  const key=pin?'sha256:'+pin:graphKey.test(value)?value.toLowerCase():value;
  const {sprite:entry,id}=await createCatalog().resolve(key);
  if(current())select(entry,entry,undefined,id,true);
}
// Publication is explicit. A linked drawing stays separate from local names,
// so opening an untrusted link cannot shadow a built-in or a device save.
const resumeKey='id.sprite-studio.signin';
let filter={}, pageToken=0, cursor, earlier=[], pending=false;
const isPilot=s=>compatible(lib.get('hero/pilot'),s);
function showLink(id,s){
  $('shareUrl').value=spriteLink(id);
  $('receipt').hidden=false;
  $('systemShare').hidden=!navigator.share;
  $('tryPilot').hidden=!isPilot(s);
  $('tryPilot').href=spriteLink(id,true);
}
function address(id){
  if(!online)return;
  const url=new URL(location.href);
  if(id)url.searchParams.set('sprite',id);else url.searchParams.delete('sprite');
  history.replaceState(null,'',url);
}
function openShare(name){
  endDrag();
  stop();
  $('sharing').showModal();
  $('publicName').value=name || (publishedId?sprite.name:freshName(sprite.name));
  $('lineage').textContent=parentId?'Remixing '+parentId.slice(23,35)+'…':'Publish only artwork you have the right to share.';
  $('sharingMsg').textContent='';$('publish').disabled=false;
  $('signIn').hidden=true;$('receipt').hidden=true;
  $('shareUrl').value='';
  paint($('sharePreview'),sprite,frame);
  if(publishedId)showLink(publishedId,sprite);
}
on('share',()=>openShare());
$('publicName').oninput=()=>{$('receipt').hidden=true;$('sharingMsg').textContent='';};
on('publish',async()=>{
  if(pending)return;
  const item={...sprite,name:$('publicName').value.trim()};
  if(!item.name)throw Error('Enter a public name, such as user/sunset.');
  pending=true;
  $('publish').disabled=true;$('publicName').disabled=true;$('signIn').hidden=true;
  $('sharing').querySelector('[data-close]').disabled=true;
  say('Publishing…');
  try{
    await pendingParent;
    const id=await publishSprite(item,parentId);
    publishedId=parentId=id;
    sprite.name=item.name;dirty=false;
    address(id);
    $('title').textContent=caption(item.name);
    showRevision(id);
    showLink(id,item);
    say('Published. Anyone with the link can open these frames.');
  }catch(error){
    if(error.status!==401)throw error;
    $('signIn').hidden=false;
    say('Sign in, then choose Publish to share your drawing.');
  }finally{
    pending=false;
    $('publish').disabled=false;$('publicName').disabled=false;
    $('sharing').querySelector('[data-close]').disabled=false;
  }
});
$('sharing').oncancel=e=>{if(pending)e.preventDefault();};
on('signIn',async()=>{
  const moduleUrl=new URL('./account.mjs',location.href);
  const {accountDialog}=await import(moduleUrl.href);
  // Sign-in may reload Launchpad. Restore this tab's work once and require a
  // second, deliberate Publish. No drawing ever goes to the identity service.
  try{
    sessionStorage.setItem(resumeKey,JSON.stringify({base,...snapshot(),parentId,name:$('publicName').value,dirty}));
  }catch{throw Error('Save this drawing and sign in from Launchpad. This tab cannot hold the sign-in draft.');}
  $('modal').onclose=()=>sessionStorage.removeItem(resumeKey);
  accountDialog();
});
on('copyLink',async()=>{
  $('shareUrl').select();
  try{await navigator.clipboard.writeText($('shareUrl').value);say('Link copied');}
  catch{say('Select Copy on the highlighted link.');}
});
on('systemShare',async()=>{
  try{await navigator.share({title:caption(sprite.name),url:$('shareUrl').value});}
  catch(error){if(error.name!=='AbortError')throw error;}
});
async function gallery(pages){
  const token=++pageToken;
  $('more').disabled=$('backPage').disabled=true;
  const grid=$('community');grid.replaceChildren();say('Loading the public gallery…');
  const {items,next}=await listSprites(pages.at(-1),fetch,{origin:filter.sprite?'':'user',...filter});
  if(token!==pageToken)return;
  cursor=next;earlier=pages;
  $('more').disabled=!cursor;$('backPage').disabled=!earlier.length;
  say(items.length?'Choose artwork to open it.':'No public drawings here yet.');
  const buttons=items.map(item=>{
    const b=el('button','Loading…');b.disabled=true;b.title=item.object.label;
    grid.append(b);return b;
  });
  // Limit parallel downloads on phones, while preserving graph event order.
  let index=0;
  async function loadNext(){
    while(index<items.length && token===pageToken){
      const i=index++,item=items[i],b=buttons[i];
      try{
        const s=await loadSprite(item.id,fetch,item);
        if(token!==pageToken)return;
        const pic=el('canvas');paint(pic,s);
        b.replaceChildren(pic,el('span',s.name),el('small',s.slot+' · '+s.frames.length+' frames'));
        const credit=el('small','By '+spriteAuthor(item.actor));
        b.append(credit);
        b.disabled=false;
        b.onclick=()=>{
          select(s,s,undefined,item.id,true);
          if(publishedId===item.id)$('hint').textContent=s.name+' · '+s.slot+' · '+credit.textContent;
        };
      }catch{b.textContent='Artwork unavailable';}
    }
  }
  await Promise.all([loadNext(),loadNext(),loadNext()]);
}
function allPublic(){
  filter={};$('filterText').value='';return gallery([]);
}
on('galleryBtn',()=>{endDrag();stop();$('gallery').showModal();return allPublic();});
on('allPublic',allPublic);
$('findPublic').onsubmit=guard(e=>{
  e.preventDefault();
  const key=$('filterBy').value;
  let value=$('filterText').value.trim();
  if(key==='sha256')value=value.toLowerCase().replace(/^sha256:/,'');
  filter={[key]:value};return gallery([]);
});
$('filterBy').onchange=()=>{
  $('filterText').placeholder={q:'Search names',name:'user/sunrise',slot:'hero',sha256:'64 hex digits',sprite:'content/raw-blake3-256.…'}[$('filterBy').value];
};
$('gallery').onclose=()=>pageToken++;
on('more',()=>gallery([...earlier,cursor]));
on('backPage',()=>gallery(earlier.slice(0,-1)));
on('removeLocal',async()=>{
  const item=base;
  if(saved.get(item.name)!==item)return;
  endDrag();
  if(!confirm('Delete '+item.name+(globalThis.idSaveStorage?' and its private backup?':' from this device?')))return;
  await deleteDrawing(item.name);
  saved.delete(item.name);ancestry.delete(item.name);
  lib.entries.delete(item.name);lib.pins.delete(await hashOf(item));
  localPilot(null);
  $('removeLocal').hidden=true;browse();refresh();
  say('Saved copy deleted. The open drawing is still editable.');
});
async function restoreLink(){
  let draft;
  try{
    draft=sessionStorage.getItem(resumeKey);
    sessionStorage.removeItem(resumeKey);
  }catch{}
  if(draft && !dirty){
    const d=JSON.parse(draft);
    select(validate(d.base),validate(d.sprite),d.sources,d.parentId);
    dirty=d.dirty;frame=d.frame;refresh();openShare(d.name);
  }else if(initialLink && !dirty && initialSelection===selection){
    say('Opening shared artwork…');
    const entry=await loadSprite(initialLink);
    if(!dirty && initialSelection===selection)select(entry,entry,undefined,initialLink,true);
  }
}

async function start(){
  for(const theme of Object.keys(palettes))option('theme',caption(theme),theme);
  for(const effect of effects)option('effect',caption(effect),effect);
  if(demoPath.pathname.endsWith('/try/sprites/')){
    $('owner').closest('details').hidden=true;
    $('load').querySelector('p').textContent+=' Use Public gallery for graph artwork or select a file below.';
  }else if(location.protocol==='file:')$('owner').closest('details').hidden=true;
  if(online){option('group','Kenney images','external');option('group','My packs','pinned');}
  for(const g of new Set(art.map(s=>s.name.split('/')[0])))option('group',caption(g),g);
  for(const slot of new Set(['custom',...art.map(s=>s.slot)]))option('slot',slot);
  const scout=lib.get('hero/scout');
  setInk(defaultInk);paint($('mark'),scout);select(scout);browse();requestAnimationFrame(animate);
  initialSelection=selection;
  const issues=[];
  try{
    for(const {artwork,parent} of await readShelf()){
      saved.set(artwork.name,await lib.add(artwork));ancestry.set(artwork.name,parent);
    }
  }catch{issues.push('Local saves unavailable. Export to a file instead.');}
  try{
    packs=globalThis.studioPacks??(await (await fetch(demoAssets+'catalog.json')).json()).packs;
    const png=globalThis.studioTown?Uint8Array.from(atob(globalThis.studioTown),c=>c.charCodeAt(0)):
      new Uint8Array(await (await fetch(demoAssets+'tiny-town/town.png')).arrayBuffer());
    const sheet=await decodeImage(png,'kenney/tiny-town','tile');
    for(let i=0;i<132;i++){
      const s=sliceSheet(sheet,[{x:i%12*16,y:Math.floor(i/12)*16,w:16,h:16}],
        'kenney/tiny-town/tiles/tile_'+String(i).padStart(4,'0')+'.png','tile');
      stock.push(s);lib.entries.set(s.name,s);
    }
    option('group','Tiny Town · Kenney CC0','kenney');
    $('group').options[0].text=online?'All catalog artwork':'All artwork';
    browse();
  }catch{issues.push('Kenney sample unavailable');}
  refresh();
  if(online)await restoreLink();
  if(issues.length)say(issues.join(' '),true);
}
if (globalThis.idSaveStorage) {
  $('removeLocal').textContent='Delete saved sprite';
  $('fileHint').textContent='Open one file to edit, or save several to My sprites. Private backups follow your save settings.';
  window.addEventListener('id-saves-restored',guard(async event=>{
    const {kind,names}=event.detail;
    if (kind==='app' && names.includes(pinnedKey)) {
      pinned=new Set(JSON.parse(globalThis.idSaveStorage.getItem(pinnedKey)||'[]'));
      browse();
    }
    if (kind!=='sprite')return;
    const rows=new Map((await readShelf()).map(row=>[row.name,row]));
    for(const name of names) {
      const old=saved.get(name);
      if(old && lib.entries.get(name)===old)lib.entries.delete(name);
      saved.delete(name);ancestry.delete(name);
      const row=rows.get(name);
      if(row){saved.set(name,await lib.add(row.artwork));ancestry.set(name,row.parent);}
    }
    // A running edit is independent of the backing shelf.
    browse();
  }));
}
guard(start)();
