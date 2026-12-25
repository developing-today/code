// Last Rescue • original 24-pixel sprites. The game supplies the clock,
// so pausing the game or drawing a still needs no separate animation loop.
const ink="#0b1a38", pearl="#fff6d8", white="#fffcf1", gold="#ffca4b";
const common={
  "#":ink, W:white, w:pearl, c:"#c7e1eb", d:"#739bc0", n:"#2c416d",
  R:"#ff5544", r:"#bc283e", y:gold, Y:"#ffed90", o:"#f39238",
  t:"#7bf5ec", b:"#31a4ce", p:"#ff9585", a:"#966380",
};
const hulls=[
  ["#ff5544","#bd293e","#ff9566"], ["#45e2ba","#138888","#afffce"],
  ["#ffc93d","#d36b1d","#fff199"], ["#b489ff","#7044d2","#e9c4ff"],
  ["#55b8ff","#3661bf","#94efff"], ["#ff74b1","#bb366f","#ffc0cd"],
];
const pelts={
  fox:    {F:"#fe8834",H:"#ffbb58",D:"#d24b26",L:pearl,S:"#ffc771"},
  rabbit: {F:"#fff7e9",H:white,D:"#c5bddf",L:"#fffdfa",S:"#e7def7"},
  bear:   {F:"#c47749",H:"#efaa5e",D:"#8e4936",L:"#ffdd96",S:"#ecae68"},
};
const castaways={
  fox:[
    ".##..........##.",
    ".#H#........#H#.",
    ".#HF##....##FH#.",
    ".#HpFF####FFpF#.",
    ".#HppFHHHHFppD#.",
    ".#HHFHHHHFFFFD#.",
    "#FFHHHFFFFFFFFD#",
    "#wFFFFFFFFFFFFL#",
    "#LLFFFFFFFFFFLL#",
    "#LLLFFFFFFFFLLL#",
    "#LLppLFFFFLppLL#",
    ".#LLLLL##LLLLL#.",
    "..#LLLLLLLLLL#..",
    "...##SLLLLS##...",
    ".....######.....",
  ],
  rabbit:[
    ".....######.....",
    "...##HHHHHF##...",
    "..#HHHHFFFFFF#..",
    ".#HHFFFFFFFFFD#.",
    ".#HFFFFFFFFFFD#.",
    "#FFFFFFFFFFFFFD#",
    "#FFFFFFFFFFFFFD#",
    "#FFppFLLLLFppFD#",
    ".#FLLLLaaLLLLD#.",
    "..#FLLLLLLLLD#..",
    "...##DFFFFD##...",
    ".....######.....",
  ],
  bear:[
    "..###......###..",
    ".#HHH######HHH#.",
    "#HFaaHHHHFFaaFF#",
    "#Ha#HFFFFFFFa#D#",
    ".#HHFFFFFFFFFD#.",
    ".#HFFFFFFFFFFD#.",
    ".#FFFFFFFFFFFD#.",
    "#FFFFFFFFFFFFFD#",
    "#FFFFFFFFFFFFFD#",
    "#FFppFLLLLFppFD#",
    ".#FLLLL##LLLLD#.",
    "..#FLLLLLLLLD#..",
    "...##DFFFFD##...",
    ".....######.....",
  ],
};
const ring=[
  "......########......",
  "...###WWRRRRWW###...",
  ".##RRR########RRR##.",
  "#WWR##DDFFFFDD##RWW#",
  "#WW##DDDFFFFDDD##WW#",
  "#cwWRRR######RRRWwc#",
  ".#cwRRRWWWWWWRRRwc#.",
  "..##rrRwWWWWwRrr##..",
  "....###cccccc###....",
  ".......######.......",
];

