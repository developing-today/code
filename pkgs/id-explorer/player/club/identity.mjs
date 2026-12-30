import {decodePortrait, drawPortrait, portraitFor, validPortrait} from "../../community/portraits.mjs";

// Only the immutable account ID supplies the default name and true color.
// Other clients can map the same number to their own accessible palette.
const names=[
  "Sprout","Comet","Otter","Finch","Dawn","Ember","Moth","Clover",
  "Badger","Juniper","Lynx","Robin","Heron","Sparrow","Swift","Falcon",
  "Moss","Willow","Pine","Maple","Fern","Aspen","Oak","Cedar",
  "Reef","Orca","Seal","Manta","Whale","Turtle","Dolphin","Minnow",
  "Fox","Owl","Panda","Wolf","Crane","Magpie","Puffin","Lark",
  "Iris","Sage","Aster","Basil","Poppy","Mint","Laurel","Thyme",
  "Moon","Nova","Orbit","Aurora","Star","Meteor","Pluto","Cosmos",
  "Cloud","Rain","Mist","Breeze","Lake","Brook","River","Spring",
];
export const personID=id=>typeof id==="string" && /^u-[0-9a-f]{64}$/.test(id) && id!=="u-"+"0".repeat(64);
export const trueColor=id=>parseInt(id.slice(-6),16);
// Stable order. Each 24-bit number selects a stem independently from
// the four-digit suffix. Preserve the original short codes and first cycle.
// Stored public aliases and private names always win over either generator.
const modifiers=[
  "Amber","Azure","Coral","Ivory","Quiet","Honey","Sunny","Lilac",
  "Polar","Cobalt","Lunar","Jade","Velvet","Silver","Golden","Rusty",
  "Cosmic","Ruby","Violet","Indigo","Snowy","Copper","Lucky","Dusky",
  "Cloudy","Winter",
];
export const legacyAlias=n=>names[n<10000?n%8:Math.floor(n/10000)%64]+" "+(n%10000);
export function defaultAlias(n){
  if(n<=649999)return legacyAlias(n);
  const index=Math.floor(n/10000)-65;
  return modifiers[Math.floor(index/64)]+" "+names[index%64]+" "+n%10000;
}
export const shortID=id=>id.slice(0,10)+"…"+id.slice(-8);
export const validName=name=>typeof name==="string" && /^[\p{L}\p{N}][\p{L}\p{N} ._-]{0,19}$/u.test(name);
export const validHue=h=>Number.isInteger(h) && h>=0 && h<360;
export const pickedColor=(id,hue,strict)=>!strict && validHue(hue) ? hue : trueColor(id)%360;
export const displayName=(id,alias,pet)=>pet||alias||defaultAlias(trueColor(id));
// The hue is a palette coordinate, never unfiltered hex text. Lift deep
// blues so the dark pattern stays legible even in the vivid palette.
export function colorCSS(h,palette){
  const [s,l]=palette==="soft"?[54,76]:palette==="bold"?[94,58]:[75,65];
  const lift=Math.round(12*Math.max(0,1-Math.abs(h-240)/60));
  return "hsl("+h+" "+s+"% "+(l+lift)+"%)";
}

// Quick choices span the wheel. They are an editing aid, not a guarantee
// of perceptual separation. The picker also supports every integer hue.
export const quickHues = Object.freeze([0,30,54,88,128,160,185,207,237,267,295,329]);

// Coordinate only the live cursor flags. Never change the profile, swatch or
// strict mode. Use ID order so packet arrival order cannot settle a collision.
export function cursorHues(rows,strict=false){
  const result=new Map(), used=new Set();
  const distance=(a,b)=>Math.min(Math.abs(a-b),360-Math.abs(a-b));
  const sorted=[...rows].sort((a,b)=>a.id<b.id?-1:a.id>b.id?1:0);
  for(const {id,hue} of sorted){
    if(result.has(id))continue;
    const preferred=pickedColor(id,hue,strict);
    if(strict || used.size===quickHues.length){result.set(id,preferred);continue;}
    const free=quickHues.filter(h=>!used.has(h));
    let next=free.reduce((a,b)=>distance(preferred,b)<distance(preferred,a)?b:a);
    // When two people chose the same shade, prefer the widest remaining gap.
    if(Array.from(used).some(h=>distance(h,preferred)<16)){
      const room=h=>Math.min(...Array.from(used,k=>distance(k,h)));
      next=free.reduce((a,b)=>room(b)>room(a)?b:a);
    }
    result.set(id,next);
    used.add(next);
  }
  return result;
}

