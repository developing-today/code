// Cloud Cobbler's host reads Roc records only. Board geometry is derived
// from the two lane strings, so touch, text and world hosts share a route.
const ns = "http://www.w3.org/2000/svg";
function svg(parent, name, attrs, label) {
  const el = document.createElementNS(ns,name);
  for (const [key,value] of Object.entries(attrs)) el.setAttribute(key,value);
  if (label) el.textContent = label;
  parent?.append(el);
  return el;
}
function paragraph(text) {
  const p=document.createElement("p");
  p.textContent=text;
  return p;
}
const weather = [
  ["#2454a2","#82d6eb","#ffeac9"], ["#3e367f","#c87ba4","#ffd595"],
  ["#141844","#425bad","#7adeca"], ["#682f6b","#dd6857","#ffcc85"],
];
function region(board,x,y,w,h) {
  return svg(board,"g",{transform:"translate("+x+" "+y+") scale("+w+" "+h+")"});
}
function path(node,d,fill,attrs) {
  return svg(node,"path",{d,fill,...attrs});
}
function circle(node,cx,cy,r,fill) {
  return svg(node,"circle",{cx,cy,r,fill});
}
function bob(node,dy,enabled) {
  if (enabled) svg(node,"animateTransform",{attributeName:"transform",type:"translate",
    values:"0 0;0 "+dy+";0 0",dur:"2.6s",repeatCount:"indefinite"});
}
function backdrop(board,r,night) {
  const colors = weather[Math.floor((r.stage-1)/3)];
  const fade = svg(svg(board,"defs",{}),"linearGradient",{id:"sky-fade",x1:0,x2:0,y1:0,y2:1});
  colors.forEach((color,i)=>svg(fade,"stop",{offset:i/2,"stop-color":color}));
  svg(board,"rect",{width:640,height:320,rx:22,fill:"url(#sky-fade)"});
  const x=460+r.stage*9;
  for (const radius of [73,56,39]) {
    circle(board,x,77,radius,"#fff4c8").setAttribute("opacity",radius===39?1:.16);
  }
  for(let i=0;i<30;i++) {
    const sx=19+(193*i+r.stage*13)%599, sy=18+(47*i)%134;
    circle(board,sx,sy,i%5===0?2.3:1.2,"#fff9e4").setAttribute("opacity",night ? .9 : .56);
  }
  for(let i=0;i<6;i++){
    const rock=region(board,63+100*i,225-(i*19+r.stage*9)%51,.85,1.16);
    path(rock,"M-65 30 L-48 -23 L-29 -26 L-12 -77 L7 -70 L21 -38 L50 -33 L65 30 Z",
      "#534e86",{opacity:.23});
    path(rock,"M-28 -31 L-12 -77 L7 -70 L12 -54 L-3 -58 L-8 -47 L-18 -50 Z",
      "#fffaf5",{opacity:.38});
  }
  for(let i=0;i<9;i++){
    const puff=region(board,44+69*i,289-(i*11+r.stage*7)%43,1.1,1);
    path(puff,"M-40 12 Q-43 -4 -28 -8 Q-30 -28 -8 -26 Q8 -42 23 -14 Q41 -14 47 9 L47 29 L-40 29 Z","#fff9fc",{opacity:.56});
  }
  for(let i=0;i<3;i++) {
    const gull=region(board,220+i*34,34+(i%2)*12,.8,.8);
    path(gull,"M-13 0 Q-6 -4 0 4 Q7 -4 13 0","none",{stroke:"#192948","stroke-width":3,"stroke-linecap":"round"});
  }
}
function platform(g,code,storm,animate,bridge) {
  if (code==="~") {
    if (bridge) {
      path(g,"M-20 0 Q0 11 20 0 M-20 7 Q0 18 20 7","none",{stroke:"#f78257","stroke-width":5});
      path(g,"M-20 1 L-12 11 L-4 5 L4 11 L12 4 L20 9","none",{stroke:"#fff2ab","stroke-width":3});
    } else {
      path(g,"M-14 8 Q-7 1 0 8 T14 8","none",{stroke:"#264874","stroke-width":5,"stroke-dasharray":"4 3"});
    }
    return;
  }
  path(g,"M-22 -2 H22 Q25 8 18 14 Q17 24 4 21 Q0 29 -9 21 Q-22 21 -22 11 Z","#467999");
  path(g,"M-22 0 Q-23 14 -13 14 Q-5 22 0 16 Q11 21 17 14 Q24 13 22 0 Z","#a8dcf6");
  path(g,"M-22 0 Q-14 -11 -7 -6 Q-2 -12 9 -7 Q17 -10 22 0 Q18 9 10 6 Q0 13 -10 6 Q-17 10 -22 0 Z","#fbfbfc");
  if (code==="#") {
    path(g,"M-16 0 L-20 -22 L-11 -42 L10 -39 L19 -23 L16 0 Z","#302845",{stroke:"#fff7e3","stroke-width":2});
    path(g,"M-17 -22 L-11 -42 L10 -39 L2 -23 Z","#726093");
    path(g,"M-7 -22 L7 -8 M7 -22 L-7 -8","none",{stroke:"#ffadb5","stroke-width":4});
  } else if(code==="*") {
    const jewel=svg(g,"g",{});
    bob(jewel,-5,animate);
    path(jewel,"M0 -39 L14 -23 L0 -7 L-14 -23 Z","#ffc644",{stroke:"#632e50","stroke-width":3});
    path(jewel,"M0 -36 L0 -21 L-11 -23 Z","#fff9b8");
    path(jewel,"M0 -21 L11 -23 L0 -10 Z","#e88338");
  } else if(code==="!") {
    circle(g,0,-21,18,storm?"#9e204a":"#344673");
    path(g,"M2 -38 L-10 -18 H-1 L-6 -5 L12 -25 H4 L9 -38 Z",storm?"#ffea7c":"#adceff");
  } else if(code==="P") {
    path(g,"M-10 0 V-48","none",{stroke:"#202646","stroke-width":5});
    path(g,"M-10 -47 L19 -39 L-10 -25 Z","#ff5f56",{stroke:"#fffce2","stroke-width":2});
    circle(g,-1,-38,3.5,"#fffce2");
  }
}
function cobbler(g,fallen,animate) {
  const puppet=svg(g,"g",{});
  bob(puppet,-3,animate && !fallen);
  const avatar = region(puppet,0,fallen?20:-2,1,1);
  if(fallen) avatar.setAttribute("transform","translate(0 25) rotate(45)");
  path(avatar,"M-12 -26 Q-23 -28 -28 -21 L-22 -20 L-28 -12 Q-14 -14 -7 -19 Z","#ef574b");
  path(avatar,"M-12 -5 L-11 -25 H11 L14 -6 L21 -5 Q27 2 16 2 H-14 Z","#683a39");
  path(avatar,"M-12 -23 H12 L9 -6 H-10 Z","#ffab41");
  path(avatar,"M-8 -22 L4 -9 M4 -22 L-8 -9","none",{stroke:"#fff0bb","stroke-width":3});
  circle(avatar,0,-38,19,"#183356");
  circle(avatar,1,-38,16,"#59e2cd");
  path(avatar,"M-17 -34 Q-15 -45 5 -45 Q22 -45 20 -34 Q19 -23 4 -23 Q-13 -22 -17 -34","#1b2945");
  for(const x of [1,12]) circle(avatar,x,-34,3,"#fff9e0");
  path(avatar,"M-18 -47 Q-12 -62 2 -56 L10 -50 H23 Q17 -45 6 -45 Z","#f86651");
  circle(avatar,-6,-57,5,"#fff1bc");
}

