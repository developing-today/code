// The guest owns all moves, selection, scores and hidden information. The
// only data used here are its public records and the current viewer's frame.
import { figure } from "./motion.mjs";

const night="#101b30",pale="#fff1cc",gold="#ffce76",mint="#80f6d5";
const sky="#9ce4ff",coral="#ff8975",muted="#afc3d7",dark="#17243a";

function pens(ctx) {
  const box=(x,y,w,h,c)=>{
    ctx.fillStyle=c;
    ctx.fillRect(x,y,w,h);
  };
  const dot=(x,y,r,c)=>{
    ctx.fillStyle=c;
    ctx.beginPath();
    ctx.arc(x,y,r,0,Math.PI*2);
    ctx.fill();
  };
  const line=(x,y,u,v,c,size=1)=>{
    ctx.strokeStyle=c;
    ctx.lineWidth=size;
    ctx.beginPath();
    ctx.moveTo(x,y);
    ctx.lineTo(u,v);
    ctx.stroke();
  };
  const text=(x,y,value,c=pale,size=16,max=116)=>{
    ctx.font="bold "+size+"px system-ui,sans-serif";
    ctx.fillStyle=c;
    ctx.textAlign="center";
    ctx.textBaseline="middle";
    ctx.fillText(String(value),x,y,max);
  };
  const border=(x,y,w,h,c,size=2)=>{
    ctx.lineWidth=size;
    ctx.strokeStyle=c;
    ctx.strokeRect(x,y,w,h);
  };
  const piece=(x,y,r,light,shade,ink,mark="")=>{
    dot(x,y+1,r+1,"#0a1328");
    dot(x,y+1,r,shade);
    dot(x,y-1,r-1,light);
    dot(x,y-1,r-3,shade);
    dot(x,y,r-4,light);
    if(mark) text(x,y,mark,ink,Math.round(r*1.2));
    else dot(x-r*.43,y-r*.56,r*.15,"#ffffff88");
  };
  return {ctx,box,dot,line,text,border,piece};
}

// Local paths in a 32-unit square. Keep the crowns, battlements, mitre,
// mane, and cross distinct even when each square is only 20 CSS pixels.
const chessHalves={
  p:"M 12 24 Q 16 20 15 15 C 5 10 11 5 16 5 C 21 5 27 10 17 15 Q 16 20 20 24 Z",
  r:"M 10 24 L 11 14 7 10 7 5 11 5 11 8 14 8 14 5 18 5 18 8 21 8 21 5 25 5 25 10 21 14 22 24 Z",
  b:"M 9 24 Q 16 18 11 14 Q 9 9 16 3 L 19 7 15 12 21 9 Q 24 12 19 17 L 23 24 Z",
  n:"M 8 24 Q 18 18 16 12 L 9 17 5 13 11 7 11 3 15 6 18 3 19 6 Q 26 9 24 24 Z",
  q:"M 10 24 L 9 17 5 8 12 14 11 6 16 12 21 6 20 14 27 8 23 17 22 24 Z",
  k:"M 9 24 Q 1 10 10 10 Q 14 10 16 15 Q 18 10 22 10 Q 31 10 23 24 Z",
};
function chessman(p,x,y,ch) {
  const {ctx,box,dot,line}=p;
  const man=ch.toLowerCase(),white=ch!==man;
  const light=white?"#fff1c5":"#233555";
  const outline=white?"#573d38":"#0d1728";
  const shine=white?"#b46d3d":"#79a7cb";
  ctx.save();
  ctx.translate(x-16,y-16);
  ctx.lineJoin="round";
  ctx.lineCap="round";
  const silhouette=new Path2D(chessHalves[man]);
  ctx.fillStyle=light;
  ctx.strokeStyle=outline;
  ctx.lineWidth=1.6;
  ctx.fill(silhouette);
  ctx.stroke(silhouette);
  if(man==="n") {
    dot(13,10,1.5,white?outline:pale);
    line(21,12,21,20,shine,1.5);
  } else if(man==="k") {
    line(16,3,16,11,outline,4);
    line(12,6,20,6,outline,4);
    line(16,3,16,11,light,2);
    line(12,6,20,6,light,2);
  } else if(man==="q") {
    for(const [u,v] of [[5,8],[11,6],[21,6],[27,8]]) {
      dot(u,v,2,outline);
      dot(u,v,1,light);
    }
  } else if(man==="p") dot(14,8,1.5,shine);
  else if(man==="r") line(11,13,21,13,shine,1.8);
  if(man!=="n" && man!=="p") line(12,19,20,19,shine,1.7);
  box(7,23,18,5,outline);
  box(8,24,16,2,light);
  box(9,26,14,1,shine);
  ctx.restore();
}

