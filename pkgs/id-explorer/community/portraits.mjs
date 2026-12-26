// Portrait edition 2. Treat the tables, index order, mixing and drawing as a
// permanent edition. Add a new codec for new art. Persist the selected indices,
// not the roll number, so a future editor can inherit individual choices.
const catalog = {
  base: ["Otter","Dolphin","Parakeet","Fox","Cat","Rabbit","Panda","Koala","Bear",
    "Raccoon","Tiger","Lion","Dog","Mouse","Deer","Wolf","Bat","Red panda",
    "Cow","Sheep","Pig","Frog","Dragon","Axolotl","Turtle","Seal","Shark",
    "Narwhal","Owl","Penguin","Duck","Puffin","Bee","Moth","Octopus","Robot"],
  hat: ["None","Wizard","Miner","Crown","Beret","Sailor","Sprout","Beanie",
    "Top hat","Sun hat","Goggles","Bow","Pilot","Flower","Ball cap","Chef"],
  outfit: ["Scarf","Cape","Overalls","Sailor","Jacket","Bow tie","Poncho",
    "Turtleneck","Sweater","Kimono","Tunic","Space suit"],
  gear: ["None","Star wand","Tea","Satchel","Field book","Lantern","Paintbrush",
    "Leaf","Camera","Compass","Telescope","Crystal"],
  pose: ["Smile","Curious","Wink","Dreaming","Delighted","Surprised","Shy","Proud"],
  effect: ["None","Sparkles","Bubbles","Hearts","Confetti","Snow","Fireflies","Petals"],
  background: ["Sunburst","Hills","Waves","Orbit","Dunes","Dusk","Forest","Clouds","Tiles","Arches"],
  palette: ["Lagoon","Sorbet","Twilight","Grove","Aurora","Honey","Drift","Orchid",
    "Canyon","Pool","Festival","Glacier","Fern","Dawn","Ink","Sunset"],
};
for (const choices of Object.values(catalog)) Object.freeze(choices);
export const portraitTraits = Object.freeze(catalog);
const keys = Object.keys(catalog);

export const edition3 = Object.freeze({...catalog,
  frame: Object.freeze(["Halo","Pearls","Sun rays","Mosaic","Orbit","Laurel"]),
  crest: Object.freeze(["Star","Moon","Heart","Leaf","Gem","Bolt","Anchor","Flower"]),
});
const keys3 = Object.keys(edition3);

function mix(id, channel, seed, edition=2) {
  // Independent channels use the full public ID, including digits omitted
  // from the short ID. These visual cues never authenticate an account.
  const input = "portrait/" + edition + "/" + id + "/" + seed + "/" + channel;
  let h = 2166136261;
  for (let i=0; i<input.length; i++) h = Math.imul(h ^ input.charCodeAt(i),16777619);
  h = Math.imul(h ^ (h >>> 16),0x7feb352d);
  h = Math.imul(h ^ (h >>> 15),0x846ca68b);
  return (h ^ (h >>> 16)) >>> 0;
}

export function portraitFor(id, seed=0) {
  return Object.fromEntries(keys.map(key => [key,catalog[key][mix(id,key,seed) % catalog[key].length]]));
}

// Only inherit catalog values explicitly selected by the owner. The frozen
// English tokens are stable keys shared by both editions, never UI translations.
export function portraitV3(id, seed=0, source={}, retain=[]) {
  const result = Object.fromEntries(keys3.map(key => {
    const choices = edition3[key];
    return [key, choices[mix(id,key,seed,3) % choices.length]];
  }));
  const src = source && typeof source === "object" ? source : {};
  const keep = retain == null ? [] : retain;
  if (typeof keep[Symbol.iterator] !== "function") {
    throw new RangeError("Cannot inherit portrait trait.");
  }
  for (const key of keep) {
    if (!keys3.includes(key) || !Object.hasOwn(src, key) || !edition3[key].includes(src[key]))
      throw new RangeError("Cannot inherit portrait trait.");
    result[key] = src[key];
  }
  return result;
}

export function encodePortrait(traits) {
  const modern = traits && ("frame" in Object(traits) || "crest" in Object(traits));
  const digits = (modern ? keys3 : keys).map(key => edition3[key].indexOf(traits?.[key]));
  if (digits.includes(-1)) throw new RangeError("Unknown portrait trait.");
  return (modern ? "p3:" : "p2:") + digits.map(n => n.toString(36)).join("");
}

export function validPortrait(value) {
  if (typeof value !== "string") return false;
  const slots = /^p2:[0-9a-z]{8}$/.test(value) ? keys :
    /^p3:[0-9a-z]{10}$/.test(value) ? keys3 : null;
  return !!slots && slots.every((key,i) => parseInt(value[i+3],36) < edition3[key].length);
}

export function decodePortrait(value) {
  if (!validPortrait(value)) return null;
  const slots = value.startsWith("p3:") ? keys3 : keys;
  return Object.fromEntries(slots.map((key,i) => [key,edition3[key][parseInt(value[i+3],36)]]));
}

const shade = (h,s,l) => "hsl(" + ((h % 360 + 360) % 360) + "," + s + "%," + l + "%)";
const baseHue = (id,hue) => Number.isInteger(hue) && hue >= 0 && hue < 360 ? hue :
  (parseInt(String(id).slice(-6),16) || 0) % 360;

// The primary sits at the profile's hue. The other four colors vary by
// palette and ID, including for two IDs with the same 24-bit color number.
export function portraitColors(id, traits=portraitFor(id), hue, mode) {
  const h = baseHue(id,hue);
  const k = catalog.palette.indexOf(traits?.palette);
  const offset = [155,45,215,88,175,62,250,135,290,193,110,232,74,324,265,144][k] ?? 155;
  const tone = mix(id,"tone",0);
  const second = h + offset + (tone % 19) - 9;
  const s = mode==="soft" ? 52 : mode==="bold" ? 94 : 78;
  const l = 58 + ((tone >>> 9) % 9) + (mode==="soft" ? 8 : 0);
  return [shade(h,s,l),shade(second,s,67),shade(h+25+(tone>>>20)%19,s,83),
    shade(second+142,s,77),shade(h-22,s-18,30)];
}

