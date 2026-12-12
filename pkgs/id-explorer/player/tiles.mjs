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
const sprites = {
  ferry: [".....i....","....igi...","....igi...",".i..iii...","...wwww...","..wibbw...","..wwwwww..","rrrrrrrrrr",".rrrrrrrr.","..iiiiii.."],
  tug: ["....ww....","...wwww...","..wppppw..",".wppppppw.",".wpwwwwpw.",".wpibbipw.",".wpwwwwpw.",".wppiippw.",".rppggppr.","..iiiiii.."],
  cart: ["..wwwwww..","iiippppiii","iipwwwwpii","iipbbbbpii","..pbiibp..","..pppppp..","iipggggpii","iippppppii","iirpppprii","..iiiiii.."],
  pilot: ["...wwww...","..wppppw..",".wppppppw.","pwwwwwwwwp",".wibbiibw.",".wiwiiwiw.","..gggggg..",".ippppppi.",".wpwggwpw.","..ii..ii.."],
  shuttle: ["....ww....","....ww....","...wppw...","...wbbw...","..wpiipw..",".wwppppww.","rwwppppwwr","riiwwwwiir","...r..r...","...g..g..."],
  star: ["....gg....","....wg....","...gwwg...","gggwwwwggg",".ggwwwggg.","..gggggg..","..gggggg..","..gg..gg..",".g......g."],
  bell: ["....gg....","...wwgg...","..gwgggg..","..gwgggg..","..gwgggg..",".gggggggg.",".gggggggg.","wwwwwwwwww","....ii....","....gg...."],
  reef: ["...sss....","..wwsss...","..sspsss..",".sspppsss.","ssppippss.","spppipppss","sppiippips",".ppiippii.","..iiiiii.."],
  gem: ["..wwwwww..",".wppppppw.","wpwwwwwwpw","wppwppwppw",".ppwppwpp.","..ppwwpp..","...pwwp...","....pp...."],
  tower: ["ww..ww..ww","ppwwppwwpp","pppppppppp",".pppiippp.",".pppppppp.",".pwwppwwp.",".pppppppp.",".pppiippp.",".pppiippp.","iiiiiiiiii"],
  crate: ["wwwwwwwwwg","wggggggggg","wiiiiiirig","wgiiiiirig","wigiiiigir","wiigiigiir","wiiiggiiir","wiiiiiiiir","wggggggggr","rrrrrrrrrr"],
};
const palette = {w:ivory,i:ink,b:sky,r:red,g:yellow,s:"#99aac1"};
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
    const {x,y,t} = selection;
    const r = canvas.getBoundingClientRect();
    // object-fit: contain may leave margins when the viewport is short.
    const scale = Math.min(r.width/canvas.width,r.height/canvas.height);
    if (!(scale>0)) return;
    const col = Math.floor(((event.clientX-r.left-r.width/2)/scale+canvas.width/2)/(t==="tanks"?180:24));
    const row = Math.floor(((event.clientY-r.top-r.height/2)/scale+canvas.height/2)/(t==="tanks"?84:24));
    const lo = t==="drift" || t==="mirror" ? 1 : 0;
    const extra = t==="stones" ? 1 : lo;
    const cols = t==="tanks" ? 2 : canvas.width/24;
    const rows = t==="tanks" ? 2 : canvas.height/24;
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
  function sprite(kind,tint=mint) {
    for (const [y,line] of sprites[kind].entries()) {
      for (let x=0;x<line.length;x++) {
        const c=line[x];
        if (c !== ".") box(2+2*x,2+2*y,2,2,c==="p" ? tint : palette[c]);
      }
    }
  }
  function cursor(w=24,h=24) {
    for (const a of [0,1]) for (const b of [0,1]) {
      box(a*(w-8),b*(h-2),8,2,ivory);
      box(a*(w-2),b*(h-8),2,8,ivory);
    }
  }
  function water(n) {
    box(0,0,24,24,["#12507b","#125780","#124e77"][n%3]);
    box(3+n%12,4+n%15,6,1,"#2186a7");
    box(8+n%12,3+n%15,3,1,"#2186a7");
  }
  function arrows(c,tint=sky) {
    for(let k=-3;k<=3;k++) box(10+(c===">" ? 1 : -1)*(3-Math.abs(k))*2,11+k*2,5,2,tint);
  }
  function finish() {
    for(let i=0;i<4;i++) for(let j=0;j<4;j++) box(6*i,6*j,6,6,(i+j)%2 ? "#31405b" : "#96b1c0");
  }
  function terrain(theme,c,n) {
    const stone = c==="#";
    if (theme==="orbit" || theme==="peaks" || (theme==="pass" && c===" ")) {
      box(0,0,24,24,theme==="orbit" ? "#10152e" : "#292749");
      if (n%3===0) box(n%19,3+n%16,n%2+1,n%2+1,"#928dda");
    } else if (theme==="river" || theme==="tow" || c==="~" || c==="S") {
      water(n);
    } else if (theme==="mine" || theme==="hold" || theme==="delta") {
      const earth = c===":" || (theme==="delta" && "VO".includes(c));
      box(0,0,24,24,stone ? "#443b56" : earth ? "#754835" : "#191730");
      if (earth) {
        box(n%12,5,8,2,"#946244");
        box(10+n%10,16,5,3,"#55362f");
      }
    } else if (theme==="kart" || theme==="pass") {
      box(0,0,24,24,"#36456b");
      box(0,3,1,10,"#90a8bb");
    } else {
      box(0,0,24,24,"#13223b");
      box(1,1,22,22,"#263954");
      box(2,2,20,1,"#365172");
    }
  }
  function tile(t,c,n,number) {
    terrain(t,c,n);
    if (t==="stones" || t==="glass" || t==="drift") {
      if ("<>".includes(c)) return arrows(c);
      const tint = t==="glass" ? c==="A" ? yellow : sky : side(c);
      if (c!=="." && c!=="-") {
        box(4,3,16,18,tint);
        box(2,6,20,12,tint);
        box(5,3,14,1,ivory);
        box(4,19,16,2,slate);
      }
      const label = number && number!=="." ? c+number : c;
      print(label,12,13,c==="." || c==="-" ? ivory : ink, label.length>1 ? 12 : 16);
      return;
    }
    if (t==="mirror") {
      if (c==="/" || c==="\\") {
        for (let i=0;i<9;i++) box(c==="/" ? 18-i*2 : 2+i*2,2+i*2,4,4,sky);
      } else if (c!=="." ) print(c,12,13,c==="|" ? slate : yellow,20);
      return;
    }
    if (t==="tow" || t==="kart") {
      if (c==="|") {
        box(0,0,24,24,ink);
        for (let i=0;i<2;i++) box(8,12*i,8,9,i ? slate : ivory);
        return;
      }
      if (c==="A" || c==="B") return sprite(t==="tow" ? "tug" : "cart",side(c));
      if (c==="a" || c==="b") {
        box(10,0,4,5,ivory);
        box(3,4,18,18,ink);
        box(5,5,14,15,side(c));
        for(let i=0;i<3;i++) box(6,7+i*4,12,2,slate);
        return;
      }
      if (c==="#") {
        box(2,15,20,6,ink);
        box(7,4,10,13,red);
        box(7,9,10,4,ivory);
        box(9,2,6,2,yellow);
        return;
      }
    }
    if (t==="river" && (c==="=" || c==="P" || c==="H")) {
      box(0,0,24,24,"#593e4b");
      box(1,0,22,22,"#815451");
      box(1,2,22,2,"#ba7961");
      if (c!=="=") {
        box(3,2,18,19,c==="P" ? yellow : mint);
        print(c,12,13,ink);
      }
      return;
    }
    if (t==="peaks" && c!==" " && c!=="@" && c!=="~") {
      box(0,17,24,7,"#8d5864");
      box(0,17,24,2,ivory);
      if (c==="*") sprite("bell");
      else if (c!=="=") print(c,12,10,c==="+" ? mint : "#a0a3bc");
      return;
    }
    if (t==="pass" && c==="|") {
      box(9,0,6,24,red);
      box(9,0,6,12,ivory);
      return;
    }
    if (c==="@" || c==="^") {
      if (c==="^") box(0,0,24,24,sky);
      return sprite(({river:"ferry",orbit:"shuttle",pass:"cart"})[t] || "pilot");
    }
    if (c===" " || c===":") return;
    if (c===".") {
      if (t==="orbit") {
        box(11,9,2,6,sky);
        box(9,11,6,2,ivory);
      }
      return;
    }
    if (c==="~") {
      if (t==="pass") box(0,0,24,24,"#4e2444");
      return print(c,12,13,t==="pass" ? red : sky,21);
    }
    if (c==="#") {
      if (t==="abbey") {
        box(0,0,24,24,ink);
        for(let j=0;j<2;j++) {
          box(1,1+j*12,22,10,slate);
          box(1,1+j*12,22,2,"#8a99ab");
          box(j ? 16 : 6,1+j*12,2,10,ink);
        }
      } else sprite("reef",slate);
      return;
    }
    if (c==="=") {
      if (t==="delta" || t==="abbey") {
        for(let i=0;i<3;i++) {
          box(0,i*8,24,7,"#9b6644");
          box(0,i*8,24,2,"#e7b96b");
        }
      } else finish();
      return;
    }
    if (c===">" || c==="<") return arrows(c,t==="abbey" ? mint : sky);
    if (c==="B") return sprite("bell");
    if (c==="V") return sprite("tower",yellow);
    if (c==="*" && t==="orbit") return sprite("crate");
    if (c==="*" && t==="delta") {
      water(n);
      return sprite("gem",mint);
    }
    if (c==="*") return sprite(t==="abbey" ? "gem" : "star");
    if (c==="O" && (t==="mine" || t==="orbit")) return sprite("reef",red);
    if (t==="hold" && c==="O") return sprite("gem",yellow);
    if (c==="H" || c==="T" || c==="M" || c==="S") {
      box(2,2,20,20,c==="H" ? mint : yellow);
      return print(c,12,13,ink);
    }
    print(c,12,13,"!X+".includes(c) ? (t==="hold" && c==="+" ? mint : red) : yellow,20);
  }

  function tank(line,gauge) {
    box(2,2,176,80,"#263954");
    const open = line[1]==="v";
    box(9,10,20,20,open ? mint : red);
    print(line[1],19,21,ink);
    print(line.slice(4),100,21,ivory,17);
    for(let i=0;i<9;i++) {
      box(10+15*i,40,13,29,ink);
      if(gauge[4+i]==="~") {
        box(10+15*i,42,13,27,"#1985bd");
        box(10+15*i,42,13,5,sky);
      }
    }
    print(gauge[14],159,56);
    if(line[0]==="[") cursor(180,84);
  }

  // Preserve the original rows and their side legends in the DOM.
  return (pre,id,enabled)=>{
    const spec = layouts.get(id);
    if (!spec || !pre || !ctx) return false;
    if (!enabled) return true;
    const [start,height,width,offset,pitch,t] = spec;
    const lines = pre.textContent.split("\n");
    const rows = lines.slice(start,start+height);
    if (rows.length!==height || rows.some(line=>!line)) return false;
    const w = t==="tanks" ? 360 : 24*width+(t==="pass" ? 60 : 0);
    const h = t==="tanks" ? 168 : 24*height;
    if (canvas.width!==w || canvas.height!==h) {
      canvas.width=w;
      canvas.height=h;
    }
    selection = null;
    box(0,0,w,h,ink);
    for (const [y,row] of rows.entries()) {
      if (t==="tanks") {
        if (y%2) continue;
        if (row.length<32 || rows[y+1].length<33) return false;
        for (const col of [0,1]) {
          ctx.save();
          ctx.translate(180*col,42*y);
          if (row[col*18]==="[") selection={x:col,y:y/2,t};
          tank(row.slice(col*18,col*18+14),rows[y+1].slice(col*18));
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
        tile(t,c,17*x+31*y+x*y,number);
        if (selected) {
          cursor();
          selection={x,y,t};
        }
        ctx.restore();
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
