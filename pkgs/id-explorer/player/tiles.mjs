// The only input to this display is the text returned by Roc. Row bounds,
// cell offsets and pitches are part of these particular games' view formats.
// Return to the unmodified text if the layout no longer matches.
const layouts = new Map([
  // ID, [first line, rows, columns, glyph offset, pitch, visual theme]
  ["night-ferryman", [1,9,15,1,2,"river"]],
  ["dockyard-dash", [2,16,11,4,2,"tow"]],
  ["lantern-karts", [2,9,7,4,2,"kart"]],
  ["switchback", [1,10,17,2,1,"pass"]],
  ["tidal-abbey", [2,7,11,0,2,"abbey"]],
  ["faultline", [1,9,13,1,2,"mine"]],
  ["drift-salvage", [1,11,17,1,2,"orbit"]],
  ["bellhop-peak", [2,13,17,1,1,"peaks"]],
  ["glass-orchard", [3,5,5,3,4,"glass"]],
  ["tide-lines", [3,5,7,6,3,"drift"]],
  ["prism-quay", [2,5,11,1,3,"mirror"]],
  ["cairn", [2,5,5,3,4,"stones"]],
  ["delta-works", [2,9,13,1,1,"delta"]],
  ["emberhold", [2,7,9,1,1,"hold"]],
  ["cistern-keep", [2,4,2,1,18,"tanks"]],
]);

const ink="#0b1530", ivory="#fff4cc", mint="#62ffce", lilac="#d39aff";
const yellow="#ffce61", red="#ff725c", sky="#68dffa", slate="#476184";
// Each stamp fits one 24px cell. 'p' picks the crew or team color.
const sprites = {
  sled: [
    "....iiii....","...ippppi...","...iwbwwi...","...iiiii....",
    "..ipppigii..","iippppivvi..","ippppiiiii.i","isssssssssi.",
    ".ii.ii..ii..",".iiiiiiiiii.","............","............",
  ],
  ferry: [
    ".....g......",".....wrr....","....gg......","...iiiii....",
    "...wpbpw....",".iiwwwwwiii.","..gwiwiwgw..","ibggggggggbi",
    ".irrrrrrrri.","..ivvvvvvi..",".bbb....bbb.","...sbbbb....",
  ],
  tug: [
    "....iiii....","...iwwwwi...","..iwppppwi..",".iwppwwppwi.",
    ".ipwiiiiwpi.",".ipwbbbbwpi.",".ipwwwwwwpi.",".iipippipii.",
    ".ipprggrppi.",".irpiiippri.","..wiippiiw..",".bb.w..w.bb.",
  ],
  cart: [
    "...wwwwww...","..ippppppi..","ssipwggwpiis","iipbbbbbbpii",
    "iipbiiibbpii","..pwiiiipp..","..ppiiggpp..","ssipwggwpiis",
    "iippppppppii","iirriiiirrii","iiwppppppwii","...ivvvvi...",
  ],
  roadster: [
    "...wwwppp...","..wggwwggp..",".iwwppppppi.",".ipbbbbbbpi.",
    "sipbwiibbpis","iipbiiiibpii",".ipwwwwpppi.",".ipbiiiibpi.",
    "iipbbbbbppii","iirrpggprrii",".ippppppppi.","..iwiiiiwi..",
  ],
  explorer: [
    "....iiii....","..iipwwpii..",".ippwggwppi.",".ipppwwpppi.",
    "iwppppppppwi","..iwiiiiwi..","..iwbiibwi..","..igwwwwgi..",
    ".iwppggppwi.",".iwppggppwi.","..ipp..ppi..","..iii..iii..",
  ],
  bellhop: [
    ".....gg.....","...ggrrgg...","...rirrir...","..wwggggww..",
    "..igwiwiwi..","..igwiwiwi..","...iwwwwi...","..rrrgggrr..",
    ".wrgrgrgrrw.",".wrggrrgrrw.","...iirrii...","..iii..iii..",
  ],
  novice: [
    "....gggg....","...wppppw...","..wppwwppw..","..wpwiiwpw..",
    ".wpwiiiiwpw.",".wpwiwwiwpw.",".wpwiiiiwpw.","..wwggggww..",
    "...ppggpp...",".wwppggppww.",".wppppppppw.","..iii..iii..",
  ],
  shuttle: [
    ".....ww.....",".....ww.....","....wppw....","....wbbw....",
    "...wpbbpw...","..iwpiipwi..",".iwwpiipwwi.","iwwppwwppwwi",
    "rwwpgiigpwwr","riprwiiwrpir","...gg..gg...","...wr..wr...",
  ],
  star: [
    ".....gg.....","....gwwg....","....gwwg....","ggggwwgggggg",
    "gwwwwwwggggv",".ggwiwwiggv.","..ggigwiggv.","..gggggggv..",
    "..gggrrggv..",".ggrr..rggv.",".gr......rv.","............",
  ],
  bell: [
    ".....ww.....","....wggr....","...wggggr...","..wwggggrr..",
    "..wgwggggr..","..wgwggggr..","..wggggggr..",".wggggggggr.",
    ".grrrrrrrrv.","wwwwgggggggr","....irri....",".....gg.....",
  ],
  reef: [
    "....ssss....","..sswwwsss..",".swssppppps.",".wsspppiips.",
    "swspippippps","sspippippppv","sppppppippiv","vpppippppivv",
    ".vppippiivv.",".vpppppivvv.","..vivvivvi..","...iiiiii...",
  ],
  gem: [
    "....wwww....","..wwppppww..",".wppwppwppw.","wppppwwppppw",
    "wwwwwwwwwwww",".wpppwwpppw.",".iwppwwppwi.","..iwppppwi..",
    "...iwppwi...","....iwwi....",".....ii.....","............",
  ],
  tower: [
    ".....irrr...",".....i......","ww..ww..ww..","ppwwppwwpp..",
    ".pppppppps..",".pwiippips..",".pwiippips..",".pppppppps..",
    ".pppiiipps..",".pppiiipps..","ssspiiipsss.","iiiiiiiiiii.",
  ],
  crate: [
    ".wwwwwwwwwg.","wwgggggggggr","wgiivvvviigr","wggivvvvigrv",
    "wgigivvigriv","wgivgiigrviv","wgiviggivviv","wgivgiigiviv",
    "wgigiivigviv","wggivvvvigiv","wggggggggggr",".rrrrrrrrrv.",
  ],
  pine: [
    ".....w......","....wpp.....","...wwppq....","....ppq.....",
    "..wwpppqq...","...ppppq....",".wwpppppqq..","...ppppq....",
    ".wppppppqqq.","ppppppqqqqqq",".....vv.....",".....vv.....",
  ],
  crops: [
    ".....q......","...mmqq..m..",".mq.mmq.mmq.",".mmq.mmqqq..",
    "...qqqqq....","...wgggrr...","..wwggggrr..","..ggrgggrr..",
    "...rgggrr...","...gggrr....","....grr.....","....vr......",
  ],
  beacon: [
    ".....ww.....","....wggw....",".....gg.....","...gggggg...",
    "...wrrrrv...","...wrrrrv...","..wwwwwwwv..","..wwwwwwwv..",
    "..wrrrrrrv..",".iwrrrrrrvi.",".issssssssi.","iiiiiiiiiiii",
  ],
  lodge: [
    ".....g......","....grr..s..","...grrrr.s..","..grrrrrrs..",
    ".wggggggggw.","..vvggggvv..","..vgwwwwgv..","..vgwiwwgv..",
    "..vgwiwwgv..","..vgwiwwgv..",".vvvviiivvv.","iiiiiiiiiiii",
  ],
};
const palette = {w:ivory,i:ink,b:sky,r:red,g:yellow,s:"#9db4ca",v:"#683750",q:"#15524b",m:mint};
const side = c => "AaX".includes(c) ? mint : lilac;

