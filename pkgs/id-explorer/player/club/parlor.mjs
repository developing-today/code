// Each renderer is a projection of the current seat's visible cards and
// public records. A deal, score, reveal or move must still go through Roc.
import { figure } from "./motion.mjs";

const ink="#132039", cream="#fff5d6", gold="#ffda78", mint="#87f9ce";
const red="#c8314d", sky="#8de3ff", seats=["n","e","s","w"];
const seatNames=["North","East","South","West"];
const directions=s=>seatNames[seats.indexOf(s)] || "Spectator";

function fill(c,y,h,a,b) {
  const g=c.createLinearGradient(0,y,0,y+h);
  g.addColorStop(0,a); g.addColorStop(1,b);
  return g;
}
function box(c,x,y,w,h,r,color) {
  c.fillStyle=color; c.beginPath(); c.roundRect(x,y,w,h,r); c.fill();
}
function dot(c,x,y,r,color) {
  c.fillStyle=color; c.beginPath(); c.arc(x,y,r,0,Math.PI*2); c.fill();
}
function text(c,value,x,y,size=16,color=cream,max=450) {
  c.textAlign="center"; c.textBaseline="middle";
  c.font="bold "+size+"px system-ui, sans-serif"; c.fillStyle=color;
  c.fillText(String(value),x,y,max);
}
function felt(c,top,bottom) {
  box(c,0,0,480,288,14,fill(c,0,288,"#f6bd71","#91523e"));
  box(c,3,3,474,282,12,"#3b2141");
  box(c,6,6,468,276,10,fill(c,6,276,top,bottom));
  for (let j=0;j<13;j++) for (let i=0;i<21;i++) {
    const x=15+i*22+9*(j%2),y=13+j*22;
    dot(c,x,y,1,"#f6ffff20");
    dot(c,x+1,y+1,1,"#08081c22");
  }
  for (const x of [6,474]) for(const y of [6,282]) dot(c,x,y,2,gold);
}
function button(c,x,y,w,h,title,active=true,lit=false,size=16) {
  box(c,x,y+2,w,h,6,"#09133088");
  box(c,x,y,w,h,6,lit ? mint : active ? "#accfdda8" : "#253953");
  box(c,x+1,y+1,w-2,h-2,5,lit ? "#125754" : active ? "#173353" : "#183044");
  text(c,title,x+w/2,y+h/2+1,size,lit ? mint : active ? cream : "#90a2ad",w-8);
}

// Bindings for tentative choices change only their small panel. In particular,
// tentative pass cards and bids never become shared commands until confirmed.
function local(c,change) {
  const transform=c.getTransform();
  return ()=>{
    const figures=c.canvas.midwayFigures;
    c.save(); c.setTransform(transform);
    c.canvas.midwayFigures=null;
    try { change(); } finally { c.canvas.midwayFigures=figures; c.restore(); }
    return [];
  };
}

function pip(c,s,x,y,r,color) {
  c.save(); c.translate(x,y); c.scale(r,r);
  if(s==="C") {
    dot(c,0,-.5,.5,color); dot(c,-.46,.14,.5,color); dot(c,.46,.14,.5,color);
  }
  c.beginPath();
  if(s==="C" || s==="S") {
    c.moveTo(0,-.18); c.lineTo(.37,1); c.lineTo(-.37,1); c.closePath();
  }
  if(s==="D") {
    c.moveTo(0,-1); c.lineTo(.75,0); c.lineTo(0,1); c.lineTo(-.75,0);
  } else if(s==="H" || s==="S") {
    const d=s==="H"?1:-1;
    c.moveTo(0,d); c.bezierCurveTo(-2,-.54*d,-.48,-1.58*d,0,-.54*d);
    c.bezierCurveTo(.48,-1.58*d,2,-.54*d,0,d);
  }
  c.fillStyle=color; c.fill(); c.restore();
}
function card(c,face,x,y,w,h,picked=false,dim=false) {
  figure(c,"card",face,x+w/2,y+h/2,w,h,picked);
  box(c,x,y+3,w,h,5,"#060f2988");
  if(picked) box(c,x-3,y-3,w+6,h+6,7,mint);
  if(!face || face==="--") {
    box(c,x,y,w,h,5,"#10193488");
    text(c,"–",x+w/2,y+h/2,17,"#dbeaccaa");
    return;
  }
  if(face==="##") {
    box(c,x,y,w,h,5,"#ffe0a2");
    box(c,x+2,y+2,w-4,h-4,4,fill(c,y,h,"#795098","#403468"));
    c.save(); c.translate(x+w/2,y+h/2); c.rotate(Math.PI/4);
    for(const d of [w*.45,w*.30,w*.15]) {
      c.strokeStyle=d>w*.2?"#edce97":"#f6f0bb"; c.lineWidth=1.5;
      c.strokeRect(-d/2,-d/2,d,d);
    }
    c.restore();
    for(const k of [x+6,x+w-6])for(const j of [y+6,y+h-6])dot(c,k,j,1.6,gold);
    return;
  }
  const suit=face.at(-1),rank=face.slice(0,-1).replace("T","10");
  const color=suit==="D" || suit==="H" ? red : ink;
  box(c,x,y,w,h,5,fill(c,y,h,picked?"#dcfff2":"#fffef3",picked?"#7be4c7":"#f6dab0"));
  const narrow=w<40;
  text(c,rank,x+(narrow?w/2:w*.29),y+Math.min(12,h*.25),narrow?16:19,color,w*.64);
  if(!narrow)pip(c,suit,x+w*.76,y+Math.min(12,h*.25),7,color);
  pip(c,suit,x+w/2,y+h*.69,Math.min(w*.31,h*.23),color);
  if(dim)box(c,x,y,w,h,5,"#1319295c");
}

