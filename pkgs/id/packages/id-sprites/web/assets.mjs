// ID sprites. All network and file access is opt-in at the host boundary.
import {art, palettes} from './art.mjs';

export const maxBytes = 8 * 1024 * 1024;
const hex = /^[0-9a-f]{64}$/;
const rgba = /^#[\da-f]{6}(?:[\da-f]{2})?$/i;
const range = (n, a, b) => Number.isInteger(n) && a <= n && n <= b;
function check(ok, message) {
  if (!ok) throw new Error(message);
}
export function validName(s) {
  return typeof s === 'string' && s.length <= 240 && s.split('/').every(
    part => /^[\w.-]+$/.test(part) && part !== '.' && part !== '..'
  );
}
export function validate(sprite) {
  const {name,slot,width,height,frames} = sprite;
  check(validName(name) && validName(slot), 'Invalid asset name or slot');
  check(range(width,1,512) && range(height,1,512), 'Dimensions must be 1–512');
  check(Array.isArray(frames) && range(frames.length,1,120) &&
    width * height * frames.length <= 600000, 'Too many pixels or frames');
  for (const {ms,pixels} of frames) {
    check(range(ms,20,10000), 'Frame duration must be 20–10000 ms');
    check(Array.isArray(pixels) && pixels.length === width * height &&
      pixels.every(p => p === '' || (typeof p === 'string' && rgba.test(p))), 'Invalid pixel data');
  }
  return sprite;
}
export function encode(sprite) {
  const {name,slot,width,height,frames} = validate(sprite);
  return new TextEncoder().encode(JSON.stringify({
    name,slot,width,height,frames:frames.map(({ms,pixels}) => ({ms,pixels})),
  }));
}
export async function digest(bytes) {
  const hash = new Uint8Array(await crypto.subtle.digest('SHA-256',bytes));
  return Array.from(hash,b => b.toString(16).padStart(2,'0')).join('');
}
export const hashOf = s => digest(encode(s));
export async function verified(bytes, pin) {
  check(bytes instanceof Uint8Array && bytes.length <= maxBytes,'Input exceeds 8 MiB');
  if (pin) {
    const expected = pin.replace(/^sha256:/,'');
    check(hex.test(expected) && await digest(bytes) === expected,'SHA-256 mismatch');
  }
  return bytes;
}
export async function readURL(address, get = globalThis.fetch) {
  const url = new URL(address);
  check(url.protocol === 'https:' && !url.username && !url.password,'Use an HTTPS URL without credentials');
  const r = await get(url, {credentials:'omit', redirect:'error', referrerPolicy:'no-referrer'});
  check(r.ok && r.body, 'Unable to fetch asset');
  const reader = r.body.getReader();
  const chunks = [];
  let length = 0;
  try {
    for (;;) {
      const {value,done} = await reader.read();
      if (done) break;
      length += value.byteLength;
      check(length <= maxBytes, 'Download exceeds 8 MiB');
      chunks.push(value);
    }
  } finally { await reader.cancel(); }
  const bytes = new Uint8Array(length);
  let offset = 0;
  for (const chunk of chunks) { bytes.set(chunk,offset); offset += chunk.length; }
  return bytes;
}
export async function fileBytes(file) {
  check(file && file.size <= maxBytes, 'Select a file up to 8 MiB');
  return new Uint8Array(await file.arrayBuffer());
}
export function compatible(base, candidate, policy = {}) {
  const {allowCustom=true, allowed, exactTiming=false, coverage=10000} = policy;
  return base.slot === candidate.slot && base.width === candidate.width &&
    base.height === candidate.height && base.frames.length === candidate.frames.length &&
    (allowCustom || art.includes(candidate)) && (!allowed || allowed.includes(candidate.name)) &&
    range(coverage,0,10000) && candidate.frames.every((f,i) =>
      (!exactTiming || f.ms === base.frames[i].ms) &&
      (coverage === 10000 || f.pixels.filter(Boolean).length*10000 <= coverage * f.pixels.length)
    );
}
export function frameIndex(sprite, time, loop=true) {
  const total = sprite.frames.reduce((t,f) => t+f.ms,0);
  let offset = Math.max(0,Math.floor(time));
  if (loop) offset %= total;
  for (const [i,f] of sprite.frames.entries()) {
    if (offset < f.ms) return i;
    offset -= f.ms;
  }
  return sprite.frames.length - 1;
}
export function sliceSheet(sprite, rects, name, slot='custom') {
  const {w:width,h:height} = rects[0] ?? {};
  check(rects.length && rects.length <= 120 && width*height*rects.length <= 600000,'Sheet too large');
  const frames = rects.map(({x,y,w,h,ms=110}) => {
    check(range(w,1,512) && range(h,1,512) && w===width && h===height &&
      range(x,0,sprite.width-w) && range(y,0,sprite.height-h), 'Bad sheet region');
    const pixels = [];
    for(let row=y;row<y+h;row++) {
      const start = row*sprite.width + x;
      pixels.push(...sprite.frames[0].pixels.slice(start,start+w));
    }
    return {ms,pixels};
  });
  return validate({name,slot,width,height,frames});
}

