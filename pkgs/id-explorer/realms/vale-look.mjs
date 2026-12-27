// Look codes use six base-six digits, low to high. Their order is part of
// the save format. A missing code is the original teal explorer.
const fields = ["skin","hair","cut","coat","scarf","hat"];
const labels = ["Skin tone","Hair color","Hair style","Jacket","Scarf","Headwear"];
const options = [
  ["Warm sand","Rose","Ochre","Sienna","Umber","Deep brown"],
  ["Walnut","Golden","Copper","Midnight","Silver","Lilac"],
  ["Fringe","Curls","Twin braids","Swept","Topknot","Spikes"],
  ["Lagoon","Wildberry","Pine","Cobalt","Amethyst","Autumn"],
  ["Marigold","Rose","Sea glass","Cloud","Periwinkle","Red"],
  ["Fox hood","Bare","Feather","Trail hat","Sun crown","Wool cap"]
];
const skinTones = [
  ["#d08969","#ffcb93","#ffe5bc"], ["#db9688","#ffdbbf","#fff1d2"],
  ["#ad5b43","#e8a35e","#ffc785"], ["#9d4b3b","#cf805e","#f8ae70"],
  ["#6b3831","#a66240","#d58b5b"], ["#472734","#783f38","#b9704d"]
];
const hairTones = [
  ["#4a2633","#774632","#b06d41"], ["#ab5631","#f4ae46","#ffe893"],
  ["#802d2a","#d4552d","#ff9142"], ["#14192b","#32304a","#585979"],
  ["#6c6483","#c3c2d7","#fffbf2"], ["#542f6a","#925faa","#e796c3"]
];
const jackets = [
  ["#264775","#2388a0","#62d6ca"], ["#772747","#c53d5b","#ff837d"],
  ["#1a5045","#449760","#acda69"], ["#253880","#376dd6","#74baff"],
  ["#583984","#9763c5","#d6a1ff"], ["#9a432d","#df6732","#ffc456"]
];
const scarves = [
  ["#d95a23","#ffad38","#ffe985"], ["#b23865","#ff83a1","#ffd1cb"],
  ["#209b84","#67e8bb","#c1ffda"], ["#a3a9b6","#ffecd2","#fffff4"],
  ["#595ba8","#97a8ff","#dfdcff"], ["#972436","#f23d38","#ff9573"]
];
const swatches = [skinTones,hairTones,null,jackets,scarves,null];
const ink="#151d34", white="#fffdec", gold="#ffc458";

export const validLook = n => Number.isInteger(n) && n>=0 && n<46656;
function unpack(n) {
  n=validLook(n)?n:0;
  return fields.map(()=>{const digit=n%6; n=Math.floor(n/6); return digit;});
}
const pack = a => a.reduceRight((x,d)=>x*6+d,0);