function die(c,x,y,d,value,held=false) {
  figure(c,"die",value,x,y,d);
  figure(c,"hold",held,x,y,d,d,held);
  const x0=x-d/2,y0=y-d/2;
  if(held)box(c,x0-4,y0-4,d+8,d+11,d*.22,mint);
  box(c,x0,y0+5,d,d,d*.18,"#07153388");
  box(c,x0,y0+3,d,d,d*.18,held?"#12645a":"#b68a62");
  box(c,x0,y0,d,d,d*.18,fill(c,y0,d,"#fffef4",held?"#75e6bf":"#ffdfb8"));
  if(!value) {
    text(c,"?",x,y+1,d*.58,"#866445");
    return;
  }
  const spot=(i,j)=>{
    const a=x+i*d*.257,b=y+j*d*.257;
    dot(c,a,b+1.4,d*.092,"#fffff4");
    dot(c,a,b,d*.092,value===1?red:ink);
    dot(c,a+1,b-1,d*.041,"#ffffff42");
  };
  if(value%2)spot(0,0);
  if(value>=2){spot(1,-1);spot(-1,1);}
  if(value>=4){spot(-1,-1);spot(1,1);}
  if(value===6){spot(-1,0);spot(1,0);}
}

function patience(c,state,bind) {
  felt(c,"#215446","#122d3b");
  // Feed a click-classified event in the guest's published text grid so
  // the same selection, move and double-tap rules apply on all platforms.
  const press=(x,y)=>JSON.stringify({type:"pointer",event:"release",button:"primary",is_click:true,x,y});
  const column=i=>14+i*65;
  card(c,state.stock?"##":"--",column(0),12,56,61);
  box(c,16,46,52,24,5,ink);
  text(c,state.stock?"Draw "+state.stock:"Reset pile",42,58,13,cream,47);
  bind(10,8,64,70,"draw");
  card(c,state.waste || "--",column(1),12,56,61,state.picked==="w");
  bind(75,8,64,70,press(19,0));
  button(c,column(2),12,56,35,"Auto");
  bind(140,8,64,43,"auto");
  text(c,state.won?"Won!":state.moves+" moves",172,63,13,gold,61);
  for(const [i,suit] of [..."SHDC"].entries()) {
    const count=state.foundations[suit],x=column(i+3);
    card(c,count?"A23456789TJQK"[count-1]+suit:"--",x,12,56,61);
    if(!count)pip(c,suit,x+28,42,15,"#a9ddcf99");
    bind(x-3,8,63,70,press(2,1));
  }
  state.columns.forEach(({hidden,up},i)=>{
    const x=column(i),picked=state.picked===String(i+1);
    text(c,i+1,x+28,90,15,picked?mint:gold);
    let y=102;
    if(!up.length)card(c,"--",x,y,56,59);
    for(let n=0;n<hidden;n++,y+=6)card(c,"##",x,y,56,59);
    const step=Math.min(22,(216-y)/Math.max(1,up.length-1));
    for(const [n,face] of up.entries()) {
      if(n===up.length-1)card(c,face,x,y,56,59,picked);
      else {
        box(c,x,y,56,step+6,3,cream);
        const color="DH".includes(face.at(-1))?red:ink;
        text(c,face[0]==="T"?"10":face[0],x+15,y+step/2,Math.min(17,step),color);
        pip(c,face.at(-1),x+41,y+step/2,Math.min(7,step*.43),color);
      }
      y+=step;
    }
    bind(x-4,80,64,198,press(i*4,2));
  });
}