// IDSP1 portable edits use stock ink numbers, or exact hex strings for a custom web ink.
const inks = ['',...palettes.grove];
export async function diff(base, sprite, sources = []) {
  validate(sprite);
  check(base.width===sprite.width && base.height===sprite.height &&
    base.slot===sprite.slot,'Incompatible base');
  const frames = sprite.frames.map(({pixels,ms},i) => {
    const source = sources[i] ?? Math.min(i,base.frames.length-1);
    const original = base.frames[source].pixels;
    const edits = [];
    pixels.forEach((color,index) => {
      if (original[index] === color) return;
      const ink = inks.indexOf(color);
      edits.push([index, ink < 0 ? color : ink]);
    });
    return {source,ms,edits};
  });
  return {v:'IDSP1',base:base.name,hash:await hashOf(base),frames,frame:0,ink:1,x:0,y:0};
}
export async function applyDiff(base, patch, name=base.name) {
  check(patch.v === 'IDSP1' && patch.base === base.name && patch.hash === await hashOf(base),
    'This patch requires a different base or revision');
  check(Array.isArray(patch.frames) && range(patch.frames.length,1,120) &&
    patch.frames.length*base.width*base.height <= 600000, 'Invalid patch length');
  const frames = patch.frames.map(({source,ms,edits}) => {
    check(range(source,0,base.frames.length-1) && Array.isArray(edits) &&
      edits.length <= base.width*base.height,'Invalid source or edits');
    const pixels = base.frames[source].pixels.slice();
    const seen = new Set();
    for (const edit of edits) {
      check(Array.isArray(edit) && edit.length===2,'Invalid edit');
      const [index,ink] = edit;
      check(range(index,0,pixels.length-1) && !seen.has(index),'Invalid pixel index');
      seen.add(index);
      check(range(ink,0,inks.length-1) || (typeof ink==='string' && rgba.test(ink)), 'Invalid ink');
      pixels[index] = typeof ink==='string' ? ink : inks[ink];
    }
    return {ms,pixels};
  });
  return validate({name,slot:base.slot,width:base.width,height:base.height,frames});
}