function duel(p,id,view,state,bind) {
  const {ctx,box,border,text,piece,line}=p;
  const screen=JSON.parse(view);
  if(!screen.rows||state.board?.length!==64) return false;
  const chess=id==="chess",rows=screen.rows;
  const prompt=rows[10].trim();
  const picked=/^selected|^jump again|^PROMOTE/.test(prompt);
  const promo=prompt.match(/^PROMOTE: ([QRBN])/);
  let cursor=-1,selected=-1;
  for(let y=0;y<8;y++) {
    for(const run of screen.styles[2+y]) {
      if(run.x%3!==2 || rows[2+y][run.x]!=="[") continue;
      const square=y*8+(run.x-2)/3;
      if(run.fg===226) cursor=square;
      if(run.fg===46) selected=square;
    }
  }
  if(cursor===-1) return false;
  if(picked && selected===-1) selected=cursor;
  const on=state.phase==="playing";
  const accent=chess?pale:coral;
  box(102,6,276,276,"#8b5645");
  box(106,10,268,268,"#3c2d37");
  for(let i=0;i<64;i++) {
    const col=i%8,row=Math.floor(i/8),x=112+col*32,y=16+row*32;
    const c=state.board[i];
    const wood=chess?["#f0cf99","#ac6751"]:["#ffd59a","#75434b"];
    box(x,y,32,32,wood[(col+row)%2]);
    box(x+2,y+4+i%8,19,1,"#fff2c320");
    box(x+8,y+19+i%9,23,1,"#59283516");
    if(i===selected) box(x,y,32,32,"#408c78");
    figure(ctx,"tile",c,x+16,y+16,29,29,i===cursor);
    if(c!==".") {
      if(chess) chessman(p,x+16,y+16,c);
      else {
        const red=c.toLowerCase()==="o";
        piece(x+16,y+16,13,red?"#ff7863":"#17283e",red?"#8e3041":"#607ba3",pale);
        if(c===c.toUpperCase()) {
          for(let k=0;k<3;k++) {
            const u=x+9+7*k;
            line(u,y+11,x+12+k*4,y+19,gold,3);
          }
          box(x+11,y+18,11,3,gold);
        }
      }
    }
    if(i===selected || i===cursor) {
      border(x+2,y+2,28,28,night,4);
      border(x+2,y+2,28,28,i===selected?mint:gold,2);
    }
    if(on && !promo) {
      // The Roc guest accepts a whole key sequence, including the final
      // space. This preserves forced jumps, promotion and selected squares.
      const dx=col-cursor%8,dy=row-Math.floor(cursor/8);
      const cmd=(dx<0?"a":"d").repeat(Math.abs(dx))+(dy<0?"w":"s").repeat(Math.abs(dy))+" ";
      bind(x,y,32,32,cmd);
    }
  }
  for(let j=0;j<8;j++) {
    text(128+j*32,280,"abcdefgh"[j],pale,12);
    text(95,32+j*32,8-j,pale,12);
  }
  for(const [x,label,count,tint] of [[46,chess?"White":"Red",state.white??state.red,accent],[434,"Black",state.black,sky]]) {
    if(chess) chessman(p,x,65,x===46?"K":"k");
    else piece(x,65,13,x===46?coral:night,x===46?"#9b3841":"#667fa3",pale);
    text(x,96,label,tint,17,81);
    text(x,123,count,pale,26);
    text(x,146,"pieces",muted,14,81);
    if(on&&state.turn===label.toLowerCase()) {
      box(x-36,171,72,28,mint);
      text(x,185,"TURN",night,14);
    }
  }
  text(46,239,state.plies,muted,20);
  text(46,259,"plies",muted,14);
  if(promo) {
    for(let n=0;n<4;n++) {
      const c="QRBN"[n],x=147+n*48;
      box(x,121,43,46,c===promo[1]?mint:gold);
      chessman(p,x+21,144,state.turn==="white"?c:c.toLowerCase());
      bind(x,121,43,46,"d".repeat((n+4-"QRBN".indexOf(promo[1]))%4)+" ");
    }
  } else if(on) {
    text(434,235,picked?"Choose":"Select",picked?mint:muted,15,82);
    text(434,255,picked?"landing":"a piece",picked?mint:muted,15,82);
  } else {
    box(113,123,254,42,night);
    text(240,144,prompt,gold,17,246);
  }
  return true;
}

