// Host-independent skin selection. Artwork can never invoke a game command.
// The host translates a validated sprite in prepare(), then applies it once.
import { art } from '../../id/packages/id-sprites/web/art.mjs';
import { compatible, frameIndex, hashOf, validate } from '../../id/packages/id-sprites/web/assets.mjs';
import { paint } from '../../id/packages/id-sprites/web/paint.mjs';
import { readShelf } from '../../id/apps/sprite-studio/studio/shelf.mjs';
import { listSprites, loadSprite, spriteAuthor } from './sprites.mjs';

const sources = {stock:'Included',device:'My drawings',public:'Community'};
const pageSize = 12;
const graphId = /^content\/raw-blake3-256\.[a-f0-9]{64}$/;
const title = name=>name.split('/').at(-1).replace(/[-_]/g,' ').replace(/^./,ch=>ch.toUpperCase());
const same = (a,b)=>a?.source===b.source && (b.source==='public' ? a.id===b.id : a.name===b.name);
const aborted = signal=>{ if (signal.aborted) throw new DOMException('Cancelled','AbortError'); };

// Only the public tab issues search queries. Device drawings never cross the
// network, even when restoring a preference or building a graph reference.
export function skinCatalog({base,policy={},stock=art,shelf=readShelf,send=fetch,reference,adaptDevice,packs}) {
  const original = typeof base==='string' ? stock.find(s=>s.name===base) : base;
  if (!original) throw Error('Unknown default artwork');
  const fits = sprite=>sprite && compatible(original,sprite,policy);
  const flexible=source=>adaptDevice && (source==='device'||source==='pack');
  function check(sprite,source) {
    validate(sprite);
    if (!flexible(source) && !fits(sprite)) throw Error('This artwork no longer fits the selected slot.');
    return sprite;
  }
  const request = signal=>(url,init)=>send(url,{...init,signal});
  async function page(source,query='',cursor=null,signal=new AbortController().signal) {
    aborted(signal);
    const q=query.trim().toLowerCase();
    if (source==='public') {
      const {slot,width,height,frames}=original;
      const filter={slot,width,height,frames:frames.length};
      if (graphId.test(q)) filter.sprite=q;
      else if (/^(?:sha256:)?[a-f0-9]{64}$/.test(q)) filter.sha256=q.replace(/^sha256:/,'');
      else {
        filter.origin='user';
        if (q) filter.q=q;
      }
      const result=await listSprites(cursor,request(signal),filter);
      aborted(signal);
      const items=result.items.map(item=>({
        source,id:item.id,name:item.object.label,actor:item.actor,
        read:async()=>check(await loadSprite(item.id,request(signal),item)),
      }));
      return {items,next:result.next};
    }
    if (source!=='stock' && source!=='device' && !(packs && source==='pack')) throw Error('Unknown source');
    const candidates=source==='pack'?await packs.list(q):source==='stock' ? stock : (await shelf()).map(row=>row.artwork);
    aborted(signal);
    const terms=q.split(/\s+/);
    const matches=candidates.filter(s=>{
      if (!s?.name || (!flexible(source) && !fits(s))) return false;
      const index=[s.name,title(s.name),s.slot,s.pack,...(s.tags||[])].join(' ').toLowerCase();
      return terms.every(term=>index.includes(term));
    });
    if(source==='device' && q)matches.sort((a,b)=>Number(b.name.toLowerCase()===q)-Number(a.name.toLowerCase()===q));
    const start=cursor??0,end=start+pageSize;
    const items=matches.slice(start,end).map(s=>({source,name:s.name,
      read:async()=>check(source==='pack'?await packs.read(s.name,signal):s,source)}));
    return {items,next:end<matches.length ? end : null,total:matches.length};
  }
  async function restore(choice,signal) {
    aborted(signal);
    let sprite;
    if (choice.source==='public' && graphId.test(choice.id)) {
      sprite=await loadSprite(choice.id,request(signal));
    } else if (choice.source==='stock') {
      sprite=stock.find(s=>s.name===choice.name);
    } else if (choice.source==='device') {
      sprite=(await shelf()).find(row=>row.name===choice.name)?.artwork;
    } else if (choice.source==='pack' && packs) {
      sprite=await packs.read(choice.name,signal);
    }
    if (!sprite || sprite.name!==choice.name || await hashOf(check(sprite,choice.source))!==choice.hash)
      throw Error('Your saved artwork has changed or is missing. Choose it again.');
    aborted(signal);
    return sprite;
  }
  async function selection(item,sprite,signal) {
    aborted(signal);
    const choice={source:item.source,name:sprite.name,hash:await hashOf(check(sprite,item.source))};
    aborted(signal);
    if (item.source==='public') choice.id=item.id;
    if (item.source==='stock' && reference) {
      // A temporary graph outage cannot prevent using bundled art.
      const controller=new AbortController();
      const cancel=()=>controller.abort();
      const timer=setTimeout(cancel,3500);
      signal.addEventListener('abort',cancel,{once:true});
      try {
        const id=await reference(sprite.name,request(controller.signal));
        if (graphId.test(id)) choice.id=id;
      } catch { /* The included artwork is still usable offline. */ }
      finally { clearTimeout(timer); signal.removeEventListener('abort',cancel); }
    }
    aborted(signal);
    return choice;
  }
  return {original,page,restore,selection};
}