// decodeImage is supplied by a graphical host. A reader resolves opaque keys, never inferred paths.
export class Library {
  constructor({stock=art,graph,file,get,decodeImage}={}) {
    this.entries = new Map(stock.map(s => [s.name,s]));
    this.pins = new Map();
    this.overrides = new Map();
    this.sources = {graph,file};
    this.getURL = get;
    this.decodeImage = decodeImage;
  }
  get(name) {
    const value = this.entries.get(name);
    check(value,'Unknown asset: '+name);
    return value;
  }
  tile(tileset,mask) {
    check(range(mask,0,15),'Expected NESW mask 0–15');
    const s = [...this.entries.values()].find(a => a.tileset===tileset && a.mask===mask);
    check(s,'Missing tile');
    return this.draw(s.name);
  }
  variants(name,policy) {
    const base = this.get(name);
    return [...this.entries.values()].filter(s=>compatible(base,s,policy));
  }
  swap(name, other, policy) {
    const base = this.get(name);
    if (!other || other===name) { this.overrides.delete(name); return; }
    const replacement = this.get(other);
    check(compatible(base,replacement,policy),'Incompatible skin');
    this.overrides.set(name,replacement);
  }
  draw(name) { return this.overrides.get(name) ?? this.get(name); }
  async add(sprite) {
    // Copy just the canonical fields. Imports cannot add executable code or redefine stock names.
    const bytes = encode(sprite);
    const key = await digest(bytes);
    if (this.entries.has(sprite.name)) {
      const existing = this.get(sprite.name);
      check(await hashOf(existing) === key,'That name is already in use');
      return existing;
    }
    const clean = JSON.parse(new TextDecoder().decode(bytes));
    this.entries.set(clean.name, clean);
    this.pins.set(key, clean);
    return clean;
  }
  async resolve(ref) {
    if (typeof ref==='string') {
      if (!ref.startsWith('sha256:')) return this.get(ref);
      const key=ref.slice(7);
      check(hex.test(key),'Invalid SHA-256');
      if (!this.pins.has(key)) {
        await Promise.all([...this.entries.values()].map(async s => this.pins.set(await hashOf(s),s)));
      }
      const match = this.pins.get(key);
      check(match && await hashOf(match)===key,'Unknown hash');
      return match;
    }
    const {source,key,pin,name,slot='custom',region} = ref;
    let bytes;
    if (source==='url') bytes = await readURL(key,this.getURL);
    else if (source==='bytes') bytes=key;
    else {
      check((source==='file'||source==='graph') && typeof this.sources[source]==='function','No reader for source');
      bytes = await this.sources[source](key);
    }
    await verified(bytes,pin || (typeof key==='string' && key.startsWith('sha256:') ? key : null));
    let sprite;
    if ([0x89,0xff,0x52,0x47].includes(bytes[0])) {
      check(this.decodeImage,'This host needs an image decoder');
      sprite = await this.decodeImage(bytes,name,slot,region);
    } else {
      const data = JSON.parse(new TextDecoder('utf-8',{fatal:true}).decode(bytes));
      if (data.v === 'IDSP1') sprite = await applyDiff(this.get(data.base),data,name);
      else sprite = {...data,name:name ?? data.name};
    }
    return validate(sprite);
  }
  async fromPack(entry, read, region, slot='custom') {
    check(validName(entry.name) && validName(entry.path) && hex.test(entry.sha256),'Invalid pack entry');
    const bytes = await read(entry.path);
    return this.resolve({source:'bytes',key:bytes,pin:entry.sha256,name:entry.name,slot,region});
  }
}

// A manifest is data, not a set of URLs. Only the host decides how to read a
// relative blob. This also works with the in-memory reader from openPack.
export function packReader(manifest, read) {
  const names=new Map(), hashes=new Map();
  for (const entry of manifest.assets) {
    check(validName(entry.name) && validName(entry.path) && hex.test(entry.sha256),'Invalid pack entry');
    check(!names.has(entry.name),'Duplicate pack name');
    names.set(entry.name,entry);
    hashes.set('sha256:'+entry.sha256,entry);
  }
  function find(key) {
    const entry=names.get(key) ?? hashes.get(key);
    check(entry,'Unknown pack asset');
    return entry;
  }
  return {
    find,
    async read(key) {
      const entry=find(key);
      return verified(await read(entry.path),entry.sha256);
    }
  };
}

// User-selected files stay in memory. Hashes cover source bytes, independent
// of the post-decode name or image representation.
export async function localFiles(files) {
  const names=new Map(), hashes=new Map();
  for (const file of files) {
    const name=file.webkitRelativePath || file.name;
    check(typeof name==='string' && name && !names.has(name),'Duplicate or missing file name');
    const bytes=await fileBytes(file);
    names.set(name,file);
    hashes.set('sha256:'+await digest(bytes),file);
  }
  return async key=>{
    const file=names.get(key) ?? hashes.get(key);
    check(file,'No selected file for this key');
    return verified(await fileBytes(file),key.startsWith('sha256:')?key:null);
  };
}