function mark(p,x,y,c,r) {
  if(c==="X") {
    p.line(x-r,y-r,x+r,y+r,mint,r*.43);
    p.line(x+r,y-r,x-r,y+r,mint,r*.43);
  } else {
    p.dot(x,y,r+4,coral);
    p.dot(x,y,r-4,dark);
  }
}

function result(p,state,turn,x=240,y=20) {
  const message=state.winner?(state.winner==="draw"?"Draw":state.winner+" wins"):turn+" to play";
  p.text(x,y,message,state.winner?gold:mint,18);
}

function noughts(p,state,bind) {
  const {ctx,box,text,dot}=p;
  if(state.board?.length!==9) return false;
  box(109,13,262,262,"#537b98");
  for(let i=0;i<9;i++) {
    const x=111+i%3*86,y=15+Math.floor(i/3)*86,c=state.board[i];
    box(x,y,86,86,"#477688");
    box(x+2,y+2,82,82,dark);
    dot(x+9,y+9,2,"#4d7992");
    figure(ctx,"tile",c,x+43,y+43,77);
    if(c==="-") {
      text(x+43,y+43,i,"#94aaca",21);
      if(!state.winner) bind(x,y,86,86,String(i));
    } else mark(p,x+43,y+43,c,24);
  }
  for(const x of [54,426]) {
    mark(p,x,114,x===54?"X":"O",17);
    text(x,157,x===54?"Player 1":"Player 2",muted,15,94);
  }
  if(!state.winner) text(state.plays%2===0?54:426,187,"TURN",mint,16);
  else result(p,state,"",54,187);
  return true;
}

function four(p,state,bind) {
  const {ctx,box,text,dot,piece}=p;
  if(state.board?.length!==42) return false;
  box(84,29,312,249,"#18395d");
  box(95,34,290,239,"#3276ac");
  box(99,35,282,4,"#75b7d1");
  for(let col=0;col<7;col++) {
    const x=123+39*col;
    const available=!state.winner&&state.board[col]==="-";
    text(x,17,col,available?mint:muted,17);
    if(available) bind(x-19,0,39,276,String(col));
    for(let row=0;row<6;row++) {
      const y=56+39*row,c=state.board[row*7+col];
      dot(x,y,17,"#4b9abb");
      dot(x,y-1,17,night);
      figure(ctx,"tile",c,x,y,32);
      if(c!=="-") {
        const first=c==="X";
        piece(x,y,15,first?gold:coral,first?"#bb742f":"#aa3444",night,c);
      }
    }
  }
  for(const x of [41,439]) {
    const first=x===41;
    piece(x,122,20,first?gold:coral,first?"#bb742f":"#aa3444",night,first?"X":"O");
    const label=state.winner
      ? state.winner==="draw"?"Draw":state.winner===(first?"X":"O")?"Winner":""
      : first===(state.plays%2===0)?"Turn":"";
    text(x,167,label,mint,17,78);
  }
  return true;
}

// Reversi landing hints depend only on visible neighboring colors. A guest
// still decides whether to accept a move, and when to skip a turn.
function bracketed(board,row,col,side) {
  for(let dr=-1;dr<=1;dr++) for(let dc=-1;dc<=1;dc++) {
    if(!dr&&!dc) continue;
    for(let k=1;k<8;k++) {
      const r=row+k*dr,c=col+k*dc;
      if(r<0||r>7||c<0||c>7||board[r*8+c]==="-") break;
      if(board[r*8+c]===side) {
        if(k>1) return true;
        break;
      }
    }
  }
  return false;
}