// Supply a distinct key for each game and slot. The host's apply function is
// synchronous and must throw or return false when a checkpoint is refused.
export function mountPicker(button,options) {
  const {key,label='skin',prepare=s=>s,apply,notify=()=>{},onOpen,onClose}=options;
  if (!key || typeof apply!=='function') throw Error('Provide a preference key and apply function');
  // Reuse a single read while filtering a large shelf. Reopen and restore
  // always do a fresh read, including the original hash verification.
  let shelfRows;
  const catalog=skinCatalog({...options,shelf:()=>shelfRows??=(options.shelf??readShelf)()});
  const adapt=(sprite,source)=>options.adaptDevice && (source==='device'||source==='pack')
    ? options.adaptDevice(sprite) : null;
  const saveStorage = () => globalThis.idSaveStorage ?? localStorage;
  const storageKey='id.skins.v1.'+key;
  function stored() {
    try { return JSON.parse(saveStorage().getItem(storageKey)); } catch { return null; }
  }
  function remember(choice) {
    try {
      if (choice) saveStorage().setItem(storageKey,JSON.stringify(choice));
      else saveStorage().removeItem(storageKey);
      return true;
    } catch { return false; }
  }
  const element=(tag,className,text='')=>{
    const node=document.createElement(tag);
    node.className=className;
    node.textContent=text;
    return node;
  };
  if (!document.querySelector('link[data-id-skins]')) {
    const style=document.createElement('link');
    style.rel='stylesheet';style.href='/try/sprites/picker.css';style.dataset.idSkins='';
    document.head.append(style);
  }
  const modal=element('dialog','id-skins');
  modal.setAttribute('aria-label','Choose your '+label);
  const makeButton=(className,text,fn)=>{
    const b=element('button',className,text);
    b.type='button';b.onclick=fn;return b;
  };
  const head=element('header','skin-row');
  const heading=element('div','skin-heading');
  const {width,height,frames,slot}=catalog.original;
  heading.append(element('small','skin-sub',options.adaptDevice?'Your sprites are fitted to the pilot':width+' × '+height+'  ·  '+frames.length+' frames  ·  '+slot),
    element('h2','','Choose your '+label));
  head.append(heading,makeButton('skin-close','Close',()=>modal.close()));
  const tabs=element('div','skin-tabs');
  tabs.setAttribute('role','group');tabs.setAttribute('aria-label','Artwork source');
  const search=element('input','skin-search');
  search.type='search';search.maxLength=120;
  search.setAttribute('aria-label','Search compatible artwork');
  const results=element('div','skin-results');
  const grid=element('div','skin-grid');
  const status=element('div','skin-status');
  status.setAttribute('role','status');
  const paging=element('div','skin-row skin-pages');
  const back=makeButton('skin-back','Previous',()=>{ pages.pop();refresh(); });
  const forward=makeButton('skin-next','Next',()=>{ pages.push(next);refresh(); });
  const retry=makeButton('skin-retry','Retry',()=>{shelfRows=null;refresh();});
  paging.append(back,status,retry,forward);
  const foot=element('footer','skin-row');
  const studio=element('a','skin-draw','Draw in Studio');
  studio.href='/try/sprites/';
  const reset=makeButton('skin-reset','Use default',()=>equip(null));
  const use=makeButton('skin-use','Use '+label,()=>equip(selected));
  foot.append(studio,reset,use);
  results.append(grid);
  modal.append(head,tabs,search,results,paging,foot);
  document.body.append(modal);
  button.setAttribute('aria-haspopup','dialog');
  let source='stock',pages=[],next=null,selected,installed=stored(),active=false,destroyed=false;
  let load,job,debounce,frameId,animations=[];
  const reduced=matchMedia('(prefers-reduced-motion: reduce)');
  function cancelLoad() {
    clearTimeout(debounce);load?.abort();cancelAnimationFrame(frameId);animations=[];
  }
  function animate(time) {
    if (!active || reduced.matches) return;
    if (!document.hidden) for (const tile of animations) {
      const i=frameIndex(tile.sprite,time);
      if (i!==tile.frame) { paint(tile.canvas,tile.sprite,i);tile.frame=i; }
    }
    frameId=requestAnimationFrame(animate);
  }
  function busy(value) {
    for (const control of [reset,search,...tabs.children]) control.disabled=value;
    back.disabled=value || !pages.length;
    forward.disabled=value || next==null;
    use.disabled=value || !selected;
    retry.disabled=value;
    grid.inert=value;
  }
  async function refresh() {
    cancelLoad();
    load=new AbortController();
    const {signal}=load;
    selected=null;next=null;busy(false);
    grid.replaceChildren();results.scrollTop=0;
    use.textContent='Use '+label;
    retry.hidden=true;
    status.textContent='Looking for '+label+'s…';
    back.hidden=forward.hidden=true;
    try {
      const page=await catalog.page(source,search.value,pages.at(-1),signal);
      if (signal.aborted) return;
      const {items}=page;
      next=page.next;
      back.hidden=forward.hidden=!pages.length && next==null;
      busy(false);
      if (!items.length) {
        status.textContent=search.value.trim()?'No matches. Try a shorter search.':
          source==='pack'?'Pin a pack in Sprite Studio to see it here.':
          source==='device' && options.adaptDevice && globalThis.idSaveStorage?'Save a sprite in Studio under this ID.':
          source==='device' && options.adaptDevice?'Save a sprite in Studio in this app or browser.':
          source==='device'?'Save a compatible drawing in Sprite Studio first.':'No compatible artwork here yet.';
        return;
      }
      const caption=pages.length || next!=null ? 'Page '+(pages.length+1) :
        items.length+(items.length===1?' choice':' choices');
      status.textContent=source==='device' && !globalThis.idSaveStorage ? caption+' · Cached locally' : caption;
      const rows=items.map(item=>{
        const canvas=element('canvas','');
        canvas.setAttribute('aria-hidden','true');
        const name=title(item.name);
        const card=makeButton('skin-card','',()=>{
          if(!modal.open || !card.isConnected || grid.inert)return;
          selected=row;
          for (const other of grid.children) other.setAttribute('aria-pressed',String(card===other));
          use.disabled=false;
          status.textContent=item.name;
        });
        const row={item,canvas,card};
        card.disabled=true;
        card.setAttribute('aria-pressed','false');
        const credit=item.actor?spriteAuthor(item.actor):'';
        card.title=item.name+(credit?' · '+credit:'');
        card.setAttribute('aria-label',card.title);
        card.append(canvas,element('strong','',name));
        if (credit) card.append(element('small','',credit));
        if (installed && same(installed,item)) card.append(element('span','skin-badge','Saved choice'));
        grid.append(card);
        return row;
      });
      if (!reduced.matches) frameId=requestAnimationFrame(animate);
      let i=0,failed=0;
      async function preview() {
        while (!signal.aborted && i<rows.length) {
          const row=rows[i++];
          try {
            row.sprite=await row.item.read();
            if (signal.aborted) return;
            row.fitted=await adapt(row.sprite,row.item.source);
            if (signal.aborted) return;
            const preview=row.fitted?.sprite??row.sprite;
            paint(row.canvas,preview);
            row.card.disabled=false;
            if (preview.frames.length>1) animations.push({canvas:row.canvas,sprite:preview,frame:0});
            if (!selected && source==='device' && search.value===row.item.name)row.card.click();
          } catch {
            if (signal.aborted) return;
            failed++;
            row.card.replaceChildren(element('small','','Preview unavailable'));
          }
        }
      }
      await Promise.all([preview(),preview(),preview()]);
      if (!signal.aborted && failed && !selected) {
        status.textContent=failed+' unavailable';retry.hidden=false;
      }
    } catch {
      if (signal.aborted) return;
      status.textContent=source==='device'?'Device storage unavailable.':'Could not load artwork. Try again.';
      retry.hidden=false;
    }
  }
  function showSource(id,query='') {
    if(id==='device')shelfRows=null;
    source=id;pages=[];search.value=query;
    for (const tab of tabs.children) tab.setAttribute('aria-pressed',String(tab.dataset.source===id));
    search.placeholder=id==='public'?'Search names or paste an ID or hash':'Search names and tags';
    refresh();
  }
  // Private saves can finish syncing after the first empty read. Invalidate
  // in-flight cards as well as the cached shelf, keeping the Studio query.
  function reloadShelf(){
    shelfRows=null;
    if(!active || !modal.open || source!=='device')return;
    job?.abort();
    pages=[];
    refresh();
  }
  function restored(event){
    if(event.detail?.kind==='sprite')reloadShelf();
  }
  function resumed(){
    if(!document.hidden)reloadShelf();
  }
  window.addEventListener('id-saves-restored',restored);
  document.addEventListener('visibilitychange',resumed);
  const tabsForHost=options.packs?{stock:'Included',device:'My sprites',pack:'Packs',public:'Community'}:sources;
  if(options.packs)tabs.classList.add('with-packs');
  for (const [id,name] of Object.entries(tabsForHost)) {
    const tab=makeButton('',name,()=>showSource(id));tab.dataset.source=id;tabs.append(tab);
  }
  search.oninput=()=>{
    cancelLoad();pages=[];selected=null;next=null;grid.replaceChildren();busy(false);
    status.textContent='Searching…';retry.hidden=true;
    debounce=setTimeout(refresh,source==='public'?250:75);
  };
  modal.addEventListener('keydown',event=>event.stopPropagation());
  function begin() {
    job?.abort();job=new AbortController();
    return job.signal;
  }
  async function equip(row) {
    const signal=begin();
    cancelLoad();busy(true);status.textContent='Applying artwork…';
    try {
      const sprite=row?.sprite??catalog.original;
      const value=row?.fitted?.value??await prepare(sprite);
      if (signal.aborted) return;
      const choice=row ? await catalog.selection(row.item,sprite,signal) :
        {source:'stock',name:sprite.name,reset:true};
      if (choice.source==='device') {
        // Another tab can delete or replace a named drawing after preview.
        // Never commit a preference that would restore a different image.
        shelfRows=null;
        await catalog.restore(choice,signal);
      }
      if (signal.aborted || !modal.open || !button.isConnected) return;
      if (apply(value,choice)===false) throw Error('The game declined this artwork.');
      installed=row ? choice : null;
      const saved=remember(installed);
      modal.close();
      notify(!saved?'Applied for this session. Local cache unavailable.':
        !row?'Default '+label+' restored.':title(sprite.name)+' selected. Cached locally.');
    } catch (error) {
      if (signal.aborted) return;
      busy(false);retry.hidden=false;
      status.textContent=error.message || 'Could not apply artwork.';
    }
  }
  async function restore() {
    const choice=stored();
    if (active || destroyed || !choice) return false;
    const signal=begin();
    try {
      const sprite=await catalog.restore(choice,signal);
      const value=(await adapt(sprite,choice.source))?.value??await prepare(sprite);
      if (signal.aborted || !button.isConnected) return false;
      if (apply(value,choice)===false) throw Error();
      installed=choice;
      return true;
    } catch {
      if (!signal.aborted) notify('Saved '+label+' unavailable. You can choose another.');
      return false;
    } finally {shelfRows=null;}
  }
  function open(id='stock',query='') {
    if (active || destroyed) return;
    job?.abort();modal.showModal();active=true;onOpen?.();
    shelfRows=null;
    showSource(typeof id==='string' && Object.hasOwn(tabsForHost,id)?id:'stock',query);
  }
  function cleanup() {
    if (!active) return;
    active=false;cancelLoad();job?.abort();grid.replaceChildren();selected=null;shelfRows=null;
    onClose?.();
  }
  modal.onclose=cleanup;
  button.addEventListener('click',open);
  return {
    open,restore,
    forget() { job?.abort();installed=null;remember(null);if (active) modal.close(); },
    destroy() {
      window.removeEventListener('id-saves-restored',restored);
      document.removeEventListener('visibilitychange',resumed);
      destroyed=true;job?.abort();cleanup();modal.remove();
      button.removeEventListener('click',open);button.removeAttribute('aria-haspopup');
    },
  };
}