// Uploaded pictures are exactly 32×32 raw RGB pixels. The server accepts
// no URLs, encoded files, metadata, HTML, CSS or scriptable image formats.
export const avatarSide=32;
export const symbols=["🌱","🦊","🐙","🦉","🐝","🐢","🌻","🪐","🌙","🌊","🍄","🦋"];
export const validAvatar=value=>typeof value==="string" &&
  (value==="" || value==="p1" || validPortrait(value) || symbols.includes(value) || (value.length===4096 && /^[A-Za-z0-9+/]+$/.test(value)));
export const validAbout=value=>typeof value==="string" && value.length<=180 &&
  !/[\p{Cc}\p{Cs}\p{Bidi_Control}\u2028\u2029]/u.test(value);

// A mirrored seven-row mark gives another cue when two people have the
// same hue or the viewer has difficulty distinguishing colors.
export function avatarBits(id){
  let bits=0;
  for(let i=2;i<66;i+=8)bits=Math.imul(bits^parseInt(id.slice(i,i+8),16),0x45d9f3b);
  return (bits^(bits>>>16))&0xfffffff;
}

export function drawAvatar(node,id,avatar,hue,palette){
  node.style.backgroundColor=colorCSS(hue,palette);
  node.classList.add("id-avatar");
  node.setAttribute("aria-hidden","true");
  if(!validAvatar(avatar))avatar="";
  if(!avatar || validPortrait(avatar)){
    drawPortrait(node,id,avatar ? decodePortrait(avatar) : portraitFor(id),hue,palette);
    return;
  }
  if(avatar==="p1")avatar="";
  if(symbols.includes(avatar)){node.textContent=avatar;return;}
  const tile=document.createElement("canvas");
  tile.width=tile.height=avatar?avatarSide:9;
  const g=tile.getContext("2d");
  if(!g)return;
  if(avatar){
    const rgb=atob(avatar),pixels=g.createImageData(avatarSide,avatarSide);
    for(let i=0,j=0;i<rgb.length;){
      for(let k=0;k<3;k++)pixels.data[j++]=rgb.charCodeAt(i++);
      pixels.data[j++]=255;
    }
    g.putImageData(pixels,0,0);
  }else{
    const bits=avatarBits(id)||0x6a6a6a6;
    g.fillStyle="#061522";
    for(let y=0;y<7;y++)for(let x=0;x<7;x++){
      if(bits & (1<<(y*4+Math.min(x,6-x))))g.fillRect(x+1,y+1,1,1);
    }
  }
  node.replaceChildren(tile);
}

// The rendering preference belongs to this client, even after an account switch.
const key="id.people.display.v1";
export function colorPolicy() {
  try {
    const data=JSON.parse(localStorage.getItem(key));
    return {strict:data?.strict===true,palette:["soft","bold"].includes(data?.palette)?data.palette:"standard"};
  } catch { return {strict:false,palette:"standard"}; }
}
export function savePolicy(policy) {
  localStorage.setItem(key,JSON.stringify({strict:policy.strict===true,palette:policy.palette}));
  window.dispatchEvent(new Event("id-color-policy"));
}
export const policyKey=key;

export function showAccountIds(){
  try {
    return localStorage.getItem("id.showAccountIds")==="1" &&
      !["1","true"].includes(localStorage.getItem("id.streamerMode"));
  } catch {return false;}
}
export function accountSuffix(id){
  return showAccountIds() && id ? " · #"+id.slice(-8) : "";
}
export function accountIdSetting(){
  const line=document.createElement("label"), toggle=document.createElement("input");
  line.className="id-check";
  toggle.type="checkbox";
  toggle.checked=showAccountIds();
  toggle.onchange=()=>{
    try {localStorage.setItem("id.showAccountIds",toggle.checked?"1":"0");} catch {}
    toggle.checked=showAccountIds();
    window.dispatchEvent(new CustomEvent("id-account-ids"));
  };
  line.append(toggle," Show account IDs");
  return line;
}