function stones(p,id,state,bind) {
  const {ctx,box,line,dot,text,piece}=p;
  const go=id==="go",n=go?9:8,d=go?29:32;
  if(state.board?.length!==n*n) return false;
  const left=240-n*d/2,top=144-n*d/2;
  const start=left+d/2,end=top+d/2;
  box(104,8,272,272,go?"#ab663b":"#456079");
  box(108,12,264,264,go?"#e8ac67":"#267861");
  if(go) for(let i=0;i<16;i++) {
    const y=18+i*16;
    line(110+i%7,y,360,y+3,"#d99955",1.2);
    line(120,y+2,260-i*3,y+4,"#efb979");
  }
  for(let i=0;i<n;i++) {
    text(start+d*i,6,i,pale,12);
    text(95,end+d*i,i,pale,13);
    if(go) {
      line(start,end+d*i,start+d*8,end+d*i,"#654336",1.6);
      line(start+d*i,end,start+d*i,end+d*8,"#654336",1.6);
    } else {
      line(left,top+d*i,left+n*d,top+d*i,"#174b46",1.8);
      line(left+d*i,top,left+d*i,top+n*d,"#174b46",1.8);
    }
  }
  for(let j=0;j<n;j++) for(let i=0;i<n;i++) {
    const x=start+i*d,y=end+j*d,c=state.board[j*n+i];
    figure(ctx,"tile",c,x,y,d-3);
    if(c==="X") piece(x,y,d/2-3,"#182236","#415474",sky);
    else if(c==="O") piece(x,y,d/2-3,pale,"#c6b08c",night);
    else {
      if(go && ((i===2||i===6)&&(j===2||j===6)||i===4&&j===4)) dot(x,y,3,"#573728");
      if(!go&&!state.winner&&bracketed(state.board,j,i,state.turn)) {
        dot(x,y,6,mint);
        dot(x,y,4,"#267861");
      }
      if(!state.winner) bind(x-d/2,y-d/2,d,d,String(j)+i);
    }
  }
  for(const c of ["X","O"]) {
    const first=c==="X",x=first?46:432;
    piece(x,77,22,first?dark:pale,first?"#556283":"#c6b08c",first?pale:night,c);
    text(x,126,state.board.split(c).length-1,pale,24);
    text(x,147,"stones",muted,14);
    if(state.winner) {
      text(x,186,state.winner==="draw"?"Draw":state.winner===c?"Winner":"",gold,16,80);
    } else if(c===state.turn) {
      text(x,186,"TURN",mint,16);
      if(go) {
        box(x-39,201,78,50,mint);
        text(x,226,"Pass",night,17);
        bind(x-39,201,78,50,"pass");
      }
    } else if(go) {
      text(x,202,"Passes",muted,14);
      text(x,226,state.passes,pale,20);
    }
  }
  if(go) text(240,281,"O receives 7 komi",muted,12,200);
  else text(240,281,"Rings show legal moves",mint,12,200);
  return true;
}

const beads=[mint,gold,sky,coral,"#d09bff",pale];
function mancala(p,state,bind) {
  const {ctx,box,line,dot,text,border}=p;
  if(state.pits?.length!==14) return false;
  box(4,30,472,226,"#562f3d");
  box(7,33,466,218,"#ba714b");
  for(let i=0;i<16;i++) {
    const x=11+i*27%93,y=40+i*13;
    line(x,y,x+355,y+4,"#cb8355",2);
  }
  border(14,38,452,206,"#efb664",3);
  const gems=(x,y,n,scale)=>{
    for(let i=0;i<Math.min(n,14);i++) {
      const a=2.4*i,r=scale*Math.sqrt(i/14),u=x+r*Math.cos(a),v=y+r*Math.sin(a);
      dot(u,v+1,5,"#071c2a");
      dot(u,v,4,beads[i%beads.length]);
      dot(u-1,v-1.2,1.2,pale);
    }
  };
  for(let i=0;i<14;i++) {
    const top=i>=7,c=top?"O":"X",n=state.pits[i];
    const x=top?397-(i-7)*63:82+i*63;
    const y=top?90:193,index=i%7;
    if(index===6) {
      const rail=top?36:444;
      box(rail-16,60,32,160,dark);
      dot(rail,65,16,dark);
      dot(rail,220,16,dark);
      gems(rail,175,n,12);
      text(rail,80,c,top?sky:gold,19);
      text(rail,132,n,pale,19);
      figure(ctx,"cup",n,rail,175,32);
      continue;
    }
    dot(x,y+2,29,"#e5a061");
    dot(x,y,29,"#5c3a38");
    dot(x,y+1,25,"#183c45");
    dot(x,y-2,23,"#122d3b");
    gems(x,y,n,20);
    box(x-14,y+12,28,16,night);
    text(x,y+21,n,pale,15);
    const active=c===state.turn&&!state.winner&&n>0;
    text(x,y-37,index+1,active?pale:night,16);
    if(active) bind(x-31,y-45,62,80,String(index+1));
    figure(ctx,"cup",n,x,y,50);
  }
  box(60,126,360,28,night);
  text(240,140,state.winner?state.app_result.summary:state.turn==="X"?"X  ·  Bottom row   →":"←   Top row  ·  O",mint,17,340);
  text(240,15,"O    ←    6   5   4   3   2   1",sky,15,330);
  text(240,270,"1   2   3   4   5   6    →    X",gold,15,330);
  return true;
}