const ink="#17243b", white="#fff9e9", gold="#ffcc58", pink="#ff957f", dark="#354059";
const path=(d,fill="none",w=3)=>'<path d="'+d+'" fill="'+fill+'" stroke-width="'+w+'"/>';
const oval=(x,y,rx,ry,fill,w=0)=>'<ellipse cx="'+x+'" cy="'+y+'" rx="'+rx+'" ry="'+ry+
  '" fill="'+fill+'" stroke-width="'+w+'"/>';
const dot=(x,y,r,fill,w=0)=>oval(x,y,r,r,fill,w);
const move=(transform,shape)=>'<g transform="'+transform+'">'+shape+'</g>';
const pair=shape=>shape+move("translate(120 0) scale(-1 1)",shape);
const star=(x,y,r,fill)=>move("translate("+x+" "+y+") scale("+(r/10)+")",
  path("M0-10Q1-1 9 0Q1 1 0 10Q-1 1-9 0Q-1-1 0-10Z",fill,0));

function scenery(key,[p,s,a,b,d]) {
  const sky=path("M0 0H120V120H0Z",p,0);
  switch (key) {
    case "Hills": return sky+dot(94,25,15,a)+path("M0 75L30 24 55 60 88 41 120 65V120H0Z",s,0)+
      path("M0 69Q45 45 120 77V120H0Z",d,0);
    case "Waves": return sky+path("M0 0H120V40Q109 58 91 44T60 47T30 46T0 40Z",a,0)+
      path("M0 65Q15 78 30 65T60 65T90 65T120 65V120H0Z",d,0);
    case "Orbit": return sky+dot(57,68,67,d)+dot(21,30,9,s)+
      path("M7 34L35 26","none",2)+dot(92,39,4,b)+star(84,18,6,a);
    case "Dunes": return sky+dot(30,28,23,b)+path("M0 37Q19 27 57 55T120 44V120H0Z",s,0)+
      path("M0 68Q51 76 120 48V120H0Z",a,0);
    case "Dusk": return path("M0 0H120V120H0Z",d,0)+dot(87,31,22,a)+dot(79,24,20,d)+
      star(22,22,7,white)+star(16,37,4,p)+star(99,59,5,white);
    case "Forest": return sky+pair(path("M0 60L13 20 27 59H21L35 89H0Z",d,0))+
      pair(path("M0 85L23 48 39 83H34L45 106H0Z",s,0));
    case "Clouds": return sky+path("M0 30Q16 14 25 34Q38 30 48 50H0ZM120 29Q93 15 89 46L120 50Z",white,0)+
      path("M0 74Q19 55 35 76L86 69Q114 42 120 65V120H0Z",a,0);
    case "Tiles": return sky+path("M0 0H30V30H0ZM60 0H90V30H60ZM30 30H60V60H30ZM90 30H120V60H90ZM0 60H30V90H0ZM90 90H120V120H90Z",a,0);
    case "Arches": return sky+oval(60,82,53,78,s)+oval(60,82,45,68,a)+oval(60,82,35,57,d);
    default: return sky+path("M60 60L24 0H43ZM60 60L77 0H96ZM60 60L120 20V38ZM60 60L120 79V100ZM60 60L0 100V79ZM60 60L0 38V20Z",a,0);
  }
}

function effects(key,[p,s,a,b]) {
  switch (key) {
    case "Sparkles": return star(15,52,10,white)+star(105,28,8,b)+star(102,56,5,white);
    case "Bubbles": return pair(dot(13,56,6,a,1.5)+dot(11,54,1.7,white))+dot(102,38,3,white);
    case "Hearts": return pair(path("M15 43C6 33 0 47 15 56C30 47 24 33 15 43Z",pink,1.6));
    case "Confetti": return pair(path("M9 44L16 48 13 53 6 49ZM16 24L19 31 23 29 20 22Z",s,1.4))+dot(105,66,3,white);
    case "Snow": return pair(dot(14,44,3,white)+dot(20,24,2,white)+dot(8,56,1.5,white)+star(15,69,5,white));
    case "Fireflies": return pair(dot(13,42,5,gold)+dot(13,42,2.5,white)+dot(8,55,2,gold))+dot(97,22,4,b);
    case "Petals": return pair(path("M10 36Q22 37 14 49Q6 46 10 36ZM18 62Q11 68 6 59Q15 51 18 62Z",b,1.4));
    default: return "";
  }
}

function coat(key,[p,s,a,b,d]) {
  const base=path("M18 124Q20 85 60 82Q100 85 102 124Z",d,4);
  switch (key) {
    case "Cape": return base+path("M15 119L24 83 60 98 96 83 105 119 60 104Z",s)+dot(60,102,7,gold,3);
    case "Overalls": return base+path("M30 94L40 89 45 108H75L80 89 90 94 86 125H34Z",p)+pair(dot(39,106,3,gold,1));
    case "Sailor": return base+path("M29 90H91L60 116Z",white)+path("M43 94H77L60 107Z",s)+path("M56 107L66 119 61 123 52 113Z",pink);
    case "Jacket": return base+path("M46 90H74L69 126H51Z",white)+pair(path("M24 96L41 85 59 124 32 108 41 104Z",s));
    case "Bow tie": return base+path("M34 92L60 101 86 92V114L60 105 34 114Z",s)+dot(60,103,6,b,3);
    case "Poncho": return base+path("M42 84H78L113 120H7Z",s)+path("M29 100L60 116 91 100 82 95 60 106 38 95Z",a,2);
    case "Turtleneck": return base+path("M32 84H88V106Q60 112 32 106Z",p)+path("M40 93V102M49 94V103M60 95V104M71 94V103M80 93V102");
    case "Sweater": return base+path("M30 103L44 113 60 103 76 113 90 103 93 110 76 122 60 112 44 122 27 110Z",b,0);
    case "Kimono": return base+path("M36 86L80 116 75 125 23 93Z",p)+path("M81 86L38 119 46 126 96 94Z",b);
    case "Tunic": return base+path("M29 94L37 88 60 104 83 88 91 94 60 116Z",s)+path("M54 106L60 100 66 106 60 113Z",gold,2);
    case "Space suit": return base+path("M23 83H97L90 100H30Z",a)+path("M39 107H81V122H39Z",white)+dot(49,115,3,pink)+dot(59,115,3,p);
    default: return base+path("M61 101L85 125H64L48 104Z",s)+path("M26 85Q60 95 94 85V100Q60 115 26 100Z",s)+path("M36 97Q46 101 61 101","none",2);
  }
}