const words = {"#":"wall","-":"safe cloud","~":"gap","*":"sunstone","!":"storm","P":"flag"};
function advice(r,ahead,other,storm) {
  if(r.phase==="complete") return r.stage===12
    ? "Journey complete · "+r.stars+" of 36 stars. Retry this sky to improve your route."
    : "Flag reached · "+r.earned+" of 3 stars. Choose Next sky or retry for a better score.";
  if(r.phase==="fallen") return ({
    lightning:"Struck by lightning.", nightfall:"Night fell after 48 moves.",
  }[r.outcome] || "You fell through a gap.") + " Undo one move or retry this sky.";
  if(r.outcome==="stitch-expired") return "The bridge faded. Stitch again before crossing a gap.";
  if(r.outcome==="no-gap") return "There's no gap ahead. Walk east or change lanes.";
  if (ahead==="#") return "A wall blocks this lane. Switch lanes here or undo to take another route.";
  if (ahead==="~") return r.stitch_active && r.bridge===r.player_x+1
    ? "Bridge ready · Walk east now. It expires on turn "+r.stitch_expires_at+"."
    : "Stitch the gap ahead, then walk east.";
  if (ahead==="!" && storm) return "Lightning next turn! Wait once before walking east.";
  if (other==="*" && !r.picked) return "Change lane here to pick up a sunstone.";
  if (r.stage===1) return "Walk east to the red flag. Each action takes one turn.";
  return "Collect every sunstone and finish at or below par for three stars.";
}

