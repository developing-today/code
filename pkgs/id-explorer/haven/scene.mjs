// Drift Haven's postcard. Only fixed artwork and bounded state enter the SVG.
// Namespace paint servers so multiple postcards can share one document.
let serial = 0;
const harbors = [
  {
    sky: ["#121b49", "#215c8c", "#49b5b6", "#ffc599", "#434078"],
    haze: "#96ffe1", light: "#52ffdf", trim: "#219c9f", deep: "#195075",
    planet: ["#fff1ba", "#ffac89", "#e47188", "#764593", "#41396e"],
    trail: "#ffd896", cloud: "#baffde", hill: "#2b738d",
  },
  {
    sky: ["#251843", "#773767", "#e8785f", "#ffc665", "#863654"],
    haze: "#ffb458", light: "#ffcf63", trim: "#d05b41", deep: "#682545",
    planet: ["#cffff3", "#53c4db", "#5471c4", "#5f428c", "#382759"],
    trail: "#78eaff", cloud: "#ffdaa3", hill: "#a84750",
  },
  {
    sky: ["#150e3f", "#483487", "#a154ac", "#ff9eb2", "#473674"],
    haze: "#ffa8ff", light: "#ffc0f5", trim: "#a064cf", deep: "#4b327c",
    planet: ["#ffffdc", "#adfafb", "#6ca8eb", "#6751af", "#3b2b74"],
    trail: "#73faff", cloud: "#ffc2e5", hill: "#81449c",
  },
];

function clamp(value, max) {
  return Number.isInteger(value) ? Math.max(0, Math.min(max, value)) : 0;
}

// Standalone store art is deterministic across builds and never animates.
export function sceneSvg(state = {}) {
  return postcard(state, "haven-", true);
}

export function drawScene(node, state = {}) {
  const still = globalThis.matchMedia?.("(prefers-reduced-motion: reduce)")?.matches ?? false;
  node.innerHTML = postcard(state, "haven" + ++serial + "-", still);
}

