// Fixed sites keep construction out of the walking lanes. Each plot belongs
// to the whole town, with its founder choosing the design and pennant.
export const lotsites = [
  ["plot1", "Lantern Row", 14,18],
  ["plot2", "East Meadow", 23,21],
  ["plot3", "Willow Bank", 24,27],
  ["plot4", "Apple Rise", 6,17],
  ["plot5", "Pear Hollow", 5,28],
  ["plot6", "Quarry Lane", 21,16],
];
const titles = Object.fromEntries(lotsites.map(([id,name]) => [id,name]));
const supplies = {
  wood:["Timber", "wood1"], stone:["Slate", "stone1"], herb:["Mint", "herb1"], tea:["Tea"],
};
const buildings = {
  mill:    {name:"Sawmill",    kind:"workshop", trim:"amber",  input:"stone", output:"wood",  yield:2},
  kitchen: {name:"Tea house",  kind:"inn",      trim:"coral",  input:"herb",  output:"tea",   yield:1},
  grove:   {name:"Mint grove", kind:"garden",   trim:"jade",   input:"wood",  output:"herb",  yield:2},
  yard:    {name:"Slate yard", kind:"market",   trim:"violet", input:"wood",  output:"stone", yield:1},
};
const colors = {jade:"Jade",coral:"Coral",violet:"Violet",amber:"Amber"};
const costs = [{wood:2,stone:1}, {wood:2,stone:2,herb:1}];
const size = costs.map(cost => Object.values(cost).reduce((a,b)=>a+b,0));
const total = size[0]+size[1];
const own = (obj,key) => typeof key === "string" && Object.hasOwn(obj,key);
const keys = Object.keys;
const record = x => x && typeof x === "object" && !Array.isArray(x);
const open = (plots,seat) => Object.values(plots).some(q=>q.owner===seat && q.level===0);
const count = (plots,type) => Object.values(plots).filter(q=>q.type===type).length;
const stage = n => n < size[0] ? 0 : n < total ? 1 : 2;
function remaining(q) {
  const bill = {...costs[q.level]};
  for (const [,item] of q.loads.slice(q.level ? size[0] : 0)) bill[item]--;
  return bill;
}
const recipe = (b,level) => "1 "+supplies[b.input][0]+" → "+(b.yield+level-1)+" "+supplies[b.output][0];

// Every contribution is a single unit. Recording at most eight entries
// retains credit after a reload without an unbounded per-resident roster.
export function plotOK(s,capacity=512) {
  const plots=s.plots;
  if (plots===undefined) return true;
  if (!record(plots) || keys(plots).length>lotsites.length) return false;
  const seat = n => Number.isInteger(n) && n>=1 && n<=capacity && Object.hasOwn(s.players,n);
  const founders=new Set(), types={};
  for (const [id,q] of Object.entries(plots)) {
    if (!own(titles,id) || !record(q) || keys(q).length!==5 || !seat(q.owner) ||
        !own(buildings,q.type) || !own(colors,q.trim) ||
        !Array.isArray(q.loads) || !q.loads.length || q.loads.length>total ||
        q.level!==stage(q.loads.length)) return false;
    if (!q.level) {
      if (founders.has(q.owner) || q.trim!==buildings[q.type].trim) return false;
      founders.add(q.owner);
    }
    types[q.type]=(types[q.type]??0)+1;
    if (types[q.type]>2) return false;
    let bill={...costs[0]};
    for (let i=0;i<q.loads.length;i++) {
      if (i===size[0]) bill={...costs[1]};
      const entry=q.loads[i];
      if (!Array.isArray(entry) || entry.length!==2 || !seat(entry[0]) ||
          !own(bill,entry[1]) || --bill[entry[1]]<0) return false;
      if (i===0 && (entry[0]!==q.owner || entry[1]!=="wood")) return false;
    }
  }
  return true;
}

export function plotVisual(view,id) {
  if (!own(titles,id)) return {};
  const q=view.plots?.[id];
  if (!q) return {kind:"tower",level:0,blocking:false};
  return {kind:buildings[q.type].kind,level:q.level,trim:q.trim,blocking:false};
}

export function plotAction({s,p,me,op,id,arg,visit,pay,gain,news,require}) {
  require(own(titles,id),"Choose a village plot.");
  visit(id);
  const plots=s.plots??{}, current=plots[id], site=titles[id];
  if (op==="plan") {
    require(!current,"Someone has already started building here.");
    require(own(buildings,arg),"Choose a building.");
    require(!open(plots,me),"Finish your first foundation before starting another.");
    require(count(plots,arg)<2,"Two of these are already planned. Choose a different trade.");
    pay({wood:1});
    const b=buildings[arg];
    s.plots={...plots,[id]:{owner:me,type:arg,trim:b.trim,level:0,loads:[[me,"wood"]]}};
    news("laid the foundation for a "+b.name+" at "+site+".");
    return site+" · Foundation laid. Bring one more timber and one slate, or invite a neighbor to help.";
  }
  require(current,"Choose a building before you start.");
  const q={...current}, b=buildings[q.type];
  if (op==="supply") {
    require(q.level<2,"This building is complete.");
    const bill=remaining(q);
    require(own(bill,arg) && bill[arg]>0,"That material is already covered.");
    pay({[arg]:1});
    q.loads=[...q.loads,[me,arg]];
    s.plots={...plots,[id]:q};
    p.xp++;
    if (me!==q.owner) p.help++;
    if (stage(q.loads.length)>q.level) {
      q.level++;
      p.builds++;
      p.xp+=3;
      news((q.level===1?"opened":"upgraded")+" the "+b.name+" at "+site+".");
      return b.name+" · Tier "+q.level+"! +4 XP. Every resident can now trade "+recipe(b,q.level)+".";
    }
    news("delivered "+supplies[arg][0]+" to "+site+".");
    return "+1 XP · Your "+supplies[arg][0]+" is in the frame.";
  }
  require(q.level>0,"Complete the foundation first.");
  if (op==="trim") {
    require(q.owner===me,"Only the founder can change the colors.");
    require(own(colors,arg) && arg!==q.trim,"Select a different pennant.");
    q.trim=arg;
    s.plots={...plots,[id]:q};
    return site+" now flies a "+colors[arg]+" pennant.";
  }
  require(op==="tend","Unknown building action.");
  require(!p.spent.includes(id),"You already worked here today.");
  require(p.energy>0,"Rest or eat before taking a shift.");
  pay({[b.input]:1});
  gain(b.output,b.yield+q.level-1);
  p.energy--;
  p.spent.push(id);
  return site+" · "+recipe(b,q.level)+". Come back tomorrow for another shift.";
}