// 24 by 24 logical pixels. Use integer rectangles and one reusable buffer,
// and paint only on a guest frame or explicit display change.
export function makeTiles(move) {
  const canvas = document.createElement("canvas");
  canvas.className = "midway-scene";
  canvas.setAttribute("aria-hidden","true");
  // Only games with a free cursor opt in. Convert a tap to ordinary
  // directional inputs. Confirmation always remains a separate button.
  let selection;
  canvas.addEventListener("click",event=>{
    if (!selection) return;
    const {x,y,t,width,height} = selection;
    const r = canvas.getBoundingClientRect();
    // object-fit: contain may leave margins when the viewport is short.
    const scale = Math.min(r.width/width,r.height/height);
    if (!(scale>0)) return;
    const col = Math.floor(((event.clientX-r.left-r.width/2)/scale+width/2)/(t==="tanks"?180:24));
    const row = Math.floor(((event.clientY-r.top-r.height/2)/scale+height/2)/(t==="tanks"?84:24));
    const lo = t==="drift" || t==="mirror" ? 1 : 0;
    const extra = t==="stones" ? 1 : lo;
    const cols = t==="tanks" ? 2 : width/24;
    const rows = t==="tanks" ? 2 : height/24;
    if (col<lo || col>=cols-extra || row<0 || row>=rows-(t==="stones"?1:0)) return;
    move((col<x?"a":"d").repeat(Math.abs(col-x))+(row<y?"w":"s").repeat(Math.abs(row-y)));
  });
  const ctx = canvas.getContext("2d", {alpha:false});
  const box = (x,y,w,h,color) => {
    ctx.fillStyle = color;
    ctx.fillRect(x,y,w,h);
  };
  function print(value,x,y,color=ivory,size=16) {
    ctx.textAlign = "center";
    ctx.textBaseline = "middle";
    ctx.font = "bold "+size+"px monospace";
    ctx.fillStyle = color;
    ctx.fillText(value,x,y);
  }
  function sprite(kind,tint=mint,dx=0,dy=0,size=2) {
    const stamp = sprites[kind];
    for (let j=0;j<stamp.length;j++) {
      const line = stamp[j];
      for (let x=0;x<line.length;) {
        const color=line[x];
        let end=x+1;
        while (line[end]===color) end++;
        if (color!==".") box(dx+size*x,dy+size*j,size*(end-x),size,color==="p"?tint:palette[color]);
        x=end;
      }
    }
  }
  function cursor(w=24,h=24) {
    for (const a of [0,1]) for (const b of [0,1]) {
      box(a*(w-9),b*(h-3),9,3,ink);
      box(a*(w-3),b*(h-9),3,9,ink);
      box(a*(w-8),b*(h-2),8,2,ivory);
      box(a*(w-2),b*(h-8),2,8,ivory);
    }
  }
  function disc(x,y,r,c) {
    for (let j=-r;j<=r;j++) {
      const i=Math.round(Math.sqrt(r*r-j*j));
      box(x-i,y+j,i*2+1,1,c);
    }
  }
  function shine(x,y,c) {
    box(x-2,y,5,1,c);
    box(x,y-2,1,5,c);
  }
  function badge(c,tint=ivory) {
    box(13,11,11,13,ink);
    box(14,12,9,11,tint);
    print(c,18.5,18,ink,11);
  }
  function water(n,deep=false) {
    box(0,0,24,24,deep?"#14365f":"#12557b");
    for (let i=0;i<4;i++) {
      const x=(3*i+n*7)%16,y=(n*5+i*7)%20;
      box(x,y,8,1,deep?"#1e4e81":"#17688e");
      box(x+2,y+1,4,1,deep?"#285d8a":"#2283a5");
    }
  }
  function waves(c) {
    for(let i=0;i<2;i++) {
      box(12*i,11,4,2,c);
      box(4+12*i,13,5,2,c);
      box(9+12*i,11,3,2,c);
    }
  }
  function arrows(c,tint=sky) {
    for(let k=-3;k<=3;k++) {
      const x=9+(c===">" ? 1 : -1)*(3-Math.abs(k))*2;
      box(x,13+k*2,6,2,ink);
      box(x,11+k*2,6,2,tint);
    }
  }
  function finish() {
    for(let i=0;i<4;i++) for(let j=0;j<4;j++) box(6*i,6*j,6,6,(i+j)%2?ink:"#bdd7df");
  }
  function planks() {
    for(let i=0;i<3;i++) {
      box(0,i*8,24,7,"#87504a");
      box(0,i*8,24,2,"#e7b96b");
      box(4+i*2,i*8+3,9,1,"#ae6a49");
      for(const x of [1,21]) box(x,i*8+3,2,2,"#532839");
    }
  }
  function signal(c) {
    box(0,0,24,24,"#192a47");
    box(4,0,16,24,"#28395c");
    box(7,0,10,24,"#161c38");
    if(c==="|") {
      box(9,1,6,22,slate);
      box(10,2,4,11,"#8ca2bd");
      for(const y of [2,18]) box(10,y,4,3,ink);
      return;
    }
    box(5,5,14,14,"#8daacd");
    box(3,8,18,8,"#8daacd");
    disc(12,12,7,ink);
    if(c===">") return arrows(">",yellow);
    disc(12,12,5,c==="*" ? yellow : "#235473");
    if(c==="*") shine(12,12,ivory);
    else print("O",12,13,ivory,11);
  }

  // One static panorama behind the moving layers. Keep all distant forms
  // darker than the pieces and obstacles the player can interact with.
  function backdrop(t,w,h) {
    const orbit=t==="orbit", peaks=t==="peaks";
    const gradient=ctx.createLinearGradient(0,0,0,h);
    gradient.addColorStop(0,orbit?"#080f27":"#312856");
    gradient.addColorStop(.55,orbit?"#231e48":peaks?"#945578":"#81567e");
    gradient.addColorStop(1,orbit?"#101c37":"#20233f");
    box(0,0,w,h,gradient);
    for(let i=1;i<=116;i++) {
      const x=i*197%w,y=(i*i*7+i*131)%h;
      box(x,y,i%4?1:2,1,i%3?"#b692b9":"#8367a6");
    }
    if (orbit) {
      disc(79,73,38,"#332a5b");
      disc(83,76,36,"#1a2144");
      for(let x=0;x<126;x+=3) {
        if (x>31&&x<93) continue;
        const y=55+Math.floor(x/4);
        box(16+x,y,3,2,"#503970");
        box(16+x,y+5,3,1,"#513b76");
      }
      return;
    }
    const sun=peaks?Math.round(w*.73):60;
    disc(sun,58,30,"#bc707b");
    disc(sun,58,25,"#ffc381");
    for(let i=0;i<4;i++) box(sun-34,62+i*5,68,i+1,"#a86380");
    for(let j=0;j<3;j++) for(let x=0;x<w;x+=4) {
      const y=Math.round(h*(.36+j*.2)+Math.sin(x/33+j)*27+Math.cos(x/15)*13+Math.sin(x/5)*4);
      box(x,y,4,h-y,["#66466d","#40365e","#222646"][j]);
    }
    if(peaks) {
      for(let x=0;x<w;x+=23) {
        const top=h-47-(x*39%87);
        box(x,top,22,h-top,"#1f233e");
        box(x+3,top-5,14,6,"#1f233e");
        for (let i=0;i<5;i++) for(let j=0;j<3;j++) {
          box(x+3+6*j,top+i*11+5,3,5,(x+i+j)%5?"#333353":"#af786d");
        }
      }
    }
  }
  // Quay beams use only lit cells and mirrors from the view. Recover
  // direction to draw continuous rays through crossings and bends.
  function lightMap(rows) {
    const edges = new Uint8Array(55);
    let x=1,y=2,dx=1,dy=0;
    const edge=(u,v)=>u===1?1:v===1?2:u===-1?4:8;
    while (x>0 && x<10 && y>=0 && y<5) {
      const i=y*11+x,c=rows[y][3*x+1];
      const enter=edge(-dx,-dy);
      if ((edges[i]&enter) || !["*","+","/","\\"].includes(c)) break;
      edges[i]|=enter;
      if(c==="/") [dx,dy]=[-dy,-dx];
      if(c==="\\") [dx,dy]=[dy,dx];
      edges[i]|=edge(dx,dy);
      x+=dx;
      y+=dy;
    }
    return edges;
  }
  function lens(c,x,y,edges) {
    if (x===0 || x===10) return signal(c);
    box(0,0,24,24,"#133152");
    box(1,1,22,22,(x+y)%2?"#154568":"#194b70");
    box(3,3,2,1,"#42789a");
    box(17,18,3,1,"#256283");
    const lit=edges[11*y+x];
    if (lit) {
      for(const [thick,tint] of [[4,"#9b5866"],[2,yellow],[1,ivory]]) {
        if(lit&1) box(12,12-thick,12,2*thick,tint);
        if(lit&2) box(12-thick,12,2*thick,12,tint);
        if(lit&4) box(0,12-thick,12,2*thick,tint);
        if(lit&8) box(12-thick,0,2*thick,12,tint);
      }
    }
    if(c==="/"||c==="\\") {
      for(let i=0;i<10;i++) {
        const dx=c==="/"?18-i*2:i*2,dy=1+i*2;
        box(dx,dy,6,3,ink);
        box(dx+1,dy,4,2,sky);
        box(dx+2,dy,1,2,ivory);
      }
      if(lit) shine(12,12,ivory);
    } else if(c==="+") disc(12,12,2,ivory);
  }

  function board(t,c,n,number) {
    if (t==="drift") {
      water(n,true);
      if(c===">"||c==="<") {
        box(0,0,24,1,"#1c577a");
        return arrows(c,mint);
      }
      const occupied=c!==".";
      disc(12,13,10,"#0a2440");
      disc(12,11,10,occupied?side(c):"#275877");
      disc(12,11,8,occupied?ink:"#103959");
      box(8,2,8,1,occupied?ivory:"#408aad");
      if(occupied) {
        if(c==="X") for(let i=0;i<5;i++) {
          box(7+2*i,6+2*i,3,3,mint);
          box(15-2*i,6+2*i,3,3,mint);
        }
        if(c==="O") {
          disc(12,11,6,lilac);
          disc(12,11,3,ink);
        }
      } else box(11,11,2,2,"#3f8095");
      return;
    }
    if(t==="glass") {
      // The fruit's value remains visible under every ownership color.
      const fruit=c==="A"?yellow:c==="B"?sky:"#d3e7cf";
      box(0,0,24,24,"#142c3a");
      box(1,1,22,22,n%2?"#225047":"#244853");
      box(11,1,2,6,"#a47555");
      box(14,2,6,2,mint);
      box(13,4,5,2,"#58b877");
      box(5,7,14,14,ink);
      box(3,9,18,9,ink);
      box(5,6,14,13,fruit);
      box(3,8,18,9,fruit);
      box(7,17,10,3,fruit);
      box(5,7,2,4,ivory);
      box(7,6,3,1,ivory);
      box(6,19,12,2,c==="A"?"#cb7842":c==="B"?"#4981d7":"#75a292");
      print(c==="."?number:c+number,12,13,ink,c==="."?13:11);
      return;
    }
    const edge=!number;
    box(0,0,24,24,edge?"#20273f":"#443248");
    if(edge) {
      box(1,1,22,22,"#293552");
      disc(12,12,9,"#1b233c");
      disc(12,12,7,ink);
      print(c,12,13,c==="-"?"#7397b4":side(c),14);
      return;
    }
    box(1,1,22,22,n%2?"#755160":"#825b60");
    box(2,1,20,1,"#b38574");
    for (let j=0;j<4;j++) box((j*5+n)%19+2,4+4*j,3,1,"#916467");
    disc(12,14,8,"#5d404f");
    disc(12,13,8,"#473449");
    if(c===".") {
      box(8,13,8,1,"#90696d");
      box(11,10,2,7,"#90696d");
      return;
    }
    for(let j=0;j<Number(number);j++) {
      const y=12-j*4;
      box(2,y+1,20,8,ink);
      box(4,y,16,9,j ? "#687398" : "#546485");
      box(2,y+2,20,4,j ? "#7787a2" : "#76839a");
      box(4,y,16,2,"#d4dddc");
      box(6,y+6,13,1,"#434e6e");
    }
    const head=12-(Number(number)-1)*4;
    box(3,head,18,8,side(c));
    box(5,head-2,14,12,side(c));
    box(6,head-2,12,1,ivory);
    print(c+number,12,head+5,ink,10);
  }

  function traffic(t,c,x,y,n) {
    if(c==="|") {
      box(0,0,24,24,ink);
      box(4,0,16,24,"#283755");
      if(t==="tow") {
        for(let i=0;i<3;i++) {
          box(3,i*8,18,7,"#70505b");
          box(4,i*8,16,2,"#ba8364");
        }
        if(y%4===1) sprite("beacon");
      } else {
        box(11,0,2,24,"#6e4658");
        if(y%2===0) {
          disc(12,12,10,"#663750");
          box(9,4,6,16,yellow);
          box(6,6,12,12,red);
          box(9,7,6,9,yellow);
          box(11,7,2,9,ivory);
        } else {
          box(5,9,14,3,"#ad6b5b");
          box(8,8,8,1,yellow);
        }
      }
      return;
    }
    if (t==="tow") water(n);
    else if(c===" ") {box(0,0,24,24,"#171926");return;}
    else {
      box(0,0,24,24,"#3a4263");
      box(0,0,1,13,"#acb0c3");
      box(4+n%13,4+n%15,1,4,"#51577a");
      if(x===0||x===6) box(x===0?0:22,0,2,24,y%2?ivory:red);
      if(c==="~") {
        water(n);
        return waves(sky);
      }
    }
    if(c==="=") return finish();
    if(c==="#") return sprite("beacon");
    if(c==="A"||c==="B") {
      sprite(t==="tow"?"tug":"cart",side(c));
      box(8,10,8,9,ink);
      print(c,12,15,side(c),10);
    } else if(c==="a"||c==="b") {
      box(10,0,4,5,ivory);
      box(1,4,22,18,ink);
      box(3,5,18,15,side(c));
      for(let i=0;i<3;i++) box(5,7+i*4,14,2,"#334e6e");
      box(8,7,8,10,ink);
      print(c,12,12,side(c),11);
      box(4,22,6,1,sky);
      box(14,22,6,1,sky);
    } else if(c==="*") sprite("star");
    else if(c===">"||c==="<") arrows(c);
  }

  function summit(c,n,edge) {
    if(c===" ") {
      if(n%5===0) sprite("pine","#235571",4,4,1);
      return;
    }
    if(c==="~") {
      box(0,0,24,24,"#4b263e");
      for(let j=0;j<4;j++) {
        box(6*j,0,6,3+j%2*3,"#9d4352");
        box(6*j,21-j%2*3,6,3+j%2*3,"#9d4352");
      }
      return waves(red);
    }
    if(c==="=") return finish();
    if(c==="|") {
      if(edge===0) return;
      const side=edge<0?14:0;
      box(side,0,10,24,ink);
      box(side+1,0,8,24,red);
      box(side+1,0,8,12,ivory);
      box(side+1,0,2,24,"#aec3d6");
      return;
    }
    box(0,0,24,24,"#41496a");
    box(0,1,1,13,"#8699ac");
    box(16,2+n%12,2,8,"#333d5c");
    if(c==="@") sprite("roadster",red);
    else if(c==="^") {
      box(0,0,24,24,"#27608c");
      sprite("roadster",sky);
      box(1,14,1,9,ivory);
      box(22,14,1,9,ivory);
    } else if(c==="X") print("X",12,13,red,20);
    else if(c==="*") sprite("star");
  }

  function harbor(c,n) {
    water(n,true);
    if(c==="="||c==="P"||c==="H") {
      planks();
      if(c!=="=") {
        box(1,1,22,22,ink);
        box(3,3,18,18,c==="H"?mint:yellow);
        print(c,12,13,ink);
      } else if(n%3===1) {
        box(10,3,4,18,"#4b2b42");
        box(8,6,8,8,red);
        box(9,6,6,7,yellow);
        box(11,7,2,5,ivory);
      }
    } else if(c==="@") sprite("ferry");
    else if(c==="#") {
      box(0,10,24,10,"#81645e");
      box(0,8,24,7,"#447469");
      box(0,8,24,2,"#7eab7c");
      box(0,20,24,1,sky);
      sprite("pine","#38806c",n%10,1,1);
    } else if(c===">"||c==="<") arrows(c);
    else if(c==="~") waves("#4785ac");
  }

  function ledge(c,n) {
    if(c===" ") return;
    if(c==="~") {
      water(n);
      return waves(sky);
    }
    if(c==="@") return sprite("bellhop");
    box(0,17,24,7,"#593550");
    box(0,16,24,2,ivory);
    box(0,18,24,3,"#e07668");
    box(4,19,2,4,"#af545c");
    box(16,19,2,4,"#af545c");
    if(c==="*") {
      sprite("bell",yellow,6,1,1);
      shine(3,6,yellow);
      shine(21,6,yellow);
    } else if(c==="+") {
      box(10,3,4,11,mint);
      box(6,7,12,3,mint);
    } else if(c==="o") {
      disc(12,8,5,"#a5a2c3");
      disc(12,8,3,"#484366");
    }
  }

  function cloister(c,n) {
    if(c==="#") {
      box(0,0,24,24,ink);
      for (let j=0;j<3;j++) {
        const joint=j%2?4:16;
        box(0,1+8*j,24,7,"#455379");
        box(0,1+8*j,24,1,"#8392a9");
        box(0,6+8*j,24,2,"#333654");
        box(joint,1+8*j,1,7,ink);
      }
      if(n%4===0) {
        box(10,5,5,15,ink);
        box(8,6,9,14,ink);
        box(10,8,5,10,"#674c86");
        box(10,8,2,6,"#f6b673");
        box(13,8,2,8,"#af7292");
      }
      return;
    }
    if(c==="~") {water(n);return waves(sky);}
    if(c==="=") return planks();
    box(0,0,24,24,"#272438");
    box(1,1,22,22,n%2?"#393656":"#403756");
    box(2,1,20,1,"#665375");
    box(2,21,20,1,"#322b4a");
    if(c==="@") sprite("novice",lilac);
    else if(c==="B") sprite("bell");
    else if(c==="b") {
      sprite("bell",mint,6,5,1);
      badge("b",mint);
    } else if(c==="*") {
      disc(12,12,10,"#6c557d");
      disc(12,12,7,lilac);
      disc(11,10,6,"#f3e5ff");
      shine(9,8,"#ffffff");
    } else if(c===">") {
      box(3,6,18,18,ink);
      box(6,3,12,20,ink);
      arrows(">",mint);
    } else if(c==="o") {
      disc(12,13,9,ink);
      disc(12,11,8,yellow);
      disc(12,11,5,"#a15754");
      print("o",12,11,ivory,13);
    } else if(c==="+"||c==="-") {
      const locked=c==="+";
      for(let x=2;x<24;x+=6) {
        box(x,2,3,locked?19:4,locked?"#c37a67":"#73d5b6");
        box(x,2,1,locked?19:4,ivory);
      }
      box(3,8,18,9,ink);
      print(c,12,13,locked?red:mint,16);
    }
  }

  function strata(t,c,n) {
    if(c==="#") {
      box(0,0,24,24,"#231d37");
      for(let j=0;j<3;j++) {
        const split=(j*9+n)%14+5;
        box(0,1+j*8,24,6,"#4d4963");
        box(0,1+j*8,24,1,"#77708a");
        box(split,1+j*8,2,7,"#261d33");
      }
      return;
    }
    if(t==="delta" && c==="=") return planks();
    if(t==="delta" && ["S","~","*","!"].includes(c)) {
      water(n);
      if(c==="S") {
        planks();
        box(4,1,16,22,ink);
        print(c,12,13,sky,18);
      } else if(c==="*") {
        disc(12,12,11,ink);
        disc(12,12,9,"#2695ae");
        sprite("gem",mint,6,6,1);
      } else if(c==="!") print(c,12,13,red,21);
      else waves("#47a5bb");
      return;
    }
    const earth=c===":" || (t==="delta" && (c==="O"||c==="V"));
    box(0,0,24,24,earth?(t==="delta"?"#a16945":"#864838"):t==="delta"?"#292740":"#231b32");
    for(let j=0;j<(earth?4:2);j++) {
      const x=(n+j*11)%16,y=3+j*5;
      box(x,y,7,2,earth?"#643640":"#322337");
      box(x+1,y+2,5,1,earth?"#c68659":"#412d40");
    }
    if(c===":") {
      if(t==="hold") {
        box(5,4,13,2,"#ca8665");
        box(6,6,12,5,"#aa6151");
        box(10,13,11,4,"#a75a4b");
      }
      return;
    }
    if(c==="@") return sprite("explorer",t==="hold"?yellow:mint);
    if(c==="V") {
      sprite("tower",yellow);
      return badge("V");
    }
    if(c==="O") {
      if(t==="mine") return sprite("reef",red);
      if(t==="hold") return sprite("gem",yellow);
      disc(12,12,11,ink);
      disc(12,12,9,"#d4af6c");
      return disc(12,12,6,"#473040");
    }
    if(c==="H") {
      sprite("lodge");
      return badge("H",mint);
    }
    if(c==="M") {
      sprite("explorer",yellow);
      return badge("M",yellow);
    }
    if(c==="T") {
      box(6,1,6,3,ivory);
      box(4,4,11,16,sky);
      box(2,6,15,12,"#3d86b2");
      box(5,6,2,12,ivory);
      box(7,10,10,3,sky);
      return badge("T",sky);
    }
    if(c==="C") {
      sprite("reef","#212943");
      return badge("C","#bbc5de");
    }
    if(c==="+") {
      if(t==="hold") {
        sprite("crops");
        badge("+",mint);
      } else warning();
    }
    if(c==="!") {
      for(let j=0;j<4;j++) box(3+5*j,5+j%2*3,3,12,"#8d434e");
      print("!",12,13,red,21);
    }
  }

  function warning() {
    box(10,4,4,16,"#802e49");
    box(4,10,16,4,"#802e49");
    box(11,5,2,14,red);
    box(5,11,14,2,red);
  }
  function salvage(c) {
    if(c==="@") sprite("shuttle");
    else if(c==="H") {
      disc(12,12,11,"#438979");
      disc(12,12,8,ink);
      box(0,10,4,5,mint);
      box(20,10,4,5,mint);
      print(c,12,13,mint,14);
    } else if(c==="*") sprite("crate");
    else if(c==="O") sprite("reef",red);
    else if(c==="+") warning();
    else if(c===".") shine(12,12,"#7a80b2");
    else if(c==="!") print(c,12,13,red,21);
  }

  function tile(t,c,n,number,x,y,edges,edge) {
    switch(t) {
      case "stones": case "glass": case "drift": return board(t,c,n,number);
      case "mirror": return lens(c,x,y,edges);
      case "tow": case "kart": return traffic(t,c,x,y,n);
      case "pass": return summit(c,n,edge);
      case "river": return harbor(c,n);
      case "peaks": return ledge(c,n);
      case "abbey": return cloister(c,n);
      case "orbit": return salvage(c);
      case "mine": case "hold": case "delta": return strata(t,c,n);
    }
  }

  function district(name) {
    if(name==="Port") return sprite("ferry");
    if(name==="Hall") return sprite("tower",lilac);
    if(name==="Farm") return sprite("crops");
    sprite("lodge");
    for(let i=0;i<8;i++) {
      box(5+2*i,5+2*i,2,2,ivory);
      box(19-2*i,5+2*i,2,2,ivory);
    }
    disc(13,13,2,yellow);
  }

  function tank(line,gauge) {
    const open = line[1]==="v";
    box(2,2,176,80,"#3e5878");
    box(3,4,174,76,"#1d314b");
    box(5,5,170,30,"#263e5a");
    box(5,34,170,2,"#11243b");
    box(9,10,20,20,open ? mint : red);
    print(line[1],19,20,ink);
    ctx.save();
    ctx.translate(34,8);
    district(line.slice(4,8));
    ctx.restore();
    print(line.slice(4),114,21,ivory,17);
    box(8,39,137,34,ink);
    for(let i=0;i<9;i++) {
      const x=10+15*i;
      if(gauge[4+i]==="~") {
        box(x,42,13,29,"#24558a");
        box(x,42,13,22,"#1985bd");
        box(x,42,13,5,sky);
        box(x+1,43,8,1,ivory);
        box(x+2,49,2,8,"#2aaad1");
        box(x+8,55,2,2,sky);
        box(x+4,60,3,2,sky);
      } else {
        box(x,42,13,29,"#24324a");
        box(x+2,66,9,2,"#445570");
      }
    }
    print(gauge[14],159,56,gauge[14]==="0"?red:ivory,18);
    if(line[0]==="[") cursor(180,84);
  }

  // Preserve the original rows and their side legends in the DOM.
  // The gallery and offline edition both draw the same Roc view. Preserve
  // the original text if the format changes, including all action prompts.
  function sleds(pre,enabled) {
    const lines=pre.textContent.split("\n");
    const riders=[1,2].map(n=>lines[n]?.match(/^P([12]) +(\d+) m +HEAT (\d+) +(waiting|ready)$/));
    if (!lines[0].startsWith("SLIPSTREAM SLEDS") || !lines[3]?.startsWith("TRACK  START") ||
        riders.some((r,i)=>!r || +r[1]!==i+1)) return false;
    if (!enabled) return true;
    const density=pre.isConnected ? Math.min(3,Math.ceil(globalThis.devicePixelRatio||1)) : 1;
    canvas.width=360*density;
    canvas.height=210*density;
    ctx.setTransform(density,0,0,density,0,0);
    box(0,0,360,210,ink);
    for(let x=0;x<360;x+=2) {
      const height=Math.round(14+7*Math.sin(x/21)+6*Math.sin(x/12));
      box(x,33-height,2,height,slate);
      box(x,33-height,2,3,sky);
    }
    for(let y=0;y<21;y++) for(let x=0;x<3;x++)
      box(330+x*6,36+y*8,6,8,(x+y)%2?ivory:slate);
    riders.forEach(([,n,distance,heat,ready],i)=>{
      const y=40+i*84, x=12+22*Math.min(12,+distance), color=i?yellow:mint;
      box(7,y,319,75,"#1a3050");
      box(7,y+65,319,4,sky);
      for(let m=0;m<=12;m++)box(28+m*22,y+69,2,5,ivory);
      print("P"+n+"  "+distance+" m",62,y+13,color,15);
      print("HEAT "+heat,174,y+13,ivory,14);
      print(ready.toUpperCase(),276,y+13,ready==="ready"?mint:sky,14);
      sprite("sled",color,x,y+25,4);
    });
    const source=document.createElement("span");
    source.className="midway-source";
    source.textContent="\n"+lines.slice(1,4).join("\n")+"\n";
    pre.classList.add("illustrated");
    pre.replaceChildren(lines[0],source,canvas,lines.slice(4).join("\n"));
    return true;
  }

  return (pre,id,enabled)=>{
    if (id==="slipstream-sleds" && pre && ctx) return sleds(pre,enabled);
    const spec = layouts.get(id);
    if (!spec || !pre || !ctx) return false;
    if (!enabled) return true;
    const [start,height,width,offset,pitch,t] = spec;
    const lines = pre.textContent.split("\n");
    const rows = lines.slice(start,start+height);
    if (rows.length!==height || rows.some(line=>!line)) return false;
    const w = t==="tanks" ? 360 : 24*width+(t==="pass" ? 60 : 0);
    const h = t==="tanks" ? 168 : 24*height;
    // Preserve a single logical grid across gallery, phone and desktop.
    // Clicks use the same coordinates even at fractional page zoom.
    const density=pre.isConnected?Math.min(3,Math.ceil(Math.max(1,
      (globalThis.devicePixelRatio||1)*Math.max(1,(pre.parentElement?.clientWidth || w)/w)
    ))):1;
    if (canvas.width!==w*density || canvas.height!==h*density) {
      canvas.width=w*density;
      canvas.height=h*density;
    }
    canvas.dataset.logicalWidth=String(w);
    canvas.dataset.logicalHeight=String(h);
    canvas.midwayTokens=[];
    ctx.setTransform(density,0,0,density,0,0);
    selection = null;
    box(0,0,w,h,ink);
    const edges=t==="mirror"?lightMap(rows):null;
    if(t==="orbit"||t==="pass"||t==="peaks") backdrop(t,24*width,h);
    for (const [y,row] of rows.entries()) {
      if (t==="tanks") {
        if (y%2) continue;
        if (row.length<32 || rows[y+1].length<33) return false;
        for (const col of [0,1]) {
          ctx.save();
          ctx.translate(180*col,42*y);
          const line=row.slice(col*18,col*18+14),gauge=rows[y+1].slice(col*18);
          const selected = line[0]==="[";
          if (selected) selection={x:col,y:y/2,t,width:w,height:h};
          canvas.midwayTokens.push([col,y/2,line[1],selected,gauge[14]]);
          tank(line,gauge);
          ctx.restore();
        }
        continue;
      }
      for (let x=0;x<width;x++) {
        const split = t==="kart" || t==="tow";
        const middle = (width-1)/2;
        let i = offset + x*pitch;
        let number;
        if (split && x>middle) i = row.lastIndexOf("|") - 2*(width-x);
        if (t==="drift") i = x===0 ? 2 : x===6 ? row.length-1 : i-3;
        if (t==="stones" && x===4 && y===4) continue;
        if (t==="stones" && x===4) i=row.length-1;
        if (t==="glass" || (t==="stones" && x<4 && y<4)) number=row[i+1];
        let c = split && x===middle ? "|" : row[i];
        if (!c) return false;
        const selected = (t==="delta" && c==="@") || (["drift","glass","mirror","stones"].includes(t) && row[i-1]==="[");
        if (t==="delta" && selected) c=lines[start+height]?.match(/@ on (.)/)?.[1] ?? "@";
        ctx.save();
        ctx.translate(x*24,y*24);
        canvas.midwayTokens.push([x,y,c,selected,number]);
        const edge=t==="pass" && c==="|" ? (row[i-1]===" " ? -1 : 1) : 0;
        tile(t,c,17*x+31*y+x*y,number,x,y,edges,edge);
        if (selected) {
          cursor();
          selection={x,y,t,width:w,height:h};
        }
        ctx.restore();
      }
      if(t==="stones"&&y===4) {
        disc(108,108,10,"#253651");
        print("+2",108,109,yellow,12);
      }
      if (t==="pass") {
        const label = row.slice(21);
        print(label,w-30,y*24+13,label==="JUMP" ? mint : label==="GAP" ? red : ivory,17);
      }
    }
    canvas.classList.toggle("selectable",Boolean(selection));
    canvas.title=selection ? "Tap a cell to move the cursor" : "";
    const title = document.createElement("span");
    title.className="midway-title";
    title.textContent=lines[0];
    const source = document.createElement("span");
    source.className="midway-source";
    source.textContent="\n"+rows.join("\n")+"\n";
    const heading = start>1 ? "\n"+lines.slice(1,start).join("\n") : "";
    pre.classList.add("illustrated");
    pre.replaceChildren(title,heading,source,canvas,lines.slice(start+height).join("\n"));
    return true;
  };
}