function backgammon(p,view,state,bind) {
  const {ctx,box,dot,text,piece,border}=p;
  const lines=view.split("\n");
  if(lines.length<8 || !Array.isArray(state.moves)) return false;
  const source=lines[7].match(/ from (bar|\d+)/)?.[1];
  const move=state.phase==="move",roll=state.phase==="roll";
  const click=(x,y)=>JSON.stringify({type:"pointer",event:"release",button:"primary",is_click:true,x,y});
  box(2,2,476,284,"#9e5b40");
  box(7,7,466,274,"#ca8958");
  box(10,10,460,268,"#6b3840");
  for(let side=0;side<2;side++) {
    const labels=lines[side?3:0].trim().split(/\s+/);
    const stacks=lines[1+side].trim().split(/\s+/);
    if(stacks.length!==12||labels.length!==12) return false;
    for(let i=0;i<12;i++) {
      const x=31+37*i+(i>=6?11:0),y=side?267:21;
      const direction=side?-1:1,label=labels[i],stack=stacks[i];
      const active=label===source;
      const legal=state.moves.some(m=>source?m===source+"/"+label:m.startsWith(label+"/"));
      const c=(i+side)%2?"#284563":"#e3ac73";
      ctx.beginPath();
      ctx.moveTo(x-17,y+9*direction);
      ctx.lineTo(x+17,y+9*direction);
      ctx.lineTo(x,y+96*direction);
      ctx.fillStyle=c;
      ctx.fill();
      if(legal||active) box(x-17,y-9,34,18,active?gold:mint);
      text(x,y,label,active||legal?night:pale,14);
      if(active) border(x-17,side?168:12,34,108,gold);
      const mark=stack[0],n=Number(stack.slice(1));
      const first=mark==="X";
      for(let j=0;j<Math.min(n,5);j++) {
        piece(x,y+(23+13*j)*direction,12,first?pale:dark,first?"#be8657":"#5b7fa5",first?night:pale,
          j===Math.min(n,5)-1?mark+n:"");
      }
      figure(ctx,"tile",stack,x,y+43*direction,32,90,active);
      if(move) bind(x-18,side?168:10,36,110,click(i*4,side?2:1));
    }
  }
  box(10,122,460,44,night);
  for(const [x,name,key] of [[12,"Bar","bar"],[353,"Off","off"]]) {
    const lit=source===key || state.moves.some(m=>m.startsWith(key+"/")||m===source+"/"+key);
    if(lit) border(x+1,125,112,38,mint);
    text(x+57,143,name+" X"+state[key].X+" O"+state[key].O,lit?mint:pale,16,106);
    if(move) bind(x,122,115,44,click(key==="bar"?1:12,4));
  }
  if(roll) {
    box(155,125,170,38,mint);
    text(240,144,state.turn+"   ·   Roll dice",night,18,158);
    bind(145,122,190,44,"roll");
  } else if(move) {
    text(147,144,state.turn,mint,19);
    state.dice.forEach((face,i)=>{
      const x=250+(i-(state.dice.length-1)/2)*42;
      box(x-16,128,32,32,pale);
      if(face%2) dot(x,144,3,night);
      if(face>1) for(const sign of [-1,1]) dot(x+9*sign,144+9*sign,3,night);
      if(face>3) for(const sign of [-1,1]) dot(x-9*sign,144+9*sign,3,night);
      if(face===6) for(const sign of [-1,1]) dot(x-9*sign,144,3,night);
      figure(ctx,"die",face,x,144,32);
    });
  } else text(240,144,state.app_result.summary,gold,17,216);
  return true;
}