const esc = s => String(s).replace(/[&<>"']/g,c=>({"&":"&amp;","<":"&lt;",">":"&gt;",'"':"&quot;","'":"&#39;"}[c]));
const text = s => "<p>"+esc(s)+"</p>";
const row = s => '<div class="v-row">'+s+'</div>';
const visit = (id,label) => '<button data-visit="'+esc(id)+'">'+esc(label)+'</button>';
const action = (cmd,label,disabled=false) => '<button data-cmd="'+esc(cmd)+'"'+(disabled?" disabled":"")+'>'+esc(label)+'</button>';
function needed(q) {
  return Object.entries(remaining(q)).filter(([,n])=>n>0).map(([k,n])=>n+" "+supplies[k][0]).join(" · ");
}

export function plotPanel(v,id) {
  if (!own(titles,id)) return "";
  const {plots={},me,player:p}=v, q=plots[id];
  let h="<h3>"+titles[id]+"</h3>";
  if (!q) {
    const active=keys(plots).find(k=>plots[k].owner===me && !plots[k].level);
    if (active) return h+text("Finish your current foundation first.")+visit(active,"Help at "+titles[active]);
    h+=text("Pick a permanent trade. Spend 1 Timber now. Anyone can add the next Timber and Slate. Each player gets one shift here per day.");
    if (!p.bag.wood) h+=visit(p.spent.includes("wood1")?"fire":"wood1",p.spent.includes("wood1")?"Refresh trails at camp":"Gather timber");
    for (const [type,b] of Object.entries(buildings)) {
      const full=count(plots,type)>=2;
      h+=row(action("plan "+id+" "+type,b.name,!p.bag.wood||full)+
        "<span>"+(full?"Both sites taken":recipe(b,1))+"</span>");
    }
    return h;
  }

  const b=buildings[q.type], credit=new Map();
  for (const [seat] of q.loads) credit.set(seat,(credit.get(seat)||0)+1);
  h+="<strong>"+b.name+" · "+(q.level?"Tier "+q.level:"Foundation")+"</strong>"+
    text("Founded by #"+q.owner+" · "+colors[q.trim]+" pennant");
  if (q.level) {
    const worked=p.spent.includes(id);
    h+=text("One shift per resident each day · 1 energy")+
      action("tend "+id,worked?"Worked today":recipe(b,q.level),worked||!p.energy||!p.bag[b.input]);
    if (worked||!p.energy) h+=visit("fire","Walk to camp");
    else if (!p.bag[b.input]) h+=text("Bring 1 "+supplies[b.input][0]+" to work a shift.");
  }
  if (q.level<2) {
    h+="<h3>"+(q.level?"Upgrade together":"Build together")+"</h3>"+
      text("Still needed · "+needed(q))+text("Next trade · "+recipe(b,q.level+1));
    for (const [k,n] of Object.entries(remaining(q))) {
      if (!n) continue;
      const where=supplies[k][1];
      h+=row(action("supply "+id+" "+k,"Add 1 "+supplies[k][0],!p.bag[k])+
        (p.bag[k]?"<span>"+p.bag[k]+" in bag</span>":visit(p.spent.includes(where)?"fire":where,p.spent.includes(where)?"Refresh trails":"Gather")));
    }
  }
  h+=text("Materials supplied · "+[...credit].map(([seat,n])=>"#"+seat+" × "+n).join(" · "));
  if (q.level && q.owner===me) {
    h+="<h3>Choose your pennant</h3>"+row(keys(colors).map(c=>
      action("trim "+id+" "+c,colors[c],q.trim===c)).join(""));
  }
  return '<div data-plot="'+id+'" data-level="'+q.level+'" data-type="'+q.type+'" data-trim="'+q.trim+'">'+h+"</div>";
}

export function plotTown(v) {
  const plots=v.plots??{};
  let h="<h3>Community plots</h3>"+text("Choose a site and trade. Add materials to a neighbor’s build or work a shift once it opens.");
  for (const [id,name] of lotsites) {
    const q=plots[id], b=q&&buildings[q.type];
    h+='<div class="v-line">'+row(visit(id,name)+"<strong>"+(q?b.name:"Open site")+"</strong>")+
      (q&&q.level?text(v.player.spent.includes(id)?"Shift complete":recipe(b,q.level)):"")+
      (q&&q.level<2?text("Needs "+needed(q)):"")+"</div>";
  }
  return h;
}