function dossiers(c,view,state,bind) {
  felt(c,"#394768","#192539");
  const labels={red:["#c54552","R"],blue:["#236795","B"],assassin:["#1d162a","X"],
    neutral:["#6b614e","N"],hidden:["#f9e2ae",""]};
  const team=state.team,over=state.phase==="over";
  const prompt=/clue=(\S*) (\d+)/.exec(view);
  const list=Array.from(view.matchAll(/^(\d+) (.+?) (red|blue|assassin|neutral|hidden)$/gm));
  const open=new Set(state.opened);
  const keyed=list.some(([,n,,role])=>!open.has(Number(n)) && role!=="hidden");
  const title=over?state.winner.toUpperCase()+" WINS":team.toUpperCase()+"  •  "+
    (state.phase==="clue"?"Give a clue":(prompt?.[1] || "Guess")+"  "+(prompt?.[2] || ""));
  text(c,title,180,21,18,team==="red"?"#ffa299":sky,325);
  text(c,keyed?"KEY VISIBLE":open.size+" / 25",404,21,14,keyed?gold:cream,119);
  for(const [,n,word,role] of list) {
    const i=Number(n)-1,x=12+92*(i%5),y=38+40*Math.floor(i/5);
    const [paint,letter]=labels[role],shown=open.has(i+1),hidden=role==="hidden";
    figure(c,"card",role+(shown?"-open":""),x+44,y+18,88,36);
    box(c,x,y+2,88,36,5,"#0e1427");
    box(c,x,y,88,36,5,paint);
    box(c,x+4,y+3,21,11,3,"#10172730");
    text(c,n,x+14,y+9,11,hidden?ink:cream);
    text(c,word,x+44,y+24,16,hidden?ink:cream,80);
    if(letter)text(c,letter,x+77,y+9,12,cream);
    if(shown){
      dot(c,x+44,y+9,6,mint);
      text(c,"✓",x+44,y+9,10,ink);
    } else if(hidden && state.phase==="guess")bind(x,y,88,36,"guess "+n);
  }
  const roles=[["Spymaster","as "+team+"-spymaster"],["Agent","as "+team+"-agent"],
    ["Hide key","as spectator"],over?["Reveal","reveal"]:["Pass","end"]];
  roles.forEach(([label,cmd],i)=>{
    const active=i!==3 || over || state.phase==="guess";
    button(c,12+115*i,241,110,34,label,active,i===0 && keyed,15);
    if(active)bind(12+115*i,241,110,34,cmd);
  });
}

// Semantic cards are listed suit by suit. Read only the Table panel,
// never a journal of previously revealed hands or a serialized save.
export function visibleHand(view) {
  const page=JSON.parse(view).root.children[0];
  const table=page.children.find(node=>node.attrs?.title==="Table");
  const lines=table.children[0].children.map(row=>row.text);
  const faces=[];
  for(const line of lines) {
    const match=/^(clubs|diamonds|hearts|spades): (.*)/.exec(line);
    if(match)for(const rank of match[2].split(" ")) {
      if(rank)faces.push(rank+match[1][0].toUpperCase());
    }
  }
  const legal=lines.find(line=>line.startsWith("your turn, legal: "));
  const buttons=lines.find(line=>line.startsWith("Buttons: ")) || "";
  return {faces,buttons,quit:lines.some(line=>line.startsWith("*** QUIT:")),legal:legal?.slice("your turn, legal: ".length).split(" "),
    passing:lines.find(line=>line.startsWith("pass 3 cards "))};
}