function headwear(key,[p,s,a,b,d]) {
  switch (key) {
    case "Wizard": return path("M33 39L53 9Q59 1 80 12L68 16 87 40Z",d)+
      path("M39 30L79 28 84 36H35Z",s,2)+oval(60,39,39,6,d,3)+star(56,21,7,gold);
    case "Miner": return path("M30 39Q34 14 60 13T90 39Z",gold)+path("M54 13H66V31H54Z",s,2)+
      path("M25 36H95V44H25Z",gold)+dot(60,33,11,d,3)+dot(60,33,7,white);
    case "Crown": return path("M39 39L34 15 49 25 60 9 71 25 86 15 81 39Z",gold)+
      path("M60 23L66 29 60 35 54 29Z",s,2)+pair(dot(34,15,3,white,2));
    case "Beret": return path("M57 21L59 13 66 14 63 22Z",d)+path("M35 38C3 39 48 6 77 19Q104 34 78 36Z",s)+
      path("M36 33L81 29 82 37 37 41Z",d)+dot(44,28,3,a);
    case "Sailor": return path("M38 33Q18 17 33 16Q60 25 87 16Q102 17 82 33Z",white)+
      path("M37 29Q60 34 83 29V40H37Z",d)+star(60,34,6,gold);
    case "Sprout": return path("M60 35L59 19")+path("M60 28Q38 31 37 10Q59 10 60 28ZM60 22Q64 3 83 9Q80 28 60 22Z","#80d990");
    case "Beanie": return path("M29 39Q34 12 60 12T91 39Z",s)+dot(60,12,8,a,3)+
      path("M28 31Q60 26 92 31L93 43Q60 38 27 43Z",d)+path("M64 30H78V42H64Z",b,2);
    case "Top hat": return path("M41 40L35 10Q60 4 85 10L79 40Z",dark)+path("M40 25H80V35H40Z",s,2)+oval(60,39,33,5,ink);
    case "Sun hat": return path("M34 39Q34 14 60 14T86 39Z",gold)+path("M35 29H85L88 38H32Z",s,2)+oval(60,40,45,7,"#ffe59c",3);
    case "Goggles": return path("M29 32H91V40H29Z",d)+pair(dot(46,35,13,gold,3)+dot(46,35,8,s,2)+dot(43,32,3,white));
    case "Bow": return move("rotate(19 77 29)",path("M76 28Q51 1 56 36Q57 46 76 33Q99 53 98 23Q97 10 76 28Z",s)+dot(76,30,7,a,3));
    case "Pilot": return path("M25 49Q20 18 60 17T95 49L80 39H40Z",d)+pair(oval(25,55,7,13,s,3))+
      path("M47 26H73L68 32 60 35 52 32Z",gold,1.5);
    case "Flower": return Array.from({length:6},(_,n)=>move("rotate("+n*60+" 79 30)",oval(79,19,6,9,b,2))).join("")+dot(79,30,8,gold,2);
    case "Ball cap": return path("M30 38Q33 13 61 13T90 40Z",p)+path("M44 39Q107 28 103 46L83 47Z",s)+star(57,26,8,white);
    case "Chef": return path("M38 33C8 26 36 3 47 14Q60-1 73 14C92 3 106 31 82 34V42H38Z",white)+path("M39 32H81M52 24V31M68 24V31", "none",2);
    default: return "";
  }
}

function prop(key,[p,s,a,b,d]) {
  switch (key) {
    case "Star wand": return path("M30 112L15 79","none",5)+path("M16 62L21 73 33 74 24 82 27 94 16 87 6 94 8 82 0 74 12 73Z",gold);
    case "Tea": return oval(34,100,9,7,white,3)+path("M8 91H36Q36 115 22 115T8 91Z",s)+oval(22,91,14,4,"#985c44",2)+path("M21 84Q14 79 21 74", "none",2);
    case "Satchel": return path("M84 91L36 125H15L75 87Z","#c67844")+path("M7 96H47V122H7Z","#955339")+
      path("M5 95H49L47 106 27 111 7 106Z","#e4a566")+dot(27,108,4,gold,2);
    case "Field book": return move("rotate(-16 28 105)",path("M10 85H42V124H10Z",s)+path("M17 86V122")+path("M23 94H36V101H23Z",white,2));
    case "Lantern": return oval(21,84,7,9,"none",3)+path("M8 90H34L31 111H11Z",gold)+
      path("M6 91L13 83H29L36 91ZM10 110H32L36 117H6Z",d)+star(21,101,9,white);
    case "Paintbrush": return path("M23 92L34 119 27 122 15 95Z",gold)+path("M14 93Q0 84 16 66Q15 74 23 80Q30 86 22 91Z",s)+path("M10 90L25 85 28 94 14 99Z",white);
    case "Leaf": return path("M29 104Q5 105 7 68Q39 78 29 104Z","#85dd8f")+path("M39 120L16 84");
    case "Camera": return path("M34 99L50 89H70L86 99V122H34Z",dark)+dot(60,108,13,a,3)+dot(60,108,8,d,2)+dot(57,105,3,white)+dot(78,101,3,pink);
    case "Compass": return dot(24,100,17,gold,3)+dot(24,100,13,white,2)+path("M31 89L28 103 17 111 20 97Z",pink,2)+dot(24,100,2,d);
    case "Telescope": return move("rotate(-28 25 103)",path("M18 87H32V125H18Z",d)+path("M14 76H36V104H14Z",gold)+path("M11 74H39V83H11Z",s));
    case "Crystal": return path("M22 76L37 95 22 118 7 95Z",s)+path("M22 76L28 95 22 118 16 95Z",a,2)+path("M7 95H37","none",2);
    default: return "";
  }
}