function postcard({ port, pet, tier, decor, visitors, travel }, prefix, still) {
  port = clamp(port, 2);
  pet = clamp(pet, 2);
  tier = clamp(tier, 3);
  decor = clamp(decor, 3);
  visitors = clamp(visitors, 6);
  const h = harbors[port];
  const uid = key => prefix + key;
  const ink = key => "url(#" + uid(key) + ")";
  const edge = "#141e40";
  const milk = "#fff8dc";
  const dark = "#101933";
  const muted = "#506b92";
  const panel = "#84a5bf";
  const repeat = (count, draw) => Array.from({ length: count }, (_, i) => draw(i)).join("");
  const line = (d, stroke, w = 2) => `<path d="${d}" stroke="${stroke}" stroke-width="${w}" fill="none"/>`;
  const body = (d, fill, stroke = edge, w = 3) =>
    `<path d="${d}" fill="${fill}" stroke="${stroke}" stroke-width="${w}"/>`;
  const shape = (d, fill) => `<path d="${d}" fill="${fill}"/>`;
  const disk = (x,y,r,fill,ry = r) => `<ellipse cx="${x}" cy="${y}" rx="${r}" ry="${ry}" fill="${fill}"/>`;
  const at = (x, y, content, transform = "") =>
    `<g transform="translate(${x} ${y}) ${transform}">${content}</g>`;
  const shift = (dur, x, y) => still ? "" :
    `<animateTransform attributeName="transform" type="translate" values="0 0;${x} ${y};0 0"
      calcMode="spline" keySplines=".4 0 .6 1;.4 0 .6 1" dur="${dur}s" repeatCount="indefinite"/>`;
  const blink = dur => still ? "" :
    `<animate attributeName="opacity" values=".45;1;.45" dur="${dur}s" repeatCount="indefinite"/>`;
  const glint = (x,y,k) => at(x,y,
    shape("M0-11 Q1-1 8 0 Q1 1 0 11 Q-1 1-8 0 Q-1-1 0-11", milk),
    "scale(" + k + ")");
  const lit = (x,y,r) => disk(x,y,r,ink("radiance")) + disk(x,y,r/6,milk);
  const stops = colors => colors.map((color,i) =>
    `<stop offset="${i/(colors.length-1)}" stop-color="${color}"/>`).join("");
  const gradient = (name, colors, x = 0) =>
    `<linearGradient id="${uid(name)}" x2="${x}" y2="1">${stops(colors)}</linearGradient>`;
  const halo = (name, color) => `<radialGradient id="${uid(name)}">
    <stop stop-color="${color}"/><stop offset="1" stop-color="${color}" stop-opacity="0"/>
  </radialGradient>`;
  const skin = [
    ["#d7ffdc", "#4ddac5", "#2473a5"],
    ["#ffedac", "#ff9966", "#bf496c"],
    ["#ffd8ff", "#c491fa", "#5951b7"],
  ][pet];
  const glass = ink("glass");
  const metal = ink("metal");
  const hull = ink("hull");
  const paint = ink("paint");
  const fur = ink("fur");
  const defs = `<defs>
    <clipPath id="${uid("frame")}"><rect width="1000" height="480" rx="22"/></clipPath>
    <clipPath id="${uid("sphere")}"><circle r="86"/></clipPath>
    ${gradient("sky",h.sky)}
    ${gradient("globe",h.planet,.4)}
    ${gradient("glass",["#111b49","#1f5892","#69eaf0"],.75)}
    ${gradient("metal",["#fffce4","#b7dae6","#61739b"])}
    ${gradient("hull",["#526e99","#26365b","#141d3c"])}
    ${gradient("paint",["#ffe07c","#ff875b","#cd3954"],.2)}
    ${gradient("fur",skin,.32)}
    ${gradient("dome",["#f9ffff",h.light,h.trim,h.deep],.5)}
    ${gradient("ground",["#8ca6c1","#637a9d","#475e84"],.25)}
    ${halo("shine",h.haze)}
    ${halo("radiance",h.light)}
    ${halo("stars",milk)}
    ${halo("bloom",h.trail)}
  </defs>`;

  // The near half of the ring crosses in front of the planet.
  const planet = at(165,120,
    disk(0,0,149,ink("bloom")) +
    line("M-202 0 A202 36 0 0 1 202 0",h.trail,8) +
    disk(0,0,87,h.trail) +
    `<g clip-path="${ink("sphere")}">
      ${disk(0,0,86,ink("globe"))}
      <g opacity=".28">
        ${shape("M-90-50 Q-26-28 90-47 V-31 Q-13-18-90-31Z M-89 9 Q19 41 89 7 V33 Q48 47 0 37 T-89 30Z",milk)}
        ${line("M-81-19 Q-41-7 4-12 T88-17 M-61-61 Q-12-48 74-60 M-55 49 Q16 67 80 52",milk,4)}
        ${shape("M-100-5 Q-30-13 14 0 T115-7 Q56 23 5 9 T-100 10",h.planet[4])}
      </g>
      ${disk(-25,-6,16,h.planet[1],6)}
      ${disk(-28,-6,10,h.planet[2],3)}
      ${shape("M-30-89 C68-61 66 47-53 82 L100 99 101-99Z",h.planet[4]+"66")}
      ${line("M-83-7 A83 83 0 0 1 6-83",milk,3)}
    </g>
    ${line("M-206-3 C-216 48 208 51 206-3",h.trail,7)}
    ${line("M-186 2 C-183 36 174 39 187 1",milk,2)}
    ${line("M-210-6 C-250 52 233 63 216-6",h.trail,1)}
    ${lit(76,32,17)}`,"rotate(-17)");
  const sky = `<rect width="1000" height="480" fill="${ink("sky")}"/>
    <g opacity=".32">
      ${disk(800,166,462,ink("shine"),200)}
      ${shape("M0 169 Q322 82 562-12 H771 Q496 92 125 161Z",h.sky[2])}
      ${shape("M477 134 Q805 44 939 0 H990 Q807 76 477 134",h.haze)}
    </g>
    ${repeat(112,i=>disk((i*251+31*i*i+13)%1000,(i*191+41*i*i)%230,.55+i%4*.29, i%4 ? milk : h.light))}
    <g>${blink(3.4)}${[[371,34,.8],[450,122,.6],[35,48,.9],[543,100,1.1],[681,28,.6],[919,43,.8],[951,161,1.1],[315,152,.5]].map(p=>glint(...p)).join("")}</g>
    ${planet}
    ${disk(595,62,40,ink("shine"))}
    ${disk(595,62,18,h.planet[1])}
    ${shape("M581 73 A18 18 0 0 1 607 49 Q583 49 581 73",milk)}
    ${shape("M591 79 Q615 66 603 46 A18 18 0 0 1 591 79",h.planet[3])}
    ${line("M374 101 Q443 45 513 24",h.cloud,1)}
    ${glint(375,100,.7)}
    <g opacity=".68">${shift(23,18,0)}
      ${shape("M-25 225 H49 Q71 212 95 215 Q108 197 145 204 Q165 170 226 190 Q250 189 271 184 Q311 179 335 204 L472 213 Q362 229 216 225 L136 239 H-25Z M776 206 Q800 188 858 191 Q913 135 971 179 L1030 157 V226Z",h.cloud)}
      ${shape("M107 226 H256 L350 208 H422 L536 221 L292 238Z M7 194 H69 L101 190 L38 189Z M349 170 H399 L427 166 L370 165Z M838 164 L944 152 L882 152Z",milk)}
    </g>
    ${shape("M0 259 Q93 226 158 272 L300 239 Q471 154 682 260 L835 229 Q954 214 1000 184 V345 L0 324Z",h.hill)}
    ${shape("M0 316 Q101 287 266 312 L398 282 Q411 265 461 271 L834 262 L926 278 L1000 261 V363 L0 375Z",h.cloud)}
    ${shape("M0 331 L277 333 L342 312 Q390 306 462 320 L1000 368 V480 H0Z",h.sky[1])}
    ${shape("M171 339 L352 353 L274 358 M742 378 L1000 310 V339 M819 405 L1000 367 L1000 386 M438 468 L613 480 H330",h.sky[2])}`;

  function outpost(x, y, scale) {
    return at(x,y,body("M-78-9 L-22-22 H53 L79-8 L62 9 L15 21 L9 55 L-3 26 L-15 28 L-33 47 L-42 20 L-63 14Z",h.deep,h.hill,2) +
      shape("M-78-9 L-31 1 L29 2 L79-8 L53-23 H-22Z",h.sky[2]) +
      shape("M-47-9 V-34 H-26 V-16 L-9-21 V-52 L-4-66 L12-68 L19-47 V-22 H40 V-28 H50 V-10 L18-4Z",h.deep) +
      line("M3-70 V-89 M-34-34 V-44 M-44-27 H-33 M-8-51 H16 M1-37 V-12",h.sky[2],4) +
      lit(3,-88,14),"scale(" + scale + ")");
  }
  // Reinforced service decks. Their edge lights share the port's accent.
  function plinth(x, y, scale) {
    return at(x,y,body("M-99-8 L0-36 L99-8 V17 L24 43 H-26 L-99 17Z",hull) +
      body("M-99-8 L-24-35 H26 L99-8 L24 21 H-26Z",metal) +
      line("M-94 2 L-25 29 H25 L95 2",h.light,4) +
      line("M-80 18 L-40 34 M42 34 L82 18",edge,5),"scale(" + scale + ")");
  }
  const dock = `
    ${outpost(448,154,.58)}
    ${outpost(999,214,.76)}
    ${outpost(975,432,.45)}
    ${body("M417 302 V354 L456 396 L498 402 L508 425 L547 436 L569 469 L611 480 H803 L823 432 L871 413 L883 375 L932 360 V302Z",hull)}
    ${shape("M459 353 V394 L498 401 L509 424 L535 427 L526 391Z M589 396 L615 486 H711 L730 404 M794 390 L776 492 H808 L839 385",dark)}
    ${line("M559 422 L595 435 M579 444 L598 451 M809 443 L818 414 L853 399 M462 390 L430 352",h.light,4)}
    ${repeat(7, i=>at(623+12*i,441,shape("M-4-14 H4 L1 53 H-2Z",ink("radiance"))+line("M0-16 V8",h.light,5)))}
    ${body("M324 270 L968 270 V309 L934 333 L744 416 L711 428 H620 L349 325 L324 309Z",hull,edge,5)}
    ${line("M328 296 L355 313 L619 414 H709 L935 321 L962 303",dark,10)}
    ${line("M328 296 L355 313 L619 414 H709 L935 321 L962 303",h.light,3)}
    ${repeat(5,i=>at(393+i*45,331+i*17, body("M-6-15 L8-11 L16 16 L3 12Z",muted,edge,2)))}
    ${repeat(5,i=>at(756+i*37,392-i*15, body("M-6-13 L5-16 L4 10 L-9 17Z",muted,edge,2)))}
    ${body("M325 264 L584 157 H696 L952 247 L969 270 L951 287 L716 390 L618 392 L344 290 L325 274Z",ink("ground"),edge,5)}
    ${shape("M951 286 L737 381 L797 331 L696 277 L840 245Z M342 281 L618 386 L716 384 L567 319Z",muted)}
    ${line("M496 346 L777 197 M598 380 L865 224 M716 386 L930 250 M572 183 L865 320 M471 207 L778 353",muted,2)}
    ${line("M335 263 L593 161 H695 L948 250 L964 270 L946 283 L715 385 H619 L346 285",panel,5)}
    ${line("M739 374 L948 282 M617 387 L365 291",milk,2)}
    ${disk(523,285,181,edge,70)}
    ${disk(523,281,178,metal,67)}
    ${disk(523,281,171,muted,62)}
    ${disk(523,281,163,h.light,58)}
    ${disk(523,281,156,h.deep,55)}
    ${disk(523,281,132,muted,45)}
    ${line("M423 261 L407 268 M619 304 L637 297 M443 309 L464 314 M583 249 L606 255",panel,6)}
    ${body("M489 278 L536 261 L569 275 L522 292Z",h.deep,panel,3)}
    ${[364,404,444,484,524].map((x,i)=>at(x,289+15*i,
      line("M0 2 V-9",edge,7)+lit(0,-13,11))).join("")}
    ${repeat(6,i=>at(800+i*25,349-i*11,line("M0 4 V-6",edge,6)+lit(0,-9,11)))}
  `;
  function shrub(x,y,s) {
    return at(x,y,shape("M-3 7 Q-33 3-38-30 Q-18-26-8-12 Q-18-47 5-55 Q21-36 8-14 Q25-36 43-24 Q35 3 2 6Z",h.deep) +
      shape("M-29-29 Q-2-13 0-5 Q-2-39 4-52 Q16-23 4-5 Q23-25 41-24 Q24-18 4 2Z",h.light) +
      line("M0 4 L-17-11 M3 2 L16-10",h.trim,3) + disk(-18,-15,5,"#ff905d") + disk(15,-14,4,milk),
      "scale(" + s + ")");
  }
  function house() {
    if (port === 0) return `
      ${body("M-92 0 V-48 C-92-171 92-171 92-48 V0 Q2 50-92 0Z",ink("dome"),edge,5)}
      ${disk(0,-2,91,h.deep,21)}
      ${repeat(6,i=>shrub(-69+i*27,-20+(i%2)*14,1+(i%3)*.24))}
      ${line("M-50 7 V-60 Q-49-135 0-140 Q49-135 50-60 V8 M0-140 V19 M-91-54 Q-6-20 91-54",milk,4)}
      ${line("M-77-76 Q-70-109-34-123",milk,9)}
      ${body("M-16-136 L-14-147 L0-155 L14-147 L16-136Z",paint)}
      ${line("M0-154 V-170",edge,4)}
      ${lit(0,-172,16)}
      ${body("M-98-15 Q-4 26 98-15 V10 Q12 51-98 11Z",hull)}
      ${line("M-86-1 Q0 30 86-1",h.light,4)}`;
    if (port === 1) return `
      ${[-51,50].map((x,i)=>at(x,0,
        `<g>${shift(4+i,7,-8)}${disk(-4,-139,14,"#ffc491")}${disk(2,-160,10,"#ffe5be")}${disk(10,-175,5,milk)}</g>` +
        body("M-28 2 L-18-106 L-25-121 L-20-133 H20 L25-121 L18-106 L28 2Z",hull) +
        line("M-18-119 H18 M-13-103 H13 M-14-83 H14",h.light,6)+
        line("M-13-60 V-26",paint,7),"scale(1 " + (i ? .86 : 1.07) + ")")).join("")}
      ${body("M-92-1 V-32 L-41-70 L-34-102 H33 L39-70 L90-29 V3 L25 25 H-27Z",paint,edge,4)}
      ${body("M-46-10 L-28-65 L0-76 L29-65 L47-10 L31 22 H-28Z",hull)}
      ${disk(0,-25,48,ink("shine"))}
      ${body("M-27 14 V-30 Q0-77 27-30 V14Z","#ff803a",h.light,5)}
      <g>${blink(1.3)}${shape("M-15 10 Q-26-10-5-27 L1-8 L13-39 Q29-4 13 10",milk)}</g>
      ${line("M-82-10 L-65-23 M80-10 L63-23 M-27-86 H26",milk,5)}`;
    return `
      ${body("M-86 4 V-70 C-84-177 86-177 86-70 V5 L32 24 H-26Z",ink("dome"),edge,5)}
      ${shape("M0-146 Q53-107 36-33 L73-33 Q77-115 20-144Z",edge)}
      ${line("M-73-88 Q-58-125-26-131",milk,7)}
      ${at(10,-78,body("M0-17 H82 L95-24 H121 V26 H94 L82 17 H0Z",hull,edge,4) +
        body("M22-18 H40 V17 H22Z M69-18 H82 V18 H69Z",paint)+
        disk(121,1,14,edge,26)+disk(123,1,10,glass,21)+lit(126,-4,16),"rotate(-32)")}
      ${body("M-94-55 Q12-21 94-55 V0 L30 23 H-24 L-94 1Z",metal)}
      ${line("M-88-40 Q0-10 88-40",edge,11)}
      ${line("M-86-41 Q0-12 86-41",h.light,4)}
      ${body("M-16 18 V-11 Q3-26 16-11 V18Z",glass)}`;
  }
  const landmark = at(748,202,plinth(0,12,1.31)+house()+plinth(-4,41,.47)) +
    at(602,212,body("M-34 0 V-54 L-13-65 L-10-100 H9 L12-65 L34-54 V0 L7 10 H-7Z",hull) +
      line("M0-100 V-141",edge,4)+lit(0,-142,15)+
      body("M-23-86 L-16-106 H15 L23-86 V-75 H-23Z",metal)+
      line("M-17-87 H17",glass,9)+line("M-12-43 H12 M-12-30 H12 M-12-17 H12",h.light,6)+
      body("M3-134 L53-125 L40-117 L52-109 L3-113Z",paint,edge,2)) +
    at(888,259,plinth(0,0,.6)+
      body("M-34-12 V-55 Q0-100 34-55 V-11 Q1 11-34-12",metal)+
      line("M-29-38 Q0-23 29-38",glass,12)+line("M-29-18 Q0-7 29-18",h.trim,6)+
      line("M3-74 V-102",edge,4)+lit(3,-104,16));

  function traveler(i) {
    const [x,y] = [[680,343],[730,326],[777,299],[821,307],[720,369],[875,292]][i];
    const color = ["#ff9567","#65eff2","#ffdd77","#fa9cde","#a7e275","#bda0ff"][i];
    const arm = i%3===0 ? "M11-17 L20-26" : "M10-19 L16-9";
    return at(x,y,disk(1,0,20,"#18204277",6) +
      line("M-7-11 L-8-2 M6-12 L8-2",edge,8) +
      `<g>${shift(2+i*.21,0,-2)}
        ${line("M-10-17 L-16-10 "+arm,edge,10)}
        ${line("M-10-17 L-16-10 "+arm,color,5)}
        ${body("M-12-24 H11 L13-9 Q1-4-12-9Z",color)}
        ${body("M-16-39 Q-16-55 0-55 Q16-55 17-39 V-33 Q12-17-8-22 Q-19-25-16-39Z",color)}
        ${disk(3,-37,13,dark,10)}
        ${disk(6,-37,1.7,milk,3)}
        ${disk(12,-37,1,milk,2.4)}
        ${line("M-7-42 Q-3-46 2-45",panel,2)}
        ${line("M-10-47 L-5-50",milk,2)}
      </g>`,"scale("+(i%2 ? "-1 1" : "1")+")");
  }

  // The dorsal wing is behind the cabin, the port wing crosses the fuselage.
  const courier = `
    ${disk(476,289,128,"#0a173950",travel ? 10 : 28)}
    ${at(travel ? 465:438, travel ? 147:234, `
      <g>
        ${shift(4.7,travel ? -12:3,travel ? 9:-5)}
        ${body("M-48-25 L-91-83 L-55-91 L19-63 L44-22Z",paint,edge,4)}
        ${shape("M-80-80 L-55-86 L12-59 L-5-56",milk)}
        ${body("M-143-12 L-182-67 L-155-74 Q-136-76-104-59 L-52-18Z",paint,edge,5)}
        ${line("M-163-61 L-154-50 L-130-54",milk,5)}
        ${disk(-149,5,65,ink("radiance"),34)}
        ${travel
          ? shape("M-141-14 Q-206-9-378-13 L-232 1 L-440 11 L-250 17 L-298 23 L-136 20Z",h.light) +
            shape("M-142-5 L-314 6 L-215 10 L-240 12 L-141 15Z",milk)
          : shape("M-141-11 L-202 0 L-169 4 L-192 9 L-144 16Z",h.light)}
        ${body("M-146-22 L-78-35 L-43 23 L-141 31 L-159 12 L-159-10Z",hull,edge,4)}
        ${line("M-149-13 V16",h.light,6)}
        ${body("M-124-27 L-43-45 Q-6-57 41-46 L80-27 L126-15 Q160-6 174 9 Q179 25 118 35 L-19 49 L-88 40 L-125 17Z",metal,edge,5)}
        ${shape("M-92 16 Q46 33 170 9 Q169 21 124 29 L-21 44 L-79 39Z",hull)}
        ${body("M-122-27 L-34-46 L-71-14 L-65 12 L-127 9Z",paint)}
        ${line("M-112-16 L-93-20 M-112-6 L-98-9",edge,5)}
        ${body("M-26-33 Q12-92 77-54 Q97-42 112-17 L69-7 L-19-16Z",glass,edge,5)}
        ${line("M22-54 Q44-65 72-49 M80-43 L90-34",milk,5)}
        ${line("M17-54 Q44-47 48-12 M63-54 Q78-39 81-11",edge,5)}
        ${shape("M-17-14 L69-6 L115-19 Q153-12 168 7 L146 12 L99 3 L57 8Z",paint)}
        ${line("M141-6 L151 0",milk,4)}
        ${line("M74 25 L127 19",h.light,4)}
        ${disk(10,-1,9,edge)}
        ${disk(10,-1,5,h.light)}
        ${body("M-65-4 L-11-3 L41 17 L-56 68 L-119 67 L-62 25Z",paint,edge,5)}
        ${shape("M-92 57 L-34 18 L17 12 L-20 33 L-66 59Z",milk)}
        ${body("M-99 23 Q-75 5-16 12 Q10 16-7 35 L-89 48Z",metal,edge,4)}
        ${disk(-91,34,12,edge,15)}
        ${disk(-93,34,6,h.light,10)}
        ${disk(-103,36,27,ink("radiance"),16)}
        ${line("M-66 25 L-37 21",muted,4)}
        <g>${blink(1.8)}${lit(-105,65,13)}${lit(153,17,12)}</g>
      </g>`, travel ? "rotate(-10)" : "rotate(2)")}
  `;

  const overlook =
    body("M-14 369 L55 342 L245 337 L389 391 L451 481 H-14Z",hull,edge,5) +
    body("M-14 365 L56 340 L244 334 L394 389 L274 458 L-14 445Z",ink("ground"),edge,5) +
    line("M-10 438 L268 452 L384 388",metal,6) +
    line("M-10 459 L270 475 L401 404",h.light,6) +
    line("M245 338 L110 442 M312 368 L186 445 M0 377 L313 408",muted,3) +
    disk(151,408,100,"#11193777",23);
  const plant = (x,y,size) => at(x,y,
    disk(4,-1,43,"#15214566",11)+
    body("M-33-38 H33 L25-4 Q1 8-25-4Z",paint)+
    disk(0,-37,35,edge,9)+shrub(0,-37,1) +
    line("M-27-27 Q0-17 26-27",milk,4),"scale("+size+")");
  const furnishings =
    plant(-5,398,1.14)+
    (decor>=1 ? plant(289,394,.82) : "")+
    (decor>=2 ? at(339,391,
      body("M-12 0 L-8-11 H8 L12 0Z",hull)+line("M0-8 V-73",edge,6)+
      body("M-16-97 L0-109 L16-97 L12-71 H-12Z",h.light)+
      line("M-15-96 H15 M-12-75 H12",edge,4)+lit(0,-85,34)) : "")+
    (decor===3 ? at(28,363,
      line("M0 0 V-135 Q2-144 10-144 H34 L37-128",edge,6)+
      line("M2-135 Q21-113 37-119",h.light,3)+
      body("M36-130 L51-113 L36-95 L21-113Z",paint)+lit(36,-113,27)+
      line("M35-96 V-84",h.light,4)) : "");

  function ear() {
    if (pet===0) return body("M-49-85 Q-75-93-78-137 Q-43-135-25-104Z",fur,edge,4)+
      shape("M-55-98 Q-67-110-69-125 Q-45-119-39-101Z","#ff9080");
    if (pet===1) return body("M-45-75 Q-84-67-85-102 L-70-99 L-81-120 Q-48-118-36-100Z",fur,edge,4)+
      line("M-53-92 L-68-106 M-61-86 L-73-91",milk,3);
    return body("M-43-87 Q-85-64-72-36 Q-63-21-43-53 L-28-99Z",fur,edge,4)+
      line("M-65-52 L-56-68",skin[0],4);
  }
  function eye(x) {
    return at(x,-72,`<g>
      ${still ? "" : `<animateTransform attributeName="transform" type="scale"
        values="1 1;1 1;1 .05;1 1;1 1" keyTimes="0;.792;.805;.822;1" dur="5.2s" repeatCount="indefinite"/>`}
      ${disk(0,0,10,dark,14)}${disk(-3,-5,3.5,milk)}${disk(4,4,2,skin[0])}
    </g>`);
  }
  const buddy = at(152,415,`
    <g>${shift(3.3,0,-2)}
      ${body("M20-11 Q58-16 60-43 Q78-37 77-21 Q72 1 29-4Z",fur,edge,4)}
      ${shape("M60-36 Q73-29 72-20 L62-15 L60-22 L54-22Z",skin[0])}
      ${body("M-36-9 Q-39-35-28-56 H32 Q52-25 36-6 Q0 6-36-9Z",fur,edge,4)}
      ${disk(2,-23,24,milk,20)}
      ${[-1,1].map(k=>at(0,0,ear()+
        body("M-38-5 Q-39-22-23-19 Q-10-15-12-3 Q-28 2-38-5Z",skin[0])+
        body("M-43-36 Q-46-12-31-19 Q-26-20-24-36Z",fur),"scale("+k+" 1)")).join("")}
      ${tier>=1 ? body("M-43-47 H42 L29-32 L-9-34 L-29-17 L-29-30 L-46-25Z",paint) : ""}
      ${body("M-52-89 C-55-118-12-126 15-118 Q53-115 56-83 Q68-42 19-40 H-12 Q-66-42-52-89Z",fur,edge,4)}
      ${shape("M-26-55 Q-15-70 1-60 Q16-68 31-55 Q23-42 1-44 Q-16-42-26-55Z",milk)}
      ${pet===0 ? shape("M-27-112 L-16-91 L-8-111 L2-90 L12-111 L26-97 L31-110 Q5-122-27-112",skin[0]) :
        pet===1 ? line("M-18-110 L-13-102 M-1-114 V-104 M15-110 L12-101",skin[2],5) :
        line("M-16-113 Q-27-136-39-130 M18-112 Q31-136 44-128",edge,4)+lit(-39,-130,20)+lit(44,-128,20)}
      ${disk(-34,-57,9,"#ff8896",4)}${disk(38,-57,9,"#ff8896",4)}
      ${eye(-20)}${eye(25)}
      ${line("M-8-57 Q-3-50 2-58 Q8-50 13-57",edge,3)}
      ${shape("M-2-62 Q2-66 7-62 L2-57Z",edge)}
      ${tier>=2 ? body("M-8-38 L0-47 L9-38 L0-25Z",h.light,edge,2)+lit(0,-37,12) : ""}
      ${tier===3 ? body("M-24-119 L-28-141 L-12-132 L0-151 L14-132 L27-141 L23-119Z","#ffd45d",edge,4)+
        disk(0,-131,5,"#ec6363")+glint(27,-141,.7) : ""}
    </g>`, "scale(" + [.85,.96,1.08,1.2][tier] + ")");

  return `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 1000 480" width="100%"
    display="block" role="img" aria-label="${["Greenhouse","Foundry","Observatory"][port]} spaceport, courier ${travel?"in flight":"at the landing pad"} and companion"
    stroke-linecap="round" stroke-linejoin="round">${defs}
    <g clip-path="${ink("frame")}">
      ${sky}${dock}${landmark}${repeat(visitors,traveler)}${courier}
      ${overlook}${furnishings}${buddy}${plant(1,482,1.02)}
      ${glint(250,332,.65)}${glint(76,384,.6)}
    </g>
  </svg>`;
}