// These pixels are shared between the full figure on the trail, its
// portrait and each cut and hat thumbnail. Right-facing pixels are mirrored
// by the map renderer for a left-facing step.
export function drawLook(p,look,frame,facing,moving,blink,peer=false) {
  const [tone,tint,cut,coatColor,accent,hat]=unpack(look);
  const [skinDark,skin,skinLight]=skinTones[tone];
  const [lo,hair,shine]=hairTones[tint];
  const [dark,coat,high]=jackets[coatColor];
  const [fold,scarf,edge]=scarves[accent];
  const back=facing==="up", side=facing==="left"||facing==="right";
  const sway=moving ? [0,2,0,-2][frame] : 0;
  const y=moving ? -(frame%2) : Number(frame===2);
  const q=(x,t,w,h,c)=>p(x,t+y,w,h,c);

  // Cuffed boots, long scarf, travel coat and a brass-clasp pack.
  for(const [foot,step] of [[10,sway],[17,-sway]]){
    const x=foot+(side?step:0);
    p(x,21,6,8-Math.max(0,step),ink);
    p(x+1,22,4,5-Math.max(0,step),"#80463f");
    p(x+1,26-Math.max(0,step),4,1,"#e7a35e");
    if(side){p(x+4,26-Math.max(0,step),3,3,ink);p(x+4,26-Math.max(0,step),2,1,"#e7a35e");}
  }
  if(side||moving) {
    const k=frame%2;
    q(1,15-k,11,5,ink);q(2,16-k,10,3,fold);
    q(1,14-k,6,4,ink);q(2,15-k,8,2,scarf);q(3,15-k,2,1,edge);
  }
  q(8,13,16,12,ink);q(6,16,20,7,ink);
  q(9,15,14,8,dark);q(11,16,10,7,coat);q(14,17,2,5,high);
  for(const x of [7,21]) {
    q(x,17,4,5,dark);q(x,17,3,3,coat);q(x,17,3,1,high);
    q(x,20,3,2,skin);q(x,20,1,1,skinLight);
  }
  q(10,21,12,2,"#5d3641");q(15,21,3,2,gold);q(15,21,1,1,white);
  q(9,15,14,4,fold);q(10,16,12,2,scarf);q(11,16,6,1,edge);
  q(11,18,3,4,scarf);q(11,20,3,1,edge);
  if(back||side) {
    const x=back?10:5,w=back?12:6;
    q(x,16,w,8,ink);q(x+1,17,w-2,6,"#935435");
    q(x+1,17,w-2,3,"#ce844d");q(x+1,17,w-2,1,"#f9c477");
    q(x+w/2-1,19,2,2,gold);
  }

  // Hair and face. Keep the fringe low enough to show beneath every hat.
  const dx=side?3:0;
  q(8,2,16,15,ink);q(6,5,20,9,ink);q(10,1,12,2,ink);
  q(9,3,14,13,lo);q(7,6,18,7,hair);
  q(10,3,12,8,hair);q(11,3,6,2,shine);
  if(!back){
    const x=10+dx;
    q(x,8,12,8,skinDark);q(x+1,9,10,6,skin);q(x+2,9,8,1,skinLight);
    q(x-1,11,2,3,skinDark);q(x-1,11,2,2,skin);
    for(const eye of (side?[x+7]:[x+2,x+8])){
      q(eye,11,2,blink?1:3,ink);
      if(!blink)q(eye,11,1,1,white);
    }
    q(x+1,13,1,1,skinLight);q(x+(side?9:5),14,2,1,skinDark);
  } else {
    q(9,7,14,6,hair);q(11,8,2,4,shine);q(18,10,2,4,lo);
  }
  if(cut===0) {
    q(8+dx,6,7,3,hair);q(10+dx,7,3,3,hair);q(11+dx,7,2,2,shine);
    q(15+dx,7,3,2,hair);
  }else if(cut===1){
    for(const [x,t] of [[5,6],[6,3],[11,1],[17,1],[21,3],[22,6],[10,5],[16,5]]){
      q(x,t,5,5,lo);q(x,t,4,4,hair);q(x+1,t,2,1,shine);
    }
  }else if(cut===2){
    for(const x of side?[8]:[6,22]){
      q(x,9,5,10,ink);
      for(let i=0;i<3;i++){
        q(x+1+i%2,9+i*3,3,3,hair);q(x+1+i%2,9+i*3,2,1,shine);
      }
      q(x+1,16,3,2,scarf);q(x+1,18,2,1,lo);
    }
    q(10+dx,6,4,3,hair);q(10+dx,7,3,1,shine);
  }else if(cut===3){
    for(let i=0;i<4;i++){
      q(6+dx+i*3,6-i,7,5,hair);q(7+dx+i*3,6-i,3,1,shine);
    }
  }else if(cut===4){
    const x=side?3:7;
    q(x,1,8,8,ink);q(x+1,0,6,2,ink);q(x+1,2,6,6,hair);q(x+2,2,3,2,shine);
    q(x+4,6,5,2,scarf);q(10+dx,7,4,2,hair);
  }else{
    for(const x of [7,12,17,22]){
      q(x,0,3,5,ink);q(x+1,2,2,4,hair);q(x+1,2,1,2,shine);
    }
    q(15+dx,6,3,4,hair);q(11+dx,6,2,3,hair);
  }

  if(hat===0){
    q(7,2,18,5,ink);q(8,3,16,4,coat);q(9,3,10,1,high);
    for(const x of [7,20]){
      q(x,0,5,6,ink);q(x+1,1,3,4,high);q(x+2,2,2,3,coat);
    }
    q(13,4,6,2,dark);q(15,4,2,3,gold);
    if(back){q(8,6,16,8,coat);q(15,6,2,7,dark);q(10,7,2,4,high);}
  }else if(hat===2){
    q(7,5,18,3,ink);q(8,5,16,2,scarf);
    for(let i=0;i<4;i++){q(4+i,-3+i*2,5,4,ink);q(5+i,-2+i*2,3,3,high);}
    q(5,0,2,3,white);q(9,5,2,2,gold);
  }else if(hat===3){
    q(3,5,26,4,ink);q(5,6,22,2,"#bb6a38");q(7,6,14,1,"#ffdd83");
    q(9,-1,14,7,ink);q(11,-3,10,3,ink);q(10,0,12,5,"#d58443");
    q(12,-2,8,3,"#f6b856");q(11,1,8,2,"#f6b856");q(10,4,12,2,scarf);
  }else if(hat===4){
    q(7,2,18,6,ink);q(8,3,16,4,"#ea8031");q(8,3,16,2,gold);
    for(const [x,t] of [[7,-1],[14,-3],[21,-1]]){
      q(x,t,4,5-t,ink);q(x+1,t+1,2,5-t,gold);q(x+1,t+1,1,2,white);
    }
    q(14,3,4,4,fold);q(15,3,2,3,scarf);q(15,3,1,1,white);
  }else if(hat===5){
    q(7,1,18,5,ink);q(10,-2,12,4,ink);q(11,-1,10,4,coat);q(8,2,16,4,coat);
    q(5,4,22,4,ink);q(6,5,20,2,scarf);q(8,5,9,1,edge);
    q(9,2,10,1,high);q(17,-4,6,5,ink);q(18,-4,4,4,white);q(19,-5,2,6,white);
  }
  // The lamp swings with the stepping hand. A small diamond marks a peer
  // even if two people choose identical clothes.
  const x=25,t=22-sway;
  q(x-4,t-4,9,9,"#ffc84632");q(x-3,t-3,7,7,ink);q(x-1,t-5,3,3,"#5d3641");
  q(x-2,t-2,5,5,frame===1?"#ff9933":gold);q(x-1,t-2,2,4,"#fff0bd");q(x,t,1,1,white);
  if(peer){
    q(13,-11,6,6,ink);q(11,-9,10,2,ink);
    q(15,-11,2,6,"#85f3d4");q(13,-9,6,2,"#85f3d4");q(15,-9,2,2,white);
  }
}

