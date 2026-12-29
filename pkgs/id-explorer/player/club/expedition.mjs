import { figure } from "./motion.mjs";

const cream="#fff3d4", teal="#69ecc3", gold="#ffd375", ink="#142339";
const palettes = ["#71f3cd","#fe9d87","#b7adff","#ffd876"];
const helmet = [
  "...bbbb...", "..bggygb..", ".bgwwygbb.", ".byyyygbb.", "bgggwwgggb",
  ".bboooobb.", ".boybboyb.", ".boowwoob.", "..bbbbbb..", ".bgbccbb..",
  "bybccccbyb",".bbgbgbbb.", "..bb..bb.."
];
function miner(c,x,y,u,carrying) {
  const colors={b:"#121428",o:"#c8754e",y:gold,w:"#fffbda",g:"#e28241",c:"#58cddd"};
  const p=u/15;
  figure(c,"actor","miner",x,y,u,u);
  c.fillStyle="#0715279e";
  c.beginPath(); c.ellipse(x,y+6*p,p*6,p*1.2,0,0,7); c.fill();
  for(const [i,row] of helmet.entries()) for(const [j,s] of [...row].entries()){
    if(s===".") continue;
    c.fillStyle=colors[s]; c.fillRect(x+(j-5)*p,y+(i-6.5)*p,p+.2,p+.2);
  }
  if(carrying) gem(c,x+u*.27,y-u*.07,u*.42);
}
function gem(c,x,y,u) {
  for(const [i,col] of ["#ff9477","#ed6694","#ffda92","#fff7df"].entries()){
    const a=i*Math.PI/2;
    c.fillStyle=col; c.beginPath(); c.moveTo(x,y);
    for(const t of [a,a+Math.PI/2]) c.lineTo(x+u*.43*Math.cos(t),y+u*.46*Math.sin(t));
    c.fill();
  }
}
const has = (list,x,y)=>list.some(([i,j])=>x===i&&y===j);
export function expedition(c,id,v,s,bind){
  const map=id==="territory", life=id==="cells", hall=id==="basalt-borough", mine=id==="colony";
  const cols=s.width||4, rows=s.height|| (mine?2:3);
  const unit=Math.min(416/cols,212/rows), ox=240-cols*unit/2, oy=143-rows*unit/2;
  const bg=c.createLinearGradient(0,0,0,288);
  bg.addColorStop(0,life?"#174747":"#31345a");
  bg.addColorStop(1,life?"#092331":"#111329");
  c.fillStyle=bg; c.fillRect(0,0,480,288);
  const label=(x,y,txt,color=cream,size=14)=>{
    c.fillStyle=color; c.font="bold "+size+"px monospace"; c.textAlign="center";c.textBaseline="middle";
    c.fillText(txt,x,y,456);
  };
  const headline=hall?"District "+s.stage+"   ·   "+s.stars+" stars   ·   "+s.moves+"/"+s.par+" moves" :
    map?"CLAIMS    "+(s.seats.map(a=>a.mark+" "+a.cells).join("    ")||"Choose a seat") :
    life?"Generation "+s.generation+"   /   "+s.live.length+" living":
    mine?"Ore stored  "+s.stored_ore+"/2   ·   Pack  "+s.pack_ore+"/1" :
    "Soil cleared  "+s.cleared_count+"/3";
  label(240,19,headline,gold,16);
  for(let j=0;j<rows;j++)for(let i=0;i<cols;i++){
    const x=ox+(i+.5)*unit,y=oy+(j+.5)*unit,u=unit;
    const tile=(dx,dy,w,h,col)=>{c.fillStyle=col;c.fillRect(x+u*dx,y+u*dy,u*w,u*h)};
    tile(-.49,-.44,.98,.98,"#0a1125");
    tile(-.48,-.49,.96,.94,life?"#215356":map?"#273b56":(i+j)%2?"#584565":"#614d68");
    tile(-.46,-.48,.92,.035,"#ffffff28");
    if(map){
      const key=s.grid[j*cols+i], cursor=s.seats.find(a=>a.x===i&&a.y===j);
      figure(c,"tile",key,x,y,u-2,u-2,Boolean(cursor));
      if(key!=="."){
        tile(-.42,-.42,.84,.80,palettes[(key.charCodeAt(0)-65)%4]);
        label(x,y,key,ink,15);
      } else tile(-.04,-.04,.08,.08,"#8ba8bc");
      if(cursor){c.strokeStyle=cream;c.lineWidth=2;c.strokeRect(x-11,y-11,22,22)}
      bind(x-u/2,y-u/2,u,u,JSON.stringify({kind:"Claim",x:i,y:j}));
    } else if(life){
      const alive=has(s.live,i,j);
      figure(c,"cell",alive?1:0,x,y,u-4,u-4);
      if(!alive) { tile(-.04,-.04,.08,.08,"#429190");continue; }
      for(let r=0;r<6;r++){
        const a=r*Math.PI/3+.2;
        c.fillStyle=r%2?"#5dd6a0":teal;c.beginPath();
        c.ellipse(x+9*Math.cos(a),y+9*Math.sin(a),9,5.4,a,0,7);c.fill();
      }
      c.fillStyle=gold; c.beginPath();c.arc(x,y,6,0,7);c.fill();
      tile(-.07,-.08,.11,.1,cream);
    } else {
      for(let k=0;k<6;k++)tile(((i*13+j*11+k*31)%81)/100-.42,((i*19+j*23+k*7)%80)/100-.4,.06,.04,"#31274788");
      let target=hall ? j===2&&i===s.exit : mine ? j===1&&i===0 : j===2&&i===3;
      if(target){
        tile(-.32,-.32,.64,.67,"#e19b5c");tile(-.24,-.24,.48,.59,"#233146");
        label(x,y,mine?"BASE":"OUT",teal,Math.floor(u*.19));
      }
      const soil=!mine&&!hall&&has(s.soil,i,j),stone=!hall&&!mine&&j===1&&i===3;
      if(soil||stone){
        figure(c,"tile",soil?"soil":"rock",x,y,u,u);
        for(let k=0;k<3;k++)for(let l=0;l<3;l++){
          const p=k*.29-.43,q=l*.29-.43;
          tile(p,q,.28,.27,stone?"#384059":"#ac5d43");
          tile(p+.01,q,.26,.05,stone?"#a7bbdc":"#ffb067");
          tile(p+.14,q+.13,.055,.05,stone?"#161e38":"#854437");
        }
      }
      const ore=mine&&has(s.ore_cells,i,j)||hall&&s.mines[j]===i;
      if(ore){figure(c,"tile","ore",x,y,u,u);gem(c,x,y,u*.8)}
      if(hall) {
        if(s.targets[j]===i) label(x,y,"✦",gold,u*.65);
        if(j>0&&i===0){
          c.fillStyle=(j===1?s.stair_01:s.stair_12)==="built"?teal:"#be8186";
          for(let n=0;n<3;n++)c.fillRect(x-u*.43,y-u*.50+n*5,5+n*5,3);
        }
        bind(x-u/2,y-u/2,u,u,"walk "+j+" "+i);
      }
      const actor=hall?[s.worker.slot,s.worker.depth]:mine?s.worker:s.digger;
      if(actor[0]===i&&actor[1]===j) miner(c,x,y,u,s.pack_ore);
    }
  }
  label(240,267,hall?"Basalt "+s.basalt_available+"   ·   "+s.lit+"/"+s.beacons+" lights":
    map?"Tap the land to claim a square":life?"Step to grow the colony":s.phase.toUpperCase(),teal);
  return true;
}
