// One live surface per game. Thumbnails use no listeners or game logic.
import { drawChecker } from "./checker.mjs";
import { drawParlor } from "./parlor.mjs";
import { drawRetro, wireRetro } from "./retro.mjs";
import { expedition } from "./expedition.mjs";

function renderer(id) {
  if (["territory","cells","burrow","colony","basalt-borough"].includes(id)) return expedition;
  if (["chess","checkers","mancala","tic-tac-toe","connect-four","reversi","go","backgammon","battleship"].includes(id)) return drawChecker;
  if (["bridge","hearts","spades","patience","codenames","yacht","craps","farkle"].includes(id)) return drawParlor;
  return drawRetro;
}

export function atlas(id,send,vertical=()=>false) {
  const canvas=document.createElement("canvas");
  const c=canvas.getContext("2d",{alpha:false});
  const draw=renderer(id);
  let zones=[];
  canvas.className="midway-scene atlas-art";
  canvas.setAttribute("aria-hidden","true");
  if(send && draw===drawRetro) wireRetro(canvas,id,send);
  if(send && draw!==drawRetro) canvas.addEventListener("click",event=>{
    const r=canvas.getBoundingClientRect();
    const scale=Math.min(r.width/480,r.height/288);
    const x=(event.clientX-r.left-r.width/2)/scale+240;
    const y=(event.clientY-r.top-r.height/2)/scale+144;
    for(let i=zones.length-1;i>=0;i--){
      const [a,b,w,h,command]=zones[i];
      if(x<a||y<b||x>=a+w||y>=b+h) continue;
      const value=typeof command==="function"?command():command;
      const keys=Array.isArray(value)?value:[value];
      for(const key of keys) if(typeof key==="string"&&key.length) send(key);
      return;
    }
  });
  const bind=(...args)=>zones.push(args);
  return (view,state,scale=window.devicePixelRatio||1)=>{
    if(!c) return null;
    const density=Math.max(1,Math.min(3,scale));
    const upright=(id==="asteroids" || id==="pacifism") && vertical();
    const width=upright ? 260 : 480;
    const height=upright ? (id==="asteroids" ? 500 : 400) : 288;
    if(canvas.width!==Math.round(width*density) || canvas.height!==Math.round(height*density)){
      canvas.width=Math.round(width*density);
      canvas.height=Math.round(height*density);
    }
    canvas.midwayFigures=[];
    zones=[];
    c.save();
    try {
      c.setTransform(canvas.width/width,0,0,canvas.height/height,0,0);
      c.fillStyle="#0e1a2e";
      c.fillRect(0,0,width,height);
      c.beginPath();
      if(draw(c,id,view,state,bind,upright)===false) return null;
      if(zones.length) canvas.classList.add("selectable");
      return canvas;
    } catch(e) {
      console.warn("Using native view for "+id,e);
      return null;
    } finally {
      c.restore();
    }
  };
}