function friend(stamp,kind,phase,blink) {
  if(kind==="rabbit") {
    const ear=[".##.","#HH#","#Hp#","#Hp#","#Fp#","#Fp#","#FD#","#FD#"];
    stamp(6,0,ear);
    stamp(14,phase===3?1:0,ear);
  }
  stamp(2,13,ring);
  // One paw holds the ring. The other waves just above it.
  stamp(16,11,[".####",".#HF#","#HFF#","#FFD#","#DD#.","###.."]);
  stamp([18,19,19,18][phase],[10,8,7,8][phase],
    [".###.","#LHL#","#HFH#","#HFF#",".#DD#","..##."]);
  stamp(4,17-castaways[kind].length,castaways[kind]);
  for(const x of [7,14]) {
    stamp(x,9,blink ? ["...","###","..."] : ["###","#W#",".##"]);
  }
  stamp(10,13,[".##.","..#.",".##."]);
  stamp(2,14,[".###.","#LHL#","#HFF#",".#DD#","..##."]);
}

const sideTug=[
  "....###...............",
  "...#www#...####.......",
  "...#nnn#..#yyyy#......",
  "...#RRR#####ww#.......",
  "...#rrr#WWWWWWW#......",
  "..##nn#wwwwwwwww#.....",
  "..#wwww########w#.....",
  "..#w#tw#tt#ttt#w#.....",
  ".##w#bb#bb#bbb#w#..###",
  ".#ww###########w###WH#",
  "##WwwwwwwwwwwwwwWWWHR#",
  "#HHHHHHHHHHHHHHHRRRR#.",
  "#RR###RRRRRRR###RRRR#.",
  ".##ncn#RRRRR#ncn#rr#..",
  "..#n#n#rrrrr#n#n#r#...",
  "..##n##ccccc##n###....",
  "....##nnnnnnn##.......",
  "......#######.........",
];
const deck=[
  ".......##.......",
  "......#HH#......",
  ".....#HWRR#.....",
  "....#HWWwRR#....",
  "...#HWWwwwRR#...",
  "..#HWwccccwRR#..",
  ".#HWwccccccwRR#.",
  ".#Hwc######cwR#.",
  "#HWc#nnnnnn#cwR#",
  "#HWc#nnnnnn#cwR#",
  "#Rwc#nnnnnn#cwR#",
  "#Rwc#nnnnnn#cwr#",
  "#Rwc#nnnnnn#cwr#",
  "#Rwc#nnnnnn#cwr#",
  "#Rwc#nnnnnn#cwr#",
  "#Rwc#nnnnnn#cwr#",
  "#Rwc#nnnnnn#cwr#",
  ".#Rwccccccccwr#.",
  ".#rwwwwwwwwwrr#.",
  "..#rrrrrrrrrr#..",
  "...#nnnnnnnn#...",
  "....########....",
];
function tug(stamp,h,phase) {
  const flash=(phase===1 || phase===3) ? ["YY","WW"] : ["oo","yy"];
  if(h===1 || h===3) {
    stamp(1,4,sideTug);
    stamp(13,5,flash);
    stamp(4-phase,2-(phase>>1),phase<3 ? ["cc.","dcc"] : ["d..","..c"]);
    stamp(1,18+phase%2,["tt.",".cc"]);
  } else {
    const north=h===0;
    stamp(4,1,north ? deck : deck.slice().reverse());
    stamp(6,north?7:8,[
      ".##########.",
      "#WWWWWWWWWW#",
      "#w########w#",
      "#w#tt##tt#w#",
      "#w#bb##bb#w#",
      "#w########w#",
      ".#wwwwwwww#.",
      "..#cccccc#..",
      "...######...",
    ]);
    stamp(9,north?15:3,[".####.","#WWww#","#nnnn#","#RRRR#","#rrrr#",".####."]);
    stamp(10,north?5:16,["####","#yy#","####"]);
    stamp(11,north?6:17,flash);
    stamp(10+phase%2,north?20:1,phase<3 ? [".cc","dc."] : ["c..","..d"]);
    stamp(3,north?15:6,[".#","tc"]);
    stamp(19,north?15:6,["#.","ct"]);
  }
}