function bidBridge(c,state,bind) {
  const suits=["C","D","H","S","NT"];
  const floor=Number(state.contract[0]) || 1;
  let level=floor;
  const legal=i=>!state.contract || level>floor || i>suits.indexOf(state.contract.slice(1));
  const render=()=>{
    button(c,12,70,86,32,"Level "+level,true,true,15);
    suits.forEach((s,i)=>button(c,104+73*i,70,69,32,level+s,legal(i)));
  };
  render();
  bind(12,70,86,32,local(c,()=>{ level=level===7?floor:level+1; render(); }));
  suits.forEach((s,i)=>bind(104+73*i,70,69,32,()=>legal(i)?"bid "+level+s:[]));
  const recent=state.auction_calls.lastIndexOf(state.contract);
  const rival=recent>=0 && (state.auction_calls.length-recent)%2===1;
  const calls=[["Pass",true],["Double",rival && !state.doubled],["Redouble",!rival && state.doubled===1]];
  calls.forEach(([label,active],i)=>{
    const x=12+i*153;
    button(c,x,108,149,31,label,active,false,15);
    if(active)bind(x,108,149,31,"bid "+label.toLowerCase());
  });
}

// play_turn names the *viewer* controlling a play. The public trick
// history identifies which of declarer's two hands must supply the card.
// On a fresh trick the lead stays with the winning hand, even if dummy won.
function bridgeOwner(state) {
  if(!state.dummy_visible || state.play_turn!==state.declarer)return state.play_turn;
  if(state.trick_players.length)return seats[(seats.indexOf(state.trick_players.at(-1))+1)%4];
  const last=state.played_cards.slice(-4),trump=state.contract.slice(1);
  const strength=face=>{
    const suit=face.at(-1),rank="23456789TJQKA".indexOf(face.slice(0,-1).replace("10","T"));
    return suit===trump?100+rank:suit===last[0].at(-1)?rank+1:0;
  };
  const best=last.reduce((a,b)=>strength(a)>strength(b)?a:b);
  return state.played_players.slice(-4)[last.indexOf(best)];
}

function finalTable(c,id,state) {
  let result;
  if(id==="bridge") {
    // No vulnerability or rubber points are modeled by the guest. Report
    // the contract margin from public tricks and leave those scores manual.
    if(!state.hand_complete) {
      text(c,"All four players passed",240,174,21);
      text(c,"Restart to deal another hand",240,235,17,gold);
      return;
    }
    const declarer=seats.indexOf(state.declarer),target=6+Number(state.contract[0]);
    const taken=state.tricks_taken[declarer]+state.tricks_taken[(declarer+2)%4];
    const margin=taken-target;
    const status=margin===0?"Made exactly":margin>0?"Made +"+margin:"Down "+(-margin);
    text(c,directions(state.declarer)+" declared   •   "+taken+" / "+target+" tricks   •   "+status,240,135,17,gold);
    result=state.tricks_taken;
  } else result=state.scores;
  const names=id==="spades"?["N + S","E + W"]:seatNames;
  const pitch=448/names.length;
  names.forEach((name,i)=>{
    const x=16+i*pitch;
    box(c,x+3,158,pitch-6,73,8,"#0a183ab8");
    text(c,name,x+pitch/2,176,16,cream);
    text(c,result[i],x+pitch/2,208,26,gold);
  });
  text(c,id==="bridge"?"Tricks won   •   Record match points separately":"Match points   •   Restart to play again",240,254,16);
}

