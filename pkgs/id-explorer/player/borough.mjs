// Basalt Borough is a local preview. Only the Roc guest can approve a move,
// spend basalt or update the work queue.
export const boroughPad = {
  keys: [
    ["stair-01","Queue 0–1"], ["stair-12","Queue 1–2"], ["step","Step"],
    ["left","← Left"], ["up","↑ Up"], ["down","↓ Down"], ["right","Right →"],
  ],
  hint: "Reach the deep chamber. Queue stairs with 1 or 2, then press Step or Space to build one per turn. Use arrows or WASD to move. Restart clears the board.",
};

export function boroughCommands(token, records) {
  if (typeof token !== "string") return [];
  if (token.trimStart().startsWith("{")) return [token];
  const key = token === " " ? token : token.trim().toLowerCase();
  const send = event => [JSON.stringify(event)];
  if (["step"," ","enter"].includes(key)) return send({kind:"Step"});
  if (["1","2","stair-01","stair-12"].includes(key)) {
    const stair = key === "1" || key === "stair-01" ? "stair_01" : "stair_12";
    return send({kind:"OrderStair",stair,priority:1,ready:true});
  }
  const {depth=0,slot=0} = records?.worker ?? {};
  const move = (depth,slot) => send({kind:"Move",depth,slot});
  if (["left","arrowleft","a"].includes(key)) return move(depth,0);
  if (["right","arrowright","d"].includes(key)) return move(depth,1);
  if (["up","arrowup","w"].includes(key)) return move(Math.max(0,depth-1),slot);
  if (["down","arrowdown","s"].includes(key)) return move(Math.min(2,depth+1),slot);
  return [];
}

function svg(tag, attrs, label) {
  const node = document.createElementNS("http://www.w3.org/2000/svg",tag);
  for (const [key,value] of Object.entries(attrs)) node.setAttribute(key,value);
  if (label) node.textContent = label;
  return node;
}

export function renderBorough(surface, records) {
  const {worker,clock,basalt_available,stair_01,stair_12} = records;
  const map = svg("svg",{viewBox:"0 0 310 172",width:"100%",role:"img",
    "aria-label":"Worker at depth "+worker.depth+", room "+worker.slot+". Stairs 0–1 "+stair_01+", stairs 1–2 "+stair_12+"."});
  const label = (x,y,text,color="#edf4ff") =>
    svg("text",{x,y,fill:color,"text-anchor":"middle","font-size":14},text);
  for (const [i,status] of [stair_01,stair_12].entries()) {
    const y = i*64+22;
    const color = status === "built" ? "#80f1c6" : status === "queued" ? "#ffcf82" : "#abbbd2";
    for (const x of [64,246]) {
      map.append(svg("line",{x1:x,x2:x,y1:y,y2:y+64,stroke:color,"stroke-width":3,
        "stroke-dasharray":status === "built" ? "none" : "4 4"}));
    }
    map.append(label(155,y+5+32,"Stairs "+status,color));
  }
  for (let depth=0;depth<3;depth++) {
    const y = depth*64+22;
    map.append(svg("line",{x1:122,x2:188,y1:y,y2:y,stroke:"#607790","stroke-width":3}));
    for (let slot=0;slot<2;slot++) {
      const x = slot ? 246 : 64;
      const here = worker.depth === depth && worker.slot === slot;
      const name = depth === 2 && slot === 1 ? "Deep chamber" : "Room "+depth+"."+slot;
      map.append(svg("rect",{x:x-60,y:y-18,width:120,height:36,rx:9,
        fill:here ? "#80f1c6" : "#1b293c",stroke:here ? "#80f1c6" : "#607790"}));
      map.append(label(x,y+5,here ? "● You" : name,here ? "#0b111c" : "#edf4ff"));
    }
  }
  const ledger = document.createElement("p");
  ledger.setAttribute("role","status");
  ledger.textContent = "Turn "+clock+" · "+basalt_available+" basalt left"+
    (worker.depth===2 && worker.slot===1 ? " · Deep chamber reached!" : "");
  surface.prepend(map,ledger);
}