export function renderCloud(surface,r) {
  const lanes = r.stage===1 ? [r.top] : [r.top,r.bottom];
  const thunder=(r.tick+1)%3===0;
  const ahead=lanes[r.lane][r.player_x+1];
  const across=lanes[1-r.lane]?.[r.player_x];
  const animate=!matchMedia("(prefers-reduced-motion: reduce)").matches;
  const board=svg(null,"svg",{class:"midway-scene sky-scene",viewBox:"0 0 640 320",width:"100%",role:"img",
    "aria-label":"Sky "+r.stage+" of 12. "+r.stage_name+". "+(r.lane?"Lower":"Upper")+" lane. "+
      (ahead?"East: "+words[ahead]+". ":"")+(across?"Other lane: "+words[across]+". ":"")+
      (thunder?"Lightning next turn.":"Clear next turn.")});
  backdrop(board,r,r.stage>=7);
  const step = Math.min(105,570/(r.top.length-3));
  const start=320-step*(r.top.length-3)/2;
  const cx=x=>start+step*(x-2);
  const cy=lane=>r.stage===1?213:lane?255:131;
  const scale=Math.min(step/46,1.42);
  if(lanes.length===2) {
    path(board,"M"+cx(r.player_x)+" 64 V284","none",{stroke:"#fff7bf","stroke-width":4,"stroke-dasharray":"6 9",opacity:.8});
  }
  lanes.forEach((row,i)=>{
    for (let x=2;x<row.length;x++) {
      const g=region(board,cx(x),cy(i),scale,scale);
      const code=row[x]==="*" && (x<r.player_x || x===r.player_x && r.picked) ? "-" : row[x];
      if (x<r.player_x) g.setAttribute("opacity",.46);
      platform(g,code,thunder,animate,Boolean(r.stitch_active) && r.lane===i && r.bridge===x);
    }
  });
  cobbler(region(board,cx(r.player_x),cy(r.lane),scale,scale),r.phase==="fallen",animate);
  const heading=document.createElement("strong");
  heading.textContent="Sky "+r.stage+"/12 · "+r.stage_name+" · ★ "+r.stars;
  const tally=paragraph("Turn "+r.tick+" · Par "+r.par+" · ◆ "+r.gold+"/"+r.goal+
    (r.stage>=5 ? (thunder ? " · ⚡ Strike next" : " · Clear next") : ""));
  const guide=paragraph(advice(r,ahead,across,thunder));
  guide.setAttribute("role","status");
  surface.replaceChildren(heading,tally,board,guide);
}