function trickTable(c,id,view,state,bind) {
  const bridge=id==="bridge", hearts=id==="hearts";
  felt(c,...(bridge?["#245966","#133049"]:hearts?["#783749","#361d38"]:["#33507b","#12243d"]));
  const viewer=bridge?/^viewer (\w+)/m.exec(view)[1]:state.viewer;
  const phase=bridge?(state.auction_closed?(state.play_turn?"play":"over"):"bid"):state.phase;
  const turn=bridge?(phase==="bid"?/^auction turn: (\w+)/m.exec(view)[1]:state.play_turn):state.turn;
  const hands=bridge?Array.from(view.matchAll(/^(north|east|south|west): (.*)$/gm),([,name,list])=>
    [name[0],list.match(/(?:10|[2-9AJQK])[CDSH]/g)||[]]).filter(([,faces])=>faces.length):[];
  const info=bridge?{}:visibleHand(view);
  const viewerActs=turn===viewer;
  // An exposed dummy is the only other visible hand at a bridge table.
  const dummy=seats[(seats.indexOf(state.declarer)+2)%4];
  const revealed=bridge && state.dummy_visible;
  const multiple=revealed && hands.length===2;
  const owner=bridge && phase==="play"?bridgeOwner(state):turn;

  seats.forEach((seat,i)=>{
    const x=12+i*94,active=phase!=="pass" && phase!=="over" && seat===turn;
    button(c,x,11,90,33,"",true,viewer===seat);
    if(active)dot(c,x+10,27,4,gold);
    text(c,seat.toUpperCase(),x+24,28,19,viewer===seat?mint:gold);
    const detail=bridge ? state.hand_counts[i]+" left" : hearts ?
      state.scores[i]+"+"+state.hand_points[i] : state.tricks_won[i]+"/"+state.bids[i];
    text(c,detail,x+60,28,14,cream,52);
    bind(x,11,90,33,"as "+seat);
  });
  button(c,388,11,80,33,"Hide",true,viewer==="spectator");
  bind(388,11,80,33,"as spectator");
  const phaseName=phase==="over" ? "Finished" : phase==="pass" ? "Pass" :
    owner!==turn ? directions(turn)+" plays dummy" : directions(turn)+" to "+phase;
  const subtitle=bridge ? "Contract "+(state.contract || "–")+"X".repeat(state.doubled)
    : hearts ? "Points + hand" : "Tricks / bid";
  text(c,phaseName+"   •   "+subtitle+"   •   "+directions(viewer)+" view",240,58,15,gold);

  const selected=new Set();
  const pass=hearts && phase==="pass" && info.passing;
  const drawPass=()=>{
    button(c,314,81,146,44,"Pass "+selected.size+" / 3",selected.size===3,selected.size===3);
  };
  if(phase==="over") {
    text(c,bridge?(state.hand_complete?"Hand complete":"Passed out"):"Winner  "+state.app_result.outcome.toUpperCase(),
      240,104,21,mint);
    return finalTable(c,id,state);
  } else if(pass) {
    text(c,"Choose three cards",156,88,18);
    text(c,info.passing.slice(13),156,116,16,gold);
    drawPass();
    bind(314,81,146,44,()=>selected.size===3?"pass "+[...selected].join(" "):[]);
  } else if(phase==="bid" && viewerActs) {
    if(bridge) bidBridge(c,state,bind);
    else for(let i=0;i<14;i++) {
      const x=13+i%7*65,y=70+Math.floor(i/7)*37;
      button(c,x,y,61,32,i||"Nil");
      bind(x,y,61,32,"bid "+(i||"nil"));
    }
  } else if(phase==="play") {
    const trick=bridge?state.trick_cards.map((face,i)=>[state.trick_players[i],face])
      :state.trick.split(", ").filter(Boolean).map(play=>play.split(" "));
    if(trick.length)trick.forEach(([seat,face],i)=>{
      const x=240+(i-trick.length/2)*103;
      text(c,seat.toUpperCase(),x+17,104,18,gold);
      card(c,face,x+34,74,51,59);
    });
    else text(c,viewerActs?"Tap a card to lead":directions(turn)+" leads",240,105,20,mint);
  } else {
    text(c,phase==="pass"?"Switch seats to finish passing":"Choose "+directions(turn)+" to bid",240,94,20,mint);
    text(c,"Hide this hand before passing the screen",240,121,15);
  }

  const rows=bridge?hands:[[viewer,info.faces]];
  if(!rows.some(([,faces])=>faces.length)) {
    for(let i=0;i<4;i++)card(c,"##",82+84*i,155,64,93);
    text(c,"Choose a seat to see its cards",240,265,16);
    return;
  }
  rows.forEach(([seat,faces],row)=>{
    const per=multiple?13:7,step=multiple?32:64,w=step-7,h=58;
    const led=bridge?state.trick_cards[0]?.at(-1):null;
    const follow=led && faces.some(face=>face.at(-1)===led);
    if(multiple)text(c,seat.toUpperCase(),32,177+66*row,18,mint);
    faces.forEach((face,i)=>{
      const n=i%per, y=148+(row+Math.floor(i/per))*66;
      const count=Math.min(per,faces.length-Math.floor(i/per)*per);
      const x=multiple?54+n*step:240+(n-count/2)*step+3;
      const canPlay=phase==="play" && viewerActs && seat===owner &&
        (!follow || face.at(-1)===led) && (!info.legal || info.legal.includes(face));
      const repaint=()=>card(c,face,x,y,w,h,selected.has(face),phase==="play" && viewerActs && !canPlay);
      repaint();
      if(pass)bind(x-2,y-2,w+5,h+5,local(c,()=>{
        if(selected.has(face))selected.delete(face);
        else if(selected.size<3)selected.add(face);
        box(c,x-3,y-3,w+6,h+7,5,"#48253c");
        repaint(); drawPass();
      }));
      else if(canPlay)bind(x-2,y-2,w+5,h+5,"play "+face);
    });
    if(revealed && seat===dummy && multiple)text(c,"dummy",31,198+66*row,11,gold,42);
  });
}