// Painted in a 120-unit square. The common eye line and costume anchors
// leave the animal-specific silhouettes readable even on a 30px badge.
function animal(base,pose,[p,s,a,b,d]) {
  const honey="#eda663", cocoa="#a46142", mist="#a4bbcb", milk="#ffdfad", leaf="#8ad694";
  const mask=pair(oval(43,61,13,14,dark));
  const cheek=pair(oval(37,71,6,3,"#fc9c8d"));
  const round=(size,c,inner)=>pair(dot(33,36,size,c,3.5)+dot(33,36,size*.63,inner));
  const ears=(c,inner=pink)=>pair(path("M24 56Q16 42 22 16Q38 20 49 37Z",c,3.5)+
    path("M28 47L26 26Q36 29 40 38Z",inner,0));
  const tufts=pair(path("M35 60L19 64 25 70 17 72Q33 86 53 84L47 69Z",white,0));
  const chin=path("M28 68Q42 62 60 78Q78 62 92 68Q88 89 60 91Q32 89 28 68Z",white,0);
  const whisker=pair(path("M39 73L18 69M41 77L20 82","none",2));
  const snout=(c=white)=>oval(60,76,17,12,c)+path("M52 69Q60 66 68 69Q67 73 60 76Q53 73 52 69Z",ink,0)+
    path("M60 75Q56 83 51 78M60 75Q64 83 69 78","none",2.4);
  const beak=(c=gold)=>path("M50 70Q60 60 70 70L60 83Z",c,2.5);
  const smile=path("M52 76Q60 84 68 76","none",2.5);
  const fangs=path("M47 74L52 84 56 76M64 76L68 84 73 74",white,2);
  const hair=path("M43 37Q36 20 57 27L63 20Q80 24 71 40Z",p);
  const flippers=c=>pair(path("M28 56Q10 57 11 79Q23 71 36 71Z",c));
  const fin=c=>path("M39 38Q39 19 64 16L60 36Z",c);
  const feathers=pair(path("M25 52Q17 55 30 62L24 67 36 71 39 62Z",p,0));
  const stripes=pair(path("M25 59L37 63 25 65ZM28 71L41 70 33 77ZM39 35L49 50 49 32Z",ink,0))+
    path("M55 31L60 48 65 31Z",ink,0);
  const cheekspots=pair(dot(32,70,2.5,white)+dot(37,74,2,white));
  let back="", coatColor=p, marks="", mouth=snout(), bright=false, outline="";
  switch (base) {
    case "Otter":
      back=round(10,cocoa,milk); coatColor="#be7548";
      marks=oval(60,75,28,15,milk)+pair(oval(40,51,6,3,milk)); mouth=snout(milk)+whisker; break;
    case "Dolphin":
      coatColor="#76cfef"; back=flippers(coatColor)+fin(coatColor);
      marks=chin+path("M37 48Q40 39 50 40","none",2);
      mouth=path("M43 73Q43 66 64 68L83 67Q100 74 79 81L63 83Q53 82 50 79",white,2.5)+
        path("M47 75Q54 81 80 74","none",2); break;
    case "Parakeet":
      back=hair; coatColor=leaf;
      marks=path("M60 32C23 31 20 66 46 78L60 87 74 78C100 66 97 31 60 32Z","#ffe97c",0)+
        pair(oval(36,71,5,4,"#52acc8")+dot(41,78,2,dark)+dot(45,81,2,dark)) + feathers;
      mouth=path("M51 71Q60 59 69 70L65 77 61 84Q57 75 51 71Z","#ee8645",2.5)+dot(60,66,4,"#67aef6"); break;
    case "Fox":
      coatColor="#ec7643"; back=ears(ink,white); marks=tufts+chin+pair(oval(44,50,5,3,white)); break;
    case "Cat":
      back=ears(p,a); marks=stripes+cheek; mouth=snout()+whisker; break;
    case "Rabbit":
      coatColor=white; back=pair(oval(37,29,11,24,white,3.5)+oval(37,27,5,16,pink));
      marks=cheek; mouth=path("M54 70Q60 67 66 70L60 75Z",pink,1.5)+
        path("M60 75Q56 83 51 78M60 75Q64 83 69 78","none",2.5); break;
    case "Panda":
      back=round(15,ink,dark); coatColor=white; marks=mask+cheek; bright=true; break;
    case "Koala":
      back=pair(dot(25,45,21,mist,4)+dot(25,45,14,white)); coatColor=mist;
      marks=pair(oval(42,50,6,3,white)); mouth=oval(60,68,9,13,ink)+oval(57,62,3,4,dark); break;
    case "Bear":
      coatColor=cocoa; back=round(14,cocoa,honey); marks=pair(oval(43,61,10,11,milk)); mouth=snout(milk); break;
    case "Raccoon":
      coatColor=mist; back=ears(dark,white);
      marks=path("M25 54Q39 49 60 57Q81 49 95 54L88 73 75 77 60 70 45 77 32 73Z",dark,0)+chin;
      bright=true; break;
    case "Tiger":
      coatColor="#ffa64b"; back=round(12,ink,white); marks=stripes+chin; mouth=snout()+whisker; break;
    case "Lion":
      back=Array.from({length:10},(_,n)=>move("rotate("+n*36+" 60 61)",dot(60,31,17,cocoa,3))).join("");
      coatColor=gold; marks=cheek; mouth=snout(milk); break;
    case "Dog":
      coatColor=milk; marks=oval(43,56,14,19,honey)+pair(path("M32 39Q18 23 11 53T25 70Z",cocoa))+
        oval(60,81,6,8,pink,2); mouth=snout(); break;
    case "Mouse":
      back=round(22,mist,pink); coatColor=mist; marks=cheek;
      mouth=dot(60,72,6,pink,2)+path("M52 80H68L66 87H54ZM60 80V87",white,2)+whisker; break;
    case "Deer":
      back=pair(path("M35 46L22 25 21 11M23 26L12 19M27 32L34 19","none",5)+
        path("M34 52Q16 56 10 36Q26 31 34 52Z",cocoa)); coatColor=honey;
      marks=cheekspots+pair(dot(42,45,3,milk)); mouth=snout(milk); break;
    case "Wolf":
      back=ears(dark,mist); coatColor="#8297b0"; marks=tufts+chin+
        path("M34 38L47 53 60 64 73 53 86 38Q60 19 34 38Z",dark,0); break;
    case "Bat":
      back=pair(path("M29 55Q11 39 2 58Q14 54 10 70Q18 65 25 80Z",d))+
        pair(path("M27 50L17 12 46 35Z",dark)+path("M30 44L25 25 40 38Z",s,0));
      coatColor=dark; marks=cheek; mouth=fangs+smile; bright=true; break;
    case "Red panda":
      back=ears(white,dark); coatColor="#c9623c"; marks=pair(path("M24 62L40 51 32 66 43 81 28 75Z",white,0)+
        oval(47,49,5,3,white)+oval(43,61,9,8,cocoa)); bright=true; break;
    case "Cow":
      back=pair(path("M28 51Q6 50 9 32L29 35Q19 25 31 14Q34 29 47 31Z",white));
      coatColor=white; marks=oval(42,54,15,19,dark); bright=true;
      mouth=oval(60,78,22,11,"#ffa7a6",2)+pair(dot(52,76,3,cocoa)); break;
    case "Sheep":
      back=pair(oval(26,56,18,10,dark,3));
      coatColor="#86675f"; marks=Array.from({length:8},(_,n)=>move("rotate("+(n*23-80)+" 60 60)",dot(60,28,13,white,2))).join("");
      mouth=snout(milk); bright=true; break;
    case "Pig":
      back=pair(path("M27 53L14 27Q39 21 45 39Z","#fa9097")); coatColor="#ffb5b9"; marks=cheek;
      mouth=oval(60,74,16,11,"#fa8692",2.5)+pair(oval(54,74,2.5,4,cocoa)); break;
    case "Frog":
      coatColor=leaf; marks=pair(dot(42,53,16,leaf,2.5)+dot(42,55,12,white))+cheek;
      mouth=path("M42 73Q60 87 78 73","none",3); break;
    case "Dragon":
      back=pair(path("M26 50L9 39 14 58 6 67 28 79Z",s)+path("M34 42L22 13Q37 13 49 33Z",milk));
      marks=cheekspots; mouth=fangs+oval(60,72,19,8,a)+pair(dot(54,72,2,ink))+smile; break;
    case "Axolotl":
      back=pair(path("M32 67Q-1 88 11 65L20 59Q-7 57 8 43L22 49Q1 21 19 25L34 43Z","#fb7899"));
      coatColor="#ffccd3"; marks=cheek; mouth=smile; break;
    case "Turtle":
      back=oval(60,72,49,38,d,3); coatColor=leaf; marks=pair(path("M29 52L38 45 35 39 29 44Z",d,0))+
        oval(60,76,24,12,"#ceed9e"); mouth=smile+pair(dot(55,68,2,ink)); break;
    case "Seal":
      coatColor="#d8e4eb"; back=flippers(mist); marks=pair(dot(38,46,3,mist)+dot(28,64,2,mist));
      mouth=snout()+whisker; break;
    case "Shark":
      coatColor=mist; back=flippers(mist)+path("M43 37L55 7 75 37Z",mist);
      marks=chin+pair(path("M29 58L31 67M33 59L35 68","none",2));
      mouth=path("M41 72Q60 78 79 72Q60 97 41 72Z",white,2.5)+path("M50 74L55 81 61 75 67 81 71 74","none",1.7); break;
    case "Narwhal":
      coatColor="#9fdbea"; back=flippers(p); marks=chin+cheekspots+path("M46 39L13 12 34 48Z",milk)+
        path("M25 23L23 28M33 29L29 37M40 36L35 43","none",2); mouth=smile; break;
    case "Owl":
      back=pair(path("M29 53L19 21 51 35Z",cocoa)); coatColor=cocoa;
      marks=pair(dot(43,59,18,milk,2)+dot(43,59,13,white)); mouth=beak(); break;
    case "Penguin":
      coatColor=dark; marks=pair(oval(46,65,15,21,white))+oval(60,77,21,13,white)+cheek; mouth=beak(); break;
    case "Duck":
      coatColor=gold; back=hair; marks=cheek;
      mouth=path("M41 73Q47 72 55 68H65Q73 72 79 73Q82 85 60 85T41 73Z","#f68b43",2.5)+path("M46 76H74","none",2); break;
    case "Puffin":
      coatColor=ink; marks=pair(oval(44,64,16,19,white)+path("M38 54L44 47 49 54Z",pink,0));
      mouth=path("M50 66Q72 56 79 79L56 83Z","#ff8159",2.5)+path("M58 65L63 81 71 80 66 65Z",gold,2); break;
    case "Bee":
      back=pair(path("M43 38L29 21")+dot(29,21,6,ink)+oval(23,70,17,20,white,3));
      coatColor=gold; marks=pair(path("M24 54L35 44 35 72 28 75Z",dark,0))+cheek; mouth=smile; break;
    case "Moth":
      back=pair(path("M36 47Q17 11 5 39T18 68Q7 90 29 90L37 71Z",s)+dot(18,49,8,b,2)+
        path("M44 37Q25 7 29 21Q32 29 27 29")); coatColor=a; marks=mask; bright=true; mouth=smile; break;
    case "Octopus":
      coatColor="#ff9486"; back=pair(path("M42 67Q3 68 23 91Q33 103 32 84L47 94Q57 95 54 75Z",coatColor)+dot(30,77,4,white));
      marks=cheekspots; mouth=dot(60,75,9,pink,2.5)+dot(60,75,4,ink); break;
    case "Robot":
      back=pair(path("M32 48H17V73H32Z",s)); coatColor=a;
      outline=path("M37 30H83Q96 30 96 44V76Q96 90 83 90H37Q24 90 24 76V44Q24 30 37 30Z",a,4);
      marks=path("M40 46H80Q90 46 90 58T80 70H40Q30 70 30 58T40 46Z",ink,0);
      bright=true; mouth=path("M50 78H70M55 76V80M60 76V80M65 76V80"); break;
  }
  const right=(pose==="Wink"||pose==="Shy");
  const eye=(closed)=>{
    if (closed || pose==="Dreaming" || pose==="Delighted") return path(pose==="Dreaming"?"M37 59Q43 66 49 59":"M37 61Q43 52 49 61","none",4)
      .replace("<path ",'<path stroke="'+(bright?white:ink)+'" ');
    const lift=pose==="Surprised"?1:0;
    return (bright?oval(43,59,8,10,white):"")+oval(43,59,5+lift,7+lift,ink)+dot(41,56,2,white);
  };
  const eyes=eye(false)+move("translate(120 0) scale(-1 1)",eye(right));
  return back+(outline||oval(60,61,36,31,coatColor,4))+marks+eyes+mouth;
}