function brush(canvas) {
  const ctx=canvas.getContext("2d");
  ctx.clearRect(0,0,canvas.width,canvas.height);
  return (x,y,w,h,color)=>{ctx.fillStyle=color;ctx.fillRect(x,y,w,h);};
}
function drawPortrait(canvas,code,facing) {
  const p=brush(canvas);
  // Starlit clearing with a small patch of grass under the boots.
  p(0,0,56,44,"#112737");p(0,20,56,19,"#193745");p(0,28,56,10,"#214953");
  for(const [x,y] of [[7,5],[10,16],[3,21],[43,14],[49,8],[41,6],[31,2]]){
    p(x,y,1,1,"#ffdf9f");
    if(x%7===0){p(x-1,y,3,1,gold);p(x,y-1,1,3,gold);p(x,y,1,1,white);}
  }
  for(const [x,y] of [[0,28],[10,33],[16,36],[43,31],[48,24],[55,27]]){
    p(x-1,y,3,40-y,"#12373b");p(x-3,y+4,7,36-y,"#12373b");p(x-5,y+9,11,32-y,"#12373b");
  }
  p(0,39,56,5,"#162f35");p(4,38,48,4,"#29544a");p(10,36,36,5,"#3f7b57");
  p(14,36,28,2,"#64a25a");p(16,37,24,2,"#224245");p(18,38,20,2,"#224245");
  for(const [x,y] of [[7,36],[11,33],[45,35],[49,38]]){
    p(x,y,1,5,"#699955");p(x+1,y+3,1,1,"#b0da65");
    p(x-1,y,3,1,"#ffd888");p(x,y-1,1,3,"#ffbb63");
  }
  drawLook((x,y,w,h,c)=>p(12+(facing==="left"?32-x-w:x),9+y,w,h,c),
    code,0,facing,false,false);
  canvas.dataset.lookCode=String(code);
}
function chip(canvas,i,digits,choice) {
  const p=brush(canvas), colors=swatches[i];
  if(colors) {
    const [shade,mid,light]=colors[choice];
    p(4,2,22,24,ink);p(2,4,26,20,ink);
    p(5,3,20,22,shade);p(3,5,24,18,shade);
    p(5,4,18,17,mid);p(4,6,21,13,mid);
    p(6,4,15,2,light);p(4,6,3,5,light);p(19,20,4,1,shade);
    if(i===3){p(13,4,3,19,shade);p(11,16,7,4,gold);p(12,17,5,2,ink);}
    if(i===4)for(let x=5;x<22;x+=5){p(x,18,2,6,light);p(x,22,2,4,mid);}
  } else {
    const sample=digits.slice();
    sample[i]=choice;
    if(i===2)sample[5]=1;
    drawLook((x,y,w,h,c)=>p(x-1,y+7,w,h,c),pack(sample),0,"down",false,false);
  }
}