function counts(dice) {
  return [1,2,3,4,5,6].map(n=>dice.filter(x=>x===n).length);
}

// Point estimates are labels only. The guest decides which score to write.
function yacht(c,view,state,bind) {
  felt(c,"#204060","#164649");
  const dice=state.dice, held=view.split("\n",1)[0], n=counts(dice);
  const sum=dice.reduce((a,b)=>a+b,0);
  const longest=n.map(x=>x?"x":" ").join("").split(" ").reduce((k,s)=>Math.max(s.length,k),0);
  const most=Math.max(...n);
  const estimates=[...n.map((k,i)=>k*(i+1)),most>=3?sum:0,most>=4?sum:0,
    n.includes(3) && n.includes(2)?25:0,longest>=4?30:0,longest>=5?40:0,most===5?50:0,sum];
  const labels=["Ones","Twos","Threes","Fours","Fives","Sixes","Three kind","Four kind",
    "Full house","Short run","Long run","Yacht","Chance"];
  const keys=["ones","twos","threes","fours","fives","sixes","three_kind","four_kind",
    "full_house","small_straight","large_straight","yacht","chance"];
  const finished=state.app_result.outcome==="finished";
  const upper=keys.slice(0,6).reduce((s,key)=>s+(state.scores[key] || 0),0);
  text(c,"Total "+state.total+"     Upper "+upper+"/63     Bonus "+(upper>=63?35:0),240,21,17,gold);
  dice.forEach((value,i)=>{
    const x=42+i*62,locked=held[4*i]==="[";
    die(c,x,64,44,value,locked);
    if(state.rolls>0 && state.rolls<3)bind(x-28,34,56,61,String(i+1));
  });
  const canRoll=!finished && state.rolls<3;
  button(c,327,40,137,50,finished?"Finished":canRoll?"Roll  "+state.rolls+"/3":"Choose",canRoll,canRoll,18);
  if(canRoll)bind(327,40,137,50,"roll");
  keys.forEach((key,i)=>{
    const x=13+152*(i%3),y=102+35*Math.floor(i/3);
    const points=state.scores[key],open=points===null && state.rolls>0;
    const preview=points!==null?points:open?"+"+estimates[i]:"–";
    figure(c,"slot",points,x+74,y+15,148,30);
    button(c,x,y,148,30,"",open);
    text(c,labels[i],x+54,y+16,15,points===null?cream:"#b5bdc8",98);
    text(c,preview,x+125,y+16,15,points!==null?gold:open?mint:cream,39);
    if(open)bind(x,y,148,31,key);
  });
  text(c,finished?"All categories filled":!state.rolls?"Roll to start a hand":
    state.rolls===3?"Choose a category":"Tap dice to hold • Tap a score to take it",316,258,14,mint,293);
}

function keepScore(faces) {
  const n=counts(faces);
  if(faces.length===6 && (n.every(k=>k===1) || n.filter(k=>k===2).length===3))return 1500;
  let points=0;
  for(const [i,k] of n.entries()) {
    if(k>=3)points+=(i===0?1000:(i+1)*100)*2**(k-3);
    else if(i===0 || i===4)points+=k*(i===0?100:50);
    else if(k)return 0;
  }
  return points;
}