function trim({frame,crest},[p,s,a,b,d]) {
  if (typeof frame !== "string" || !frame) return "";
  const spokes = {
    Halo: path("M-8 4H8L6 7H-6Z",gold,1),
    Pearls: dot(0,5,3,a,1),
    "Sun rays": path("M-4 2L0 10L4 2Z",gold,1),
    Mosaic: path("M-6 5L0 1L6 5L0 9Z",s,1),
    Orbit: star(0,6,6,white),
    Laurel: path("M-6 3Q4 0 6 8Q-2 10-6 3Z",b,1),
  };
  if (!Object.hasOwn(spokes, frame)) return "";
  const spoke = spokes[frame];
  const badges = {
    Star: star(0,0,10,gold),
    Moon: path("M3 -7A7 7 0 1 0 7 3Q-3 4 3 -7Z",white,0),
    Heart: path("M0 7Q-12 -2-6 -6Q-3 -8 0 -4Q3 -8 6 -6Q12 -2 0 7Z",pink,0),
    Leaf: path("M-6 6Q-8 -7 7 -7Q8 7-6 6Z",b,0)+path("M-6 6L2 -2","none",1),
    Gem: path("M-8 -2L-4 -6H4L8 -2L0 7Z",a,0)+path("M-7 -2H7","none",1),
    Bolt: path("M0 -8L-6 1H0L-2 8L7 -2H2L5 -8Z",gold,0),
    Anchor: dot(0,-5,2,white)+path("M0 -3V6M-6 1Q0 11 6 1M-4 -1H4","none",2).replace("<path ",'<path stroke="'+white+'" '),
    Flower: dot(4,0,4,pink)+dot(-4,0,4,pink)+dot(0,-4,4,pink)+dot(0,4,4,pink)+dot(0,0,3,gold),
  };
  const badge = typeof crest === "string" && Object.hasOwn(badges, crest) ? badges[crest] : "";
  return '<g class="id-portrait-trim">'+
    Array.from({length:24},(_,i)=>move("rotate("+i*15+" 60 60) translate(60 0)",spoke)).join("")+
    move("translate(31 96)",dot(0,0,12,p,2)+dot(0,0,10,d)+badge)+'</g>';
}