const squid={
  F:"#6535ab", D:"#402475", H:"#ad6deb", V:"#e28aff", s:"#fd67a8",
  E:"#ff703e", B:"#ffcc42",
};
function monster(stamp,phase) {
  // Curl alternate arms behind the mantle.
  for(let side=0;side<2;side++) {
    const reach=[1,0,1,2][(phase+side*2)%4];
    stamp(0,6+reach,[".###..","#HVH#.","#VF#..","#HF#..","#FFs#.","#DFs#.","#DFF##",".#DFF#",".#DDF#","..###."],side===1);
  }
  stamp(4,2+phase%2,[
    ".....######.....",
    "...##HHHHFF##...",
    "..#HHVVHHFFFF#..",
    ".#HHVHHFFFFHFD#.",
    ".#HHHFFFFFFFFD#.",
    "#HFFHFHFFFFHFFD#",
    "#HFFFFFFFFFFFFD#",
    "#FF###FFFF###FD#",
    "#F#EEE####EEE#D#",
    "#D#WBBE##EBBW#D#",
    "#D#BB#B##B#BB#D#",
    ".#D#BB#DD#BB#D#.",
    ".#DD##FFFF##DD#.",
    "..#DF######FD#..",
    "..#DF#W##W#FD#..",
    "...#DF####FD#...",
    "....########....",
  ]);
  for(let side=0;side<2;side++) {
    stamp(1,15+((phase+side)%2),[
      "....####....",
      "...#HHFF#..#",
      "..#HFFDF###H",
      ".#FFs#DFFFFF",
      "#HFs#.#DsFsD",
      "#FF#...#DDD#",
      ".##.....###.",
    ],side===1);
  }
}

function tower(stamp,phase) {
  stamp(2,15,[
    ".....#######........",
    "...##ncccnnn##......",
    "..#dcdddddnddd##....",
    ".#nnndndnnnnnddn###.",
    "#dccdnnddcddnndnnon#",
    "#nddndnnnddnnoooooo#",
    ".#####nnnnn#ooyooyo#",
    "......#####.########",
  ]);
  stamp(5,0,[
    "......##......",
    ".....#YY#.....",
    "....#RRRR#....",
    "...#pRRRRr#...",
    "..#RRRRRrrr#..",
    ".############.",
    "..#Yy#WW#yY#..",
    "..#yy#YY#yy#..",
    ".############.",
    ".#nnnnnnnnnn#.",
    "..##WWwwwc##..",
    "...#Ww##wc#...",
    "...#Ww##wc#...",
    "..#pRRRRRrr#..",
    "..#pRRRRRrr#..",
    "..#pRRRRRrr#..",
    "..#WWwwwwwc#..",
    ".#WWww##wwcc#.",
    ".#Www#nn#wcc#.",
    ".#www#ny#wcc#.",
    "..##########..",
  ]);
  stamp(3,5,phase<2 ? ["Y.......","..y.....","Y......."] : [".y....","Y.....","..y..."],phase>=2);
  stamp(15,6,phase===1 ? ["...YY..","...yyYY"] : ["...y...","....Y.."],phase>=2);
}

function can(stamp,phase) {
  stamp(4,3,[
    ".........#####..",
    ".####...#YYyyy#.",
    "#nccn#.#Yy###o#.",
    "#nnnn##Yy#..#o#.",
    ".#ooyyYYy####o#.",
    "#YYYYYYYYyyyyyo#",
    "#Yyoyyyyyyyyoyo#",
    "#Yyyoyy##yyoyyo#",
    "#Yyyyy#nn#yyyyo#",
    "#Yyyy#nnnn#yyyo#",
    "#Yyy#nnnnnn#yyo#",
    "#Yyy#nnbnnn#yyo#",
    "#Yyy#nnnnnn#yoo#",
    "#Yyyy#nnnn#yyoo#",
    "#Yyyoy####yoyoo#",
    "#Yyoyyyyyyyyooo#",
    "#oyyyyyyyyyoooo#",
    ".#oooooooooooo#.",
    "..############..",
  ]);
  if(phase<2) stamp(5+phase*7,7,["..W..","WWWWW","..W.."]);
}