// Read exactly the two projections in the guest's Grids panel. A replay,
// preview or spectator never needs the private placements from a save.
function seaBoards(p,view,state,bind) {
  const {ctx,text,box,dot,line,border}=p;
  const page=JSON.parse(view).root.children[0].children;
  const list=page.find(n=>n.attrs?.title==="Grids")?.children[0].children;
  if(!list||list.length<24) return false;
  const status=page.find(n=>n.kind==="status-bar")?.text||"";
  const turn=status.match(/turn=(p[12])/i)?.[1];
  for(let j=0;j<2;j++) {
    const left=j*236+27;
    const title=list[12*j].text;
    const canChoose=state.phase==="play" && state.viewer===turn && title.startsWith("Your shots");
    text(left+100,17,title,canChoose?mint:sky,17,218);
    border(left-2,45,204,204,canChoose?mint:"#286d9b",2);
    for(let i=0;i<10;i++) {
      text(left+10+i*20,36,i+1,pale,13);
      text(left-13,57+i*20,"ABCDEFGHIJ"[i],pale,13);
      const row=list[j*12+i+2].text.trim().split(/\s+/);
      if(row.length!==11) return false;
      for(let k=0;k<10;k++) {
        const x=left+k*20,y=47+i*20,cell=row[k+1];
        box(x,y,19,19,(i+k)%2?"#1a5278":"#144161");
        line(x+3,y+7,x+10,y+7,"#256086");
        line(x+10,y+9,x+15,y+9,"#256086");
        figure(ctx,"tile",cell,x+10,y+10,18);
        if(cell===".") {
          if(canChoose) bind(x,y,20,20,"fire "+row[0]+(k+1));
        } else if(cell==="o") {
          dot(x+9,y+9,6,sky);
          dot(x+9,y+9,4,night);
        } else if(cell.toLowerCase()==="x" || cell==="*") {
          dot(x+9,y+9,8,"#862e48");
          line(x+5,y+5,x+14,y+14,gold,3);
          line(x+5,y+14,x+14,y+5,gold,3);
        } else {
          box(x+1,y+1,17,17,night);
          box(x+3,y+2,13,15,j===0?mint:coral);
          text(x+10,y+10,cell,night,13,15);
        }
      }
    }
  }
  const seat=state.viewer,me=seat==="p1"?0:1;
  const button=(x,label,cmd)=>{
    box(x,253,199,32,mint);
    text(x+99,269,label,night,16,189);
    bind(x,251,199,37,cmd);
  };
  const message=label=>text(126,269,label,pale,16,231);
  if(state.phase==="over") {
    message(state.winner+" wins");
    button(256,"Reveal fleets","reveal");
  } else if(seat==="spectator") {
    const next=turn || (state.commits[0]?"p2":"p1");
    message("Hand the screen to "+next.toUpperCase());
    button(256,"Open "+next.toUpperCase()+" view","as "+next);
  } else if(state.phase==="setup"&&!state.commits[me]) {
    const complete=list.slice(2,12).map(row=>row.text.replace(/^[A-J] /,"")).join("").match(/[CBRSD]/g)?.length===17;
    // Randomize only in response to a tap. The chosen seed and salt become
    // ordinary guest commands, so a frame or thumbnail cannot start a deal.
    button(16,"Shuffle fleet",()=>"auto "+crypto.getRandomValues(new Uint32Array(1))[0]);
    if(complete) button(256,"Lock fleet",()=>"ready "+Array.from(
      crypto.getRandomValues(new Uint8Array(16)),b=>b.toString(16).padStart(2,"0")
    ).join(""));
    else text(355,269,"Place the fleet first",muted,16,205);
  } else if(seat!==turn) {
    message(state.phase==="setup"?"Fleet locked":state.last_msg);
    button(256,"Hide and pass","as spectator");
  } else text(240,269,"Choose a square on the right",mint,17,452);
  return true;
}

export function drawChecker(ctx,id,view,state,bind=()=>{}) {
  const p=pens(ctx);
  const table=ctx.createLinearGradient(0,0,480,288);
  table.addColorStop(0,"#173856");
  table.addColorStop(.55,"#132439");
  table.addColorStop(1,"#201e37");
  p.box(0,0,480,288,table);
  for(let x=6;x<480;x+=18) for(let y=6;y<288;y+=18) {
    p.box(x,y,2,2,"#edf2fd10");
  }
  switch(id) {
    case "checkers": case "chess": return duel(p,id,view,state,bind);
    case "tic-tac-toe": return noughts(p,state,bind);
    case "connect-four": return four(p,state,bind);
    case "go": case "reversi": return stones(p,id,state,bind);
    case "mancala": return mancala(p,state,bind);
    case "backgammon": return backgammon(p,view,state,bind);
    case "battleship": return seaBoards(p,view,state,bind);
    default: return false;
  }
}