export function portraitSVG(id,traits=portraitFor(id),hue,mode) {
  const t=traits && typeof traits==="object" ? traits : portraitFor(id);
  const colors=portraitColors(id,t,hue,mode);
  const {base,hat,outfit,gear,pose,effect,background}=t;
  const tilt=[0,11,-6,-3,5,0,-11,7][catalog.pose.indexOf(pose)] || 0;
  const lift=pose==="Surprised"?-4:pose==="Proud"?-2:pose==="Shy"?3:0;
  const face=animal(base,pose,colors)+headwear(hat,colors);
  return '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 120 120" aria-hidden="true" '+
    'stroke="'+ink+'" stroke-linecap="round" stroke-linejoin="round">'+
    scenery(background,colors)+coat(outfit,colors)+
    move("translate(0 "+lift+") rotate("+tilt+" 60 68)",face)+
    '<g class="id-portrait-effect">'+effects(effect,colors)+'</g>'+prop(gear,colors)+trim(t,colors)+'</svg>';
}

// Back-of-head silhouettes matching every edition-2/3 species and hat.
// No eyes, pupils, cheeks, snout, beak, mouth, or front visor appear from behind.
function animalBack(base,[p,s,a,b,d]) {
  const honey="#eda663", cocoa="#a46142", mist="#a4bbcb", milk="#ffdfad", leaf="#8ad694";
  const round=(size,c)=>pair(dot(33,36,size,c,3.5));
  const ears=c=>pair(path("M24 56Q16 42 22 16Q38 20 49 37Z",c,3.5));
  const hair=move("translate(120 0) scale(-1 1)",path("M43 37Q36 20 57 27L63 20Q80 24 71 40Z",p));
  const flippers=c=>pair(path("M28 56Q10 57 11 79Q23 71 36 71Z",c));
  const fin=c=>move("translate(120 0) scale(-1 1)",path("M39 38Q39 19 64 16L60 36Z",c));
  const feathers=pair(path("M25 52Q17 55 30 62L24 67 36 71 39 62Z",p,0));
  const crownStripes=pair(path("M26 57L38 61 27 65ZM39 35L49 50 49 32Z",ink,0))+path("M55 31L60 48 65 31Z",ink,0);
  const nape=path("M46 84Q60 88 74 84","none",2);
  let back="", coatColor=p, marks=nape, outline="";
  switch (base) {
    case "Otter": back=round(10,cocoa); coatColor="#be7548"; break;
    case "Dolphin": coatColor="#76cfef"; back=flippers(coatColor)+fin(coatColor); break;
    case "Parakeet": back=hair; coatColor=leaf; marks=feathers+path("M46 44Q60 38 74 44","none",2)+nape; break;
    case "Fox": coatColor="#ec7643"; back=ears(ink); marks=pair(path("M30 68L18 71 29 77",white,0))+nape; break;
    case "Cat": back=ears(p); marks=crownStripes+nape; break;
    case "Rabbit": coatColor=white; back=pair(oval(37,29,11,24,white,3.5)); break;
    case "Panda": back=round(15,ink); coatColor=white; marks=path("M25 60Q60 72 95 60Q90 86 60 90Q30 86 25 60Z",ink,0)+nape; break;
    case "Koala": back=pair(dot(25,45,21,mist,4)); coatColor=mist; break;
    case "Bear": coatColor=cocoa; back=round(14,cocoa); break;
    case "Raccoon": coatColor=mist; back=ears(dark); marks=path("M28 52Q60 46 92 52L90 66Q60 60 30 66Z",dark,0)+nape; break;
    case "Tiger": coatColor="#ffa64b"; back=round(12,ink); marks=crownStripes+nape; break;
    case "Lion":
      back=Array.from({length:10},(_,n)=>move("rotate("+n*36+" 60 61)",dot(60,31,17,cocoa,3))).join("");
      coatColor=cocoa; marks=path("M42 46Q60 34 78 46M36 62Q60 52 84 62","none",2); break;
    case "Dog":
      coatColor=milk; back=pair(path("M32 39Q18 23 11 53T25 70Z",cocoa));
      marks=oval(77,56,14,19,honey)+nape; break;
    case "Mouse": back=round(22,mist); coatColor=mist; break;
    case "Deer":
      back=pair(path("M35 46L22 25 21 11M23 26L12 19M27 32L34 19","none",5)+
        path("M34 52Q16 56 10 36Q26 31 34 52Z",cocoa));
      coatColor=honey; marks=pair(dot(42,46,3,milk))+nape; break;
    case "Wolf": back=ears(dark); coatColor="#8297b0"; marks=path("M32 38Q60 22 88 38L84 64Q60 54 36 64Z",dark,0)+nape; break;
    case "Bat":
      back=pair(path("M29 55Q11 39 2 58Q14 54 10 70Q18 65 25 80Z",d))+pair(path("M27 50L17 12 46 35Z",dark));
      coatColor=dark; break;
    case "Red panda": back=ears(white); coatColor="#c9623c"; marks=path("M34 42Q60 32 86 42L82 54Q60 48 38 54Z","#a34b2a",0)+nape; break;
    case "Cow":
      back=pair(path("M28 51Q6 50 9 32L29 35Q19 25 31 14Q34 29 47 31Z",white));
      coatColor=white; marks=oval(76,55,15,18,dark)+nape; break;
    case "Sheep":
      back=pair(oval(26,56,18,10,dark,3));
      coatColor=white;
      marks=Array.from({length:8},(_,n)=>move("rotate("+(n*45)+" 60 58)",dot(60,34,15,white,2))).join("")+nape; break;
    case "Pig": back=pair(path("M27 53L14 27Q39 21 45 39Z","#fa9097")); coatColor="#ffb5b9"; break;
    case "Frog": coatColor=leaf; marks=pair(dot(42,50,14,leaf,2.5))+nape; break;
    case "Dragon":
      back=pair(path("M26 50L9 39 14 58 6 67 28 79Z",s)+path("M34 42L22 13Q37 13 49 33Z",milk));
      marks=path("M60 30L54 44 66 44ZM60 47L53 61 67 61ZM60 64L55 77 65 77Z",s,2)+nape; break;
    case "Axolotl":
      back=pair(path("M32 67Q-1 88 11 65L20 59Q-7 57 8 43L22 49Q1 21 19 25L34 43Z","#fb7899"));
      coatColor="#ffccd3"; break;
    case "Turtle":
      back=oval(60,72,49,38,d,3); coatColor=leaf;
      marks=oval(60,72,49,38,d,3)+path("M38 66L60 52 82 66 76 88 44 88Z",leaf,2); break;
    case "Seal": coatColor="#d8e4eb"; back=flippers(mist); marks=pair(dot(44,48,3,mist))+nape; break;
    case "Shark":
      coatColor=mist; back=flippers(mist)+move("translate(120 0) scale(-1 1)",path("M43 37L55 7 75 37Z",mist));
      marks=pair(path("M30 58L32 67M34 59L36 68","none",2))+nape; break;
    case "Narwhal":
      coatColor="#9fdbea";
      back=flippers(p)+move("translate(120 0) scale(-1 1)",path("M46 39L13 12 34 48Z",milk)+path("M25 23L23 28M33 29L29 37","none",2));
      marks=nape; break;
    case "Owl": back=pair(path("M29 53L19 21 51 35Z",cocoa)); coatColor=cocoa; marks=pair(path("M42 56Q48 64 54 56","none",2))+nape; break;
    case "Penguin": coatColor=dark; marks=nape; break;
    case "Duck": coatColor=gold; back=hair; break;
    case "Puffin": coatColor=ink; marks=nape; break;
    case "Bee":
      back=pair(path("M43 38L29 21")+dot(29,21,6,ink)+oval(23,70,17,20,white,3));
      coatColor=gold; marks=path("M26 56Q60 48 94 56V66Q60 58 26 66ZM30 74Q60 68 90 74V82Q60 76 30 82Z",dark,0)+nape; break;
    case "Moth":
      back=pair(path("M36 47Q17 11 5 39T18 68Q7 90 29 90L37 71Z",s)+dot(18,49,8,b,2)+
        path("M44 37Q25 7 29 21Q32 29 27 29"));
      coatColor=a; marks=nape; break;
    case "Octopus":
      coatColor="#ff9486"; back=pair(path("M42 67Q3 68 23 91Q33 103 32 84L47 94Q57 95 54 75Z",coatColor)+dot(30,77,4,white));
      marks=pair(dot(42,46,2.5,white))+nape; break;
    case "Robot":
      back=pair(path("M32 48H17V73H32Z",s)); coatColor=a;
      outline=path("M37 30H83Q96 30 96 44V76Q96 90 83 90H37Q24 90 24 76V44Q24 30 37 30Z",a,4);
      marks=path("M38 44H82V76H38Z",s,2)+path("M60 44V76M44 54H76M44 64H76","none",2); break;
  }
  return back+(outline||oval(60,61,36,31,coatColor,4))+marks;
}