function shell(stamp,phase) {
  stamp(2,4,[
    ".......######.......",
    "....###VVppVV###....",
    "..##pVVHppppHVVp##..",
    ".#pVVHHFFppFFHHVVp#.",
    "#VVHHFFHFHHFHFFHHVV#",
    "#HFFHFFFHFFHFFFHFFH#",
    ".#FFDFDDHFFHDDFDFF#.",
    ".#DFDDDDDDDDDDDDFD#.",
    "..#DDDDDDDDDDDDDD#..",
    "..#DDDDDDDDDDDDDD#..",
    ".##DDDDDDDDDDDDDD##.",
    "#pVHHHDDDDDDDDHHHVp#",
    "#FpVVVHHHHHHHHVVVpF#",
    ".#HFpVVppppppVVpFH#.",
    "..##HFpVHHHHVpFH##..",
    "....##FFFHHFFF##....",
    "......########......",
  ]);
  stamp(7,7,[
    "...###....",
    ".##ttt##..",
    "#ttWWttt#.",
    "#tWWWtttb#",
    "#tWWttbbb#",
    "#ttttbbbb#",
    ".#tbbbbbn#",
    ".#bbbbbn#.",
    "..#nnnn#..",
    "...####...",
  ]);
  stamp(12,phase===1?2:3,phase%2 ? ["..W..","..W..","WWWWW","..W..","..W.."] : [".W.","WWW",".W."],phase>=2);
}

const cache=new Map();
function paint(kind,phase,blink,h,c) {
  const palette={...common,...pelts[kind]};
  if(kind==="boat") [palette.R,palette.r,palette.H]=hulls[c];
  if(kind==="kraken" || kind==="star") Object.assign(palette,squid);
  const runs=[];
  function stamp(x,y,rows,reflect=false) {
    for(let i=0;i<rows.length;i++) {
      const row=rows[i];
      for(let j=0;j<row.length;) {
        const color=palette[row[j]];
        let end=j+1;
        while(end<row.length && row[end]===row[j]) end++;
        if(color) runs.push([reflect?24-x-end:x+j,y+i,end-j,color]);
        j=end;
      }
    }
  }
  switch(kind) {
    case "boat": tug(stamp,h,phase); break;
    case "home": tower(stamp,phase); break;
    case "kraken": monster(stamp,phase); break;
    case "fuel": can(stamp,phase); break;
    case "star": shell(stamp,phase); break;
    default: friend(stamp,kind,phase,blink);
  }
  return runs;
}

// Snap span endpoints together to avoid hairline cracks at fractional zoom.
// Cache geometry, never canvases, guest instances or application state.
export function drawSprite(ctx,kind,x,y,size,t=0,options={}) {
  if(!(size>0) || !["fox","bear","rabbit","boat","home","fuel","kraken","star"].includes(kind)) return;
  const boat=kind==="boat";
  const h=boat && Number.isInteger(options.h) && options.h>=0 && options.h<4 ? options.h : 0;
  const c=boat && Number.isInteger(options.c) && options.c>=0 && options.c<6 ? options.c : 0;
  const time=Number.isFinite(t) ? Math.max(0,t) : 0;
  const phase=Math.floor(time/(kind==="kraken"?170:220))%4;
  const blink=Boolean(pelts[kind]) && time%3100>2950;
  const key=kind+":"+phase+":"+Number(blink)+":"+h+":"+c;
  if(!cache.has(key)) cache.set(key,paint(kind,phase,blink,h,c));
  const scale=size/25;
  const bob=kind==="home" ? 0 : Math.sin(time*.004)*scale*.64;
  const left=x-12*scale,top=y-12*scale+bob;
  ctx.save();
  try {
    for(const [u,v,w,color] of cache.get(key)) {
      const start=boat && h===3 ? 24-u-w : u;
      const x0=Math.round(left+start*scale),y0=Math.round(top+v*scale);
      ctx.fillStyle=color;
      ctx.fillRect(x0,y0,Math.round(left+(start+w)*scale)-x0,Math.round(top+(v+1)*scale)-y0);
    }
  } finally { ctx.restore(); }
}