export function wardrobe(v) {
  const saved=validLook(v.player.look)?v.player.look:0;
  return '<section class="v-style" aria-label="Customize your explorer"><h3>Trail wardrobe</h3>'+
    '<div class="v-mirror"><canvas id="vPortrait" width="56" height="44" aria-label="Outfit preview"></canvas>'+
    '<div><button type="button" id="vSpinLook">Turn ↻</button><button type="button" id="vShuffleLook">Surprise me</button></div></div>'+
    fields.map((key,i)=>'<div class="v-fabric" role="group" aria-label="'+labels[i]+'"><div><b>'+labels[i]+
      '</b><span data-picked="'+key+'"></span></div>'+options[i].map((name,d)=>
      '<button type="button" data-look="'+key+'" data-pick="'+d+'" aria-label="'+name+'" title="'+name+
      '"><canvas aria-hidden="true" width="30" height="28"></canvas></button>').join("")+'</div>').join("")+
    '<div class="v-fit"><button type="button" id="vRevertLook" disabled>Undo</button>'+
    '<button type="button" class="primary" id="vApplyLook" data-cmd="dress '+saved+'" disabled>Wearing now</button></div>'+
    '<p>Change your look for free. Other players in this town see your outfit.</p></section>';
}

// A guest can receive a refreshed town while choosing a hat. Keep the local
// preview on that panel until the host confirms a new outfit.
const drafts=new WeakMap();
export function bindWardrobe(container,v) {
  const root=container.querySelector(".v-style");
  if(!root)return;
  const saved=validLook(v.player.look)?v.player.look:0;
  const key=v.world+"-"+v.me+"-"+saved;
  const previous=drafts.get(container);
  const draft=previous?.key===key?previous:{key,code:saved,turn:0};
  drafts.set(container,draft);
  const $=s=>root.querySelector(s);
  const apply=$("#vApplyLook"),undo=$("#vRevertLook");
  const picks=root.querySelectorAll("[data-look]");
  const faces=["down","right","up","left"];
  function refresh(){
    const digits=unpack(draft.code);
    const changed=draft.code!==saved;
    drawPortrait($("#vPortrait"),draft.code,faces[draft.turn]);
    for(const button of picks) {
      const i=fields.indexOf(button.dataset.look),choice=Number(button.dataset.pick);
      button.setAttribute("aria-pressed",String(choice===digits[i]));
      chip(button.querySelector("canvas"),i,digits,choice);
      if(choice===digits[i])$('[data-picked="'+fields[i]+'"]').textContent=options[i][choice];
    }
    undo.disabled=!changed;
    apply.disabled=!changed||!!apply.dataset.wait;
    apply.dataset.cmd="dress "+draft.code;
    apply.textContent=changed?"Wear outfit":"Wearing now";
  }
  for(const button of picks)button.onclick=()=>{
    const digits=unpack(draft.code);
    digits[fields.indexOf(button.dataset.look)]=Number(button.dataset.pick);
    draft.code=pack(digits);
    refresh();
  };
  $("#vSpinLook").onclick=()=>{draft.turn=(draft.turn+1)%4;refresh();};
  $("#vShuffleLook").onclick=()=>{draft.code=(draft.code+1+Math.floor(Math.random()*46655))%46656;refresh();};
  undo.onclick=()=>{draft.code=saved;refresh();};
  refresh();
}