function headwearBack(key,[p,s,a,b,d]) {
  switch (key) {
    case "Wizard": return move("translate(120 0) scale(-1 1)",
      path("M33 39L53 9Q59 1 80 12L68 16 87 40Z",d)+
      path("M39 30L79 28 84 36H35Z",s,2)+oval(60,39,39,6,d,3));
    case "Miner": return path("M30 39Q34 14 60 13T90 39Z",gold)+path("M54 13H66V37H54Z",s,2)+
      path("M25 36H95V44H25Z",gold);
    case "Crown": return path("M39 39L34 15 49 25 60 9 71 25 86 15 81 39Z",gold)+pair(dot(34,15,3,white,2));
    case "Beret": return move("translate(120 0) scale(-1 1)",path("M57 21L59 13 66 14 63 22Z",d)+path("M35 38C3 39 48 6 77 19Q104 34 78 36Z",s)+
      path("M36 33L81 29 82 37 37 41Z",d));
    case "Sailor": return path("M38 33Q18 17 33 16Q60 25 87 16Q102 17 82 33Z",white)+
      path("M37 29Q60 34 83 29V40H37Z",d)+path("M54 40L50 58 55 54 58 58V40ZM66 40L70 58 65 54 62 58V40Z",d,1.5);
    case "Sprout": return path("M60 35L61 19")+path("M60 28Q82 31 83 10Q61 10 60 28ZM60 22Q56 3 37 9Q40 28 60 22Z","#80d990");
    case "Beanie": return path("M29 39Q34 12 60 12T91 39Z",s)+dot(60,12,8,a,3)+
      path("M28 31Q60 26 92 31L93 43Q60 38 27 43Z",d);
    case "Top hat": return path("M41 40L35 10Q60 4 85 10L79 40Z",dark)+path("M40 25H80V35H40Z",s,2)+oval(60,39,33,5,ink);
    case "Sun hat": return path("M34 39Q34 14 60 14T86 39Z",gold)+path("M35 29H85L88 38H32Z",s,2)+oval(60,40,45,7,"#ffe59c",3);
    case "Goggles": return path("M29 32H91V40H29Z",d)+path("M54 31H66V41H54Z",gold,2);
    case "Bow": return move("translate(120 0) scale(-1 1)",move("rotate(19 77 29)",path("M76 28Q51 1 56 36Q57 46 76 33Q99 53 98 23Q97 10 76 28Z",s)+dot(76,30,7,a,3)));
    case "Pilot": return path("M25 49Q20 18 60 17T95 49L80 42H40Z",d)+pair(oval(25,55,7,13,s,3));
    case "Flower": return move("translate(120 0) scale(-1 1)",Array.from({length:6},(_,n)=>move("rotate("+n*60+" 79 30)",oval(79,19,6,9,b,2))).join("")+dot(79,30,8,gold,2));
    case "Ball cap": return path("M30 38Q33 13 61 13T90 40Z",p)+path("M46 39A14 10 0 0 1 74 39Z",d,2)+path("M49 36H71",s,2.5)+dot(60,14,3,s,1.5);
    case "Chef": return path("M38 33C8 26 36 3 47 14Q60-1 73 14C92 3 106 31 82 34V42H38Z",white)+path("M39 32H81M52 24V31M68 24V31","none",2);
    default: return "";
  }
}