function farkle(c,view,state,bind) {
  felt(c,"#314673","#403456");
  for(const [i,seat] of ["X","O"].entries()) {
    const x=14+227*i,score=state.scores[seat],tint=i?gold:sky;
    button(c,x,12,222,39,seat+"    "+score+" / 10000",true,state.turn===seat,17);
    box(c,x+2,56,218,5,3,"#0a142f");
    box(c,x+2,56,218*Math.min(1,score/10000),5,3,tint);
    figure(c,"gauge",score,x+111,59,218,6);
  }
  const {dice,phase,turn,turn_points:pot,winner}=state;
  const keeping=phase==="keep",picked=new Set(),shown=dice.length || 6;
  const note=/\((. farkled)\)/.exec(view)?.[1] || "";
  const prompt=winner?winner+" wins!":(note?note+"   •   ":"")+turn+" to play   •   "+pot+" points this turn";
  text(c,prompt,240,81,18,mint);
  const pos=i=>240+(i-(shown-1)/2)*74;
  const value=()=>keepScore([...picked].map(i=>dice[i]));
  const show=()=>{
    for(let i=0;i<shown;i++) {
      const x=pos(i);
      box(c,x-35,99,70,75,8,"#26365c");
      die(c,x,133,55,dice[i] || 0,picked.has(i));
    }
    if(keeping){
      const points=value();
      button(c,14,219,133,50,"Clear",picked.size>0);
      button(c,153,219,138,50,"Select all");
      button(c,297,219,169,50,"Keep  "+points,!!points,!!points,18);
    }
  };
  show();
  if(keeping) {
    text(c,"Pick 1s, 5s or sets of three or more",240,194,16);
    dice.forEach((_,i)=>bind(pos(i)-35,99,70,75,local(c,()=>{
      if(picked.has(i))picked.delete(i); else picked.add(i);
      show();
    })));
    bind(14,219,133,50,local(c,()=>{ picked.clear(); show(); }));
    bind(153,219,138,50,local(c,()=>{ dice.forEach((_,i)=>picked.add(i)); show(); }));
    bind(297,219,169,50,()=>value()?"k"+[...picked].map(i=>i+1).join(""):[]);
  } else if(!winner) {
    text(c,phase==="decide"?(dice.length?"Bank or risk another roll":"Hot dice • roll all six or bank"):"Roll to begin",240,194,17);
    button(c,14,219,220,50,"Roll "+shown,true,true,19);
    bind(14,219,220,50,"roll");
    button(c,244,219,222,50,"Bank "+pot,phase==="decide",false,19);
    if(phase==="decide")bind(244,219,222,50,"bank");
  } else text(c,"Final score   "+state.scores.X+" – "+state.scores.O,240,219,23,gold);
}

function chip(c,x,y,r=22) {
  dot(c,x,y+3,r,"#751f3a");
  dot(c,x,y,r,"#dc3d51");
  for(let i=0;i<8;i++) {
    c.save(); c.translate(x,y); c.rotate(i*Math.PI/4);
    c.fillStyle=cream; c.fillRect(-3,-r,6,5);
    c.restore();
  }
  dot(c,x,y,r-5.5,gold);
  dot(c,x,y,r-7,"#952739");
  text(c,10,x,y,14);
}
function craps(c,view,state,bind) {
  felt(c,"#216448","#102b38");
  const [a,b]=state.dice,over=state.app_result.outcome!=="in_progress";
  text(c,"Play chips "+state.bank+" / 200      Won "+state.wins+"    Lost "+state.losses,240,24,17,gold);
  for(const [i,n] of [4,5,6,8,9,10].entries()) {
    const x=17+i*75,lit=state.point===n;
    button(c,x,45,69,34,n,false,lit,19);
    figure(c,"stake",lit,x+34,62,68,34,lit);
  }
  die(c,194,137,77,a);
  die(c,286,137,77,b);
  for(let i=0;i<Math.min(9,Math.ceil(state.bank/20));i++)chip(c,74,155-5*i);
  text(c,a?a+b:"–",395,132,37,cream);
  text(c,"TOTAL",395,164,13,mint);
  const result=/\((won 10|lost 10|push)\)/.exec(view)?.[1] || "";
  const title=over?state.bank>=200?"Goal reached":"Out of chips":state.point?"Point "+state.point+" • Seven ends the round":
    state.bet?"Come-out roll":(result?result+"  •  ":"")+"Choose a side for 10 chips";
  text(c,title,240,201,17);
  for(const [i,cmd] of ["pass","dont","roll"].entries()) {
    const x=14+152*i,active=!over && (i===2?!!state.bet:!state.bet);
    button(c,x,222,146,47,["Pass","Don’t pass","Roll"][i],active,cmd===state.bet || i===2 && active,18);
    if(active)bind(x,222,146,47,cmd);
  }
}

export function drawParlor(c,id,view,state,bind) {
  switch(id) {
    case "bridge": case "spades": case "hearts": return trickTable(c,id,view,state,bind);
    case "patience": return patience(c,state,bind);
    case "codenames": return dossiers(c,view,state,bind);
    case "yacht": return yacht(c,view,state,bind);
    case "farkle": return farkle(c,view,state,bind);
    case "craps": return craps(c,view,state,bind);
    default: return false;
  }
}