export function portraitBackSVG(id,traits=portraitFor(id),hue,mode) {
  const t=traits && typeof traits==="object" ? traits : portraitFor(id);
  const colors=portraitColors(id,t,hue,mode);
  const {base,hat}=t;
  const face=animalBack(base,colors)+headwearBack(hat,colors);
  return '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 120 120" aria-hidden="true" '+
    'stroke="'+ink+'" stroke-linecap="round" stroke-linejoin="round">'+
    move("translate(0 0)",face)+'<g class="id-portrait-effect"></g></svg>';
}

// Only the fixed shapes and computed numbers above reach the SVG parser.
// Keep the immutable ID, free text and any uploaded picture out of the markup.
const cache = new Map();
export function drawPortrait(node,id,traits=portraitFor(id),hue,mode) {
  const key = JSON.stringify([id,encodePortrait(traits),hue,mode]);
  let tile=cache.get(key);
  if (!tile) {
    const svg=portraitSVG(id,traits,hue,mode);
    tile=new DOMParser().parseFromString(svg,"image/svg+xml").documentElement;
    if (cache.size>=64) cache.delete(cache.keys().next().value);
    cache.set(key,tile);
  }
  node.classList.add("id-avatar");
  node.setAttribute("aria-hidden","true");
  node.replaceChildren(tile.cloneNode(true));
}
