// Lantern Vale · one deterministic ruleset for the Worker, solo and Iroh.
// The caller binds the seat. Each accepted order owns precisely one revision.
// Walking is local. Rewards depend on unlocked regions and recorded actions.
import { bondOK, bondAction, bondDawn, bondGather } from "./vale-bonds.mjs";
import { plotOK, plotAction } from "./vale-plots.mjs";
import { validLook } from "./vale-look.mjs";
import { place, spots } from "./vale-land.mjs";

export const goods = {
  wood:["Timber",2], stone:["Slate",3], herb:["Mint",3], fish:["Trout",4],
  crystal:["Prism",7], spark:["Ember",10], tea:["Tea",8], lure:["Charm",9], pie:["Pie",12],
};
export const resource = id => id.replace(/[0-9]+$/, "");
export const districts = {
  bridge:["Glasswater bridge", {wood:4,stone:2}, "Open Glasswater Reach. Further spans improve fishing."],
  workshop:["Workshop", {wood:3,stone:2}, "Craft tools and stronger charms. Improve timber and slate yields."],
  garden:["Herb garden", {wood:2,herb:2}, "Harvest fresh mint at dawn. Grow more at higher tiers."],
  market:["Bazaar", {wood:3,stone:2,coin:4}, "Open player stalls. Higher tiers improve shop prices."],
  inn:["Wayfarers’ inn", {wood:4,stone:2,fish:1}, "Raise maximum health and daily energy for everyone."],
  tower:["Star beacon", {stone:4,crystal:2}, "Open Snowbell Heights. The light strengthens your burst."],
  shrine:["Moon shrine", {crystal:3,spark:1,wood:2}, "Open Ember Sanctuary. Higher tiers soften enemy blows."],
};
export const recipes = {
  tea:["Mint tea",{herb:2},0,"Restore 6 health and 3 energy."],
  lure:["Friendship charm",{wood:1,herb:1},0,"Calm a wild boar or a slime."],
  pie:["River pie",{fish:1,herb:1},1,"Restore health and energy completely."],
  axe:["Forester’s kit",{wood:2,stone:2},1,"Permanent · +1 timber or slate per harvest."],
  lens:["Star lens",{stone:2,crystal:2},1,"Permanent · +1 prism on every crystal find."],
  coat:["Moss coat",{herb:3,spark:1},2,"Permanent · reduce incoming damage by 1."],
};
export const beasts = {
  slime:["Dew slime",6,["pounce","rest","pulse"],{lure:1}],
  boar:["Briar boar",10,["pulse","pounce","rest"],{lure:1,fish:1}],
  wisp:["Frost wisp",13,["pounce","pulse","rest","pounce"],{crystal:2,tea:1}],
  warden:["Ember warden",18,["pulse","pounce","pounce","rest"],null],
};
export const friends = {fox:["Bramble", {herb:1},"Sniffs out one extra mint."],owl:["Echo",{fish:1},"Starts battles with a full burst."]};
export const names = {mira:"Mira", pip:"Pip", orin:"Orin"};
export const jobs = {
  mira:["A light at the ford","I saw a fox searching the shallows. Bring me two logs and a sprig of mint to repair its den.",{wood:2,herb:1},7],
  pip:["The night kitchen","My stew brings the crews together. I need two trout and a bundle of mint.",{fish:2,herb:1},12],
  orin:["A crack in the sky","I can read the old route if you bring me two prisms and a slate tablet.",{crystal:2,stone:1},18],
};
export const runes=["leaf","wave","sun"];
const sites = new Set(spots);
const max = 9999;
const own = (o,k) => Object.hasOwn(o,k);
const int = (n, top = max) => Number.isSafeInteger(n) && n >= 0 && n <= top;
const validId = (n,limit) => int(n,limit) && n > 0;
function require(ok, reason) { if (!ok) throw new Error(reason); }
const keys = Object.keys;
const bag = () => Object.fromEntries(keys(goods).map(id=>[id,0]));
const player = () => ({day:1,coin:6,hp:12,energy:12,xp:0,bag:bag(),spent:[],found:[],tamed:[],pet:null,
  gear:[],quests:{mira:0,pip:0,orin:0},position:"",battle:null,wins:0,clears:0,builds:0,help:0,contracts:0});
export const level = p => Math.min(30, 1 + Math.floor(Math.sqrt(p.xp/6)));
export const vitality = (p,ls) => 12 + (level(p)-1)*2 + ls.inn*2;
export const stamina = (p,ls) => 12 + Math.min(8,level(p)-1) + ls.inn*2;
export const nextXP = p => level(p) === 30 ? null : 6 * level(p)**2;
export const itemName = id => goods[id]?.[0] ?? (id==="coin"?"Crowns":id);
export const materials = cost => Object.entries(cost).map(([id,n])=>n+" "+itemName(id)).join(" · ");
export function shortfall(p,cost) {
  return Object.entries(cost).filter(([id,n])=> (id==="coin"?p.coin:p.bag[id]) < n)
    .map(([id,n])=> (n-(id==="coin"?p.coin:p.bag[id]))+" "+itemName(id)).join(", ");
}
export function price(stock, levels, id) {
  const middle = Math.max(2,goods[id][1] + Math.floor((8-stock[id])/4));
  return {sell:Math.max(1,middle-1),buy:middle+3-levels.market};
}
export function costOf(id, tier) {
  const cost = {...districts[id][1]};
  if (tier) for (const k of keys(cost)) cost[k] += tier;
  if (tier) cost.coin = (cost.coin||0) + 3*tier;
  return cost;
}
export function daily(world,p) {
  const item = ["wood","stone","herb","fish","tea","lure"][(world+p.day)%6];
  const n = goods[item][1]>6 ? 1 : 2;
  return {cost:{[item]:n},coin:n*goods[item][1]+4};
}
export function createVale(world) {
  require(validId(world,64),"Choose a realm.");
  return {format:1,world,rev:0,players:{},levels:Object.fromEntries(keys(districts).map(k=>[k,0])),
    stock:Object.fromEntries(keys(goods).map(k=>[k,k==="spark"?0:8])),lots:[],news:[]};
}
const flagList = (arr, allowed) => Array.isArray(arr) && arr.length<=allowed.size &&
  new Set(arr).size===arr.length && arr.every(i=>allowed.has(i));
const heroOK = p => p && bondOK(p) &&
  (p.look===undefined || validLook(p.look)) &&
  (p.request===undefined || (typeof p.request==="string" && own(goods,p.request))) && [p.day,p.coin,p.hp,p.energy,p.xp,p.wins,p.clears,p.builds,p.help,p.contracts].every(n=>int(n,1e9)) &&
  p.day>0 && p.hp>0 && p.hp<=80 && p.energy<=26 && p.bag && keys(goods).every(k=>int(p.bag[k])) &&
  flagList(p.gear,new Set(["axe","lens","coat"])) && flagList(p.tamed,new Set(["fox","owl"])) &&
  (p.pet===null||p.tamed.includes(p.pet)) && flagList(p.spent,sites) && flagList(p.found,sites) &&
  (p.position===""||sites.has(p.position)) && p.quests && keys(jobs).every(k=>int(p.quests[k],2)) &&
  (p.battle===null || (p.battle && own(beasts,p.battle.id) && int(p.battle.hp,100) && p.battle.hp &&
    int(p.battle.turn,1e9) && int(p.battle.charge,3)));
export function validateVale(s,world,capacity=512) {
  try {
    return !!(s && s.format===1 && s.world===world && validId(world,64) && int(s.rev,1e12) &&
      keys(districts).every(k=>int(s.levels[k],3)) && keys(goods).every(k=>int(s.stock[k],40)) &&
      s.players!==null && typeof s.players==="object" && !Array.isArray(s.players) &&
      keys(s.players).every(id=>String(+id)===id && validId(+id,capacity) && heroOK(s.players[id])) &&
      plotOK(s,capacity) &&
      Array.isArray(s.lots) && s.lots.length<=24 && new Set(s.lots.map(l=>l.seller)).size===s.lots.length &&
      new Set(s.lots.map(l=>l.id)).size===s.lots.length &&
      s.lots.every(l=>validId(l.id,s.rev)&&validId(l.seller,capacity)&&s.players[l.seller]&&own(goods,l.item)&&validId(l.price,99)) &&
      Array.isArray(s.news) && s.news.length<=10 && s.news.every(note=>typeof note==="string" && note.length<=180));
  } catch {return false;}
}

export function projectVale(state,me) {
  require(validId(me,512),"Choose a hall.");
  const {world,rev,levels,stock,lots,news,players} = state;
  const neighbors=Object.keys(players).map(Number).filter(n=>n!==me)
    .map(id=>({id,position:players[id].position,level:level(players[id]),builds:players[id].builds,pet:players[id].pet,
      look:players[id].look??0,request:players[id].request??null}));
  return {world,me,rev,levels,stock,lots,news,neighbors,plots:state.plots??{},player:players[me]||player()};
}
export function routeCode(world,p) {
  return [1,2,3].map((k,i)=>runes[(world*(1+i)+k+Math.floor(world/(i+2))+p.clears)%3]);
}
export function intent(b) {
  const pattern=beasts[b.id][2];
  return pattern[b.turn%pattern.length];
}
export function canEnter(levels,id) {
  const where=place(id);
  return !!where && (!where.needs || !!levels[where.needs]);
}

export function actVale(state,me,cmd) {
  require(validId(me,512) && typeof cmd==="string" && cmd.length<=80 &&
    /^[a-z0-9-]+( [a-z0-9-]+)*$/.test(cmd),"Unknown action.");
  const [op,id,arg]=cmd.split(" ");
  const forms = {dress:1,reply:2,bring:2,errand:1,plan:2,supply:2,trim:2,tend:1,request:1,talk:1,gather:1,rest:1,build:1,bond:1,pet:1,chest:1,read:1,face:1,
    soothe:1,move:1,make:1,use:1,shop:2,gift:2,offer:2,take:1,cancel:1,contract:1,unlock:1};
  require(own(forms,op) && cmd.split(" ").length===forms[op]+1,"Unknown action.");
  const s={...state, rev:state.rev+1, players:{...state.players},stock:{...state.stock},
    levels:{...state.levels},lots:state.lots.slice(),news:state.news.slice()};
  const ls=s.levels;
  const p=s.players[me]=structuredClone(state.players[me] ?? player());
  const before = level(p);
  let message="";
  const news = text => {s.news.unshift("#"+me+" "+text);s.news.length=Math.min(10,s.news.length);};
  function pay(cost) {
    const missing=shortfall(p,cost);
    require(!missing,"Need "+missing+".");
    for (const [key,n] of Object.entries(cost)) if(key==="coin") p.coin-=n; else p.bag[key]-=n;
  }
  const gain = (key,n=1,to=p) => {
    require(own(goods,key) && int(to.bag[key]+n), "That stack is full.");
    to.bag[key]+=n;
  };
  const effort = () => {
    require(p.energy>0,"Out of energy. Eat, drink tea or sleep by the campfire.");
    p.energy--;
  };
  function visit(spot) {
    require(sites.has(spot) && canEnter(ls,spot),"Open the path to this place first.");
    p.position=spot;
  }
  function fresh(spot) {
    visit(spot);
    require(!p.spent.includes(spot),"Already visited today. Sleep by the fire to start tomorrow.");
    p.spent.push(spot);
  }
  const first = spot=>{visit(spot);require(!p.found.includes(spot),"Already discovered.");p.found.push(spot);};
  require(!p.battle || op==="move" || (op==="use"&&id!=="fish"),"Finish the encounter or retreat first.");
  switch (op) {
    case "dress": {
      require(String(+id)===id && validLook(+id),"Choose an outfit from the wardrobe.");
      require(+id!==(p.look??0),"Already wearing this outfit.");
      p.look=+id;
      message="Look saved. Other explorers can see your new outfit.";
      break;
    }
    case "request": {
      require(id==="none"||own(goods,id),"Choose a supply from your bag.");
      require((p.request??"none")!==id,"Already posted.");
      if(id==="none")delete p.request;
      else p.request=id;
      message=id==="none"?"Request withdrawn.":"Asked your neighbors for 1 "+itemName(id)+".";
      break;
    }
    case "reply": case "bring": case "errand":
      message=bondAction({s,p,me,op,id,arg,ls,visit,pay,gain,news,require});
      break;
    case "plan": case "supply": case "trim": case "tend":
      message=plotAction({s,p,me,op,id,arg,ls,visit,pay,gain,news,require});
      break;
    case "talk": {
      require(own(jobs,id),"Unknown villager.");
      visit(id);
      const [title,detail,cost,coin]=jobs[id];
      require(p.quests[id]!==2,"You already helped "+names[id]+".");
      if (!p.quests[id]) {p.quests[id]=1; message=names[id]+" · "+detail;}
      else {
        pay(cost);p.quests[id]=2;p.coin+=coin;p.xp+=8;
        const prize={mira:"tea",pip:"pie",orin:"spark"}[id];gain(prize);
        message=title+" complete! +"+coin+" crowns, "+itemName(prize)+" and 8 XP.";
        news("helped "+names[id]+" with "+title+".");
      }
      break;
    }
    case "gather": {
      const k=resource(id);
      require(["wood","stone","fish","crystal","herb"].includes(k),"Nothing to gather.");
      fresh(id);effort();
      const count=k==="wood"||k==="stone" ? 2+Number(p.gear.includes("axe"))+Number(ls.workshop>=2)+Number(ls.workshop>=3)
        :k==="fish"?1+Math.max(0,ls.bridge-1):k==="herb"?2+Number(p.pet==="fox")
        :2+Number(p.gear.includes("lens"));
      gain(k,count); p.xp+=1;
      message="Found "+count+" "+itemName(k)+" · +1 XP."+bondGather(p,id);
      break;
    }
    case "rest": {
      require(id==="fire","Find the campfire.");
      visit(id);
      require(p.spent.length || p.energy<stamina(p,ls) || p.hp<vitality(p,ls),"Explore or work before sleeping.");
      p.day++;p.spent=[];p.hp=vitality(p,ls);p.energy=stamina(p,ls);
      const harvest=Math.min(max-p.bag.herb,ls.garden);gain("herb",harvest);
      message="Dawn · Day "+p.day+". Trails refreshed."+(harvest?" Harvested "+harvest+" mint.":"")+bondDawn(p);
      break;
    }
    case "build": {
      require(own(districts,id)&&ls[id]<3,"Already fully built.");
      visit(id);pay(costOf(id,ls[id]));ls[id]++;p.builds++;p.xp+=6;
      message=districts[id][0]+" · tier "+ls[id]+". +6 XP.";
      news("raised the "+districts[id][0]+" to tier "+ls[id]+".");break;
    }
    case "bond": {
      require(own(friends,id)&&!p.tamed.includes(id),"Already friends.");
      visit(id);pay(friends[id][1]);p.tamed.push(id);p.pet=id;p.xp+=5;
      message=friends[id][0]+" joined you. "+friends[id][2];news("befriended "+friends[id][0]+".");break;
    }
    case "pet": {
      require(p.tamed.includes(id)||id==="none","Befriend this companion first.");
      p.pet=id==="none"?null:id;
      message=p.pet?friends[id][0]+" is following you.":"Your companion is resting.";break;
    }
    case "chest": {
      require(/^chest[1-4]$/.test(id),"Unknown chest.");
      first(id);const k=["tea","lure","spark","pie"][Number(id.at(-1))-1];gain(k);p.coin+=5;p.xp+=3;
      message="Treasure · "+itemName(k)+", 5 crowns and 3 XP.";break;
    }
    case "read": {
      require(/^waystone[1-4]$/.test(id),"Unknown stone.");
      first(id);p.xp+=3;message=id==="waystone4"?"Fit the three signs into the sanctuary seal. +3 XP.":"Rune recorded in your journal. +3 XP.";break;
    }
    case "unlock": {
      require([1,2,3,4].every(n=>p.found.includes("waystone"+n)),"Discover the four waystones.");
      require(id===routeCode(s.world,p).join("-"),"The seal stays shut. Read the three stones in order.");
      first("warden");message="The warden awakens. Watch its next move.";break;
    }

    case "face": case "soothe": {
      require(own(beasts,id),"Unknown creature.");
      const [name,hp,,food]=beasts[id];
      require(id!=="warden"||p.found.includes("warden"),"Solve the sanctuary seal first.");
      fresh(id);effort();
      if(op==="soothe") {
        require(food,"The warden needs a challenge.");pay(food);gain("spark");p.xp+=5;
        message=name+" relaxed and left you an ember. +5 XP.";
      } else {
        p.battle={id,hp:hp+(id==="warden"?Math.min(25,p.clears*3):0),turn:0,charge:p.pet==="owl"?3:1};
        message=name+" approaches! Watch the tell before you act.";
      }
      break;
    }
    case "move": {
      const b=p.battle;
      require(b && ["brace","strike","burst","flee"].includes(id),"No such move.");
      if(id==="flee"){p.spent=p.spent.filter(k=>k!==b.id);p.battle=null;message="Escaped. Recover before trying again.";break;}
      const hit=intent(b);
      require(id!=="burst"||b.charge===3,"Charge the lantern first.");
      const charged=hit==="pounce"&&id==="brace";
      const damage=id==="burst"?6+ls.tower:id==="strike"?2+Math.floor(level(p)/4)+(hit==="rest"?3:0):charged?3:0;
      const incoming=hit==="rest"?0:hit==="pounce"?(id==="brace"?0:6):id==="brace"?2:3;
      const lost=Math.max(0,incoming-Number(p.gear.includes("coat"))-Math.max(0,ls.shrine-1));
      b.charge=id==="burst"?0:Math.min(3,b.charge+(charged?2:1));b.turn++;b.hp-=damage;
      if(b.hp<=0) {
        const boss=b.id==="warden";
        p.wins++;p.xp+=boss?24:5;p.coin+=boss?24:4;gain("spark",boss?3:1);p.battle=null;
        message=beasts[b.id][0]+" yields. +"+(boss?24:5)+" XP, "+(boss?24:4)+" crowns and "+(boss?3:1)+" ember.";
        if(boss){
          p.clears++;p.found=p.found.filter(k=>!k.startsWith("waystone")&&k!=="warden"&&!k.startsWith("chest"));
          news("lit the sanctuary · "+p.clears+" victories.");
          message="Festival of Lights! The sanctuary shines. +24 XP, 24 crowns, 3 embers. New treasures and runes await.";
        }
      } else if(p.hp<=lost||b.turn>=24){
        p.hp=1;p.battle=null;p.position="fire";p.spent=p.spent.filter(k=>k!==b.id);
        message="The lantern fades. Your pack is safe. Sleep by the fire before another attempt.";
      } else {
        p.hp-=lost;
        message=(charged?"Perfect brace! ":"")+damage+" damage dealt · "+lost+" taken.";
      }
      break;
    }
    case "make": {
      require(own(recipes,id),"Unknown recipe.");
      const [name,cost,tier]=recipes[id];
      require(ls.workshop>=tier,"Upgrade the workshop.");
      if(tier)visit("workshop");
      require(!p.gear.includes(id),"Already equipped.");
      pay(cost);
      if(own(goods,id))gain(id);else p.gear.push(id);
      p.xp+=2;message=name+" crafted. +2 XP.";break;
    }
    case "use": {
      require(["tea","pie","fish"].includes(id),"You cannot eat that.");
      require(p.hp<vitality(p,ls)||p.energy<stamina(p,ls),"Already fully rested.");
      pay({[id]:1});p.hp=Math.min(vitality(p,ls),p.hp+(id==="pie"?100:id==="tea"?6:2));
      p.energy=Math.min(stamina(p,ls),p.energy+(id==="pie"?100:id==="tea"?3:2));
      message="Restored health and energy.";break;
    }
    case "shop": {
      visit("market");
      require(own(goods,arg)&&["buy","sell"].includes(id),"Unknown goods.");
      const cost=price(s.stock,ls,arg)[id];
      if (id==="buy") {
        require(s.stock[arg],"Sold out.");pay({coin:cost});gain(arg);s.stock[arg]--;
      } else {
        require(s.stock[arg]<40,"No demand for this item.");pay({[arg]:1});p.coin+=cost;s.stock[arg]++;
      }
      message=(id==="buy"?"Bought ":"Sold ")+itemName(arg)+" for "+cost+" crowns.";break;
    }
    case "contract": {
      require(id==="pip","Talk to Pip.");fresh("pip");const task=daily(s.world,p);
      pay(task.cost);p.coin+=task.coin;p.contracts++;p.xp+=4;
      message="Delivery made. +"+task.coin+" crowns and 4 XP.";break;
    }
    case "gift": {
      require(/^[1-9]\d{0,2}$/.test(id)&&String(me)!==id&&s.players[id]&&own(goods,arg),"Choose another active explorer.");
      pay({[arg]:1});gain(arg,1,s.players[id]=structuredClone(s.players[id]));p.help++;
      if(s.players[id].request===arg)delete s.players[id].request;
      message="Sent "+itemName(arg)+" to #"+id+".";news("sent "+itemName(arg)+" to #"+id+".");break;
    }
    case "offer": {
      visit("market");require(ls.market,"Build the bazaar first.");
      require(own(goods,id)&&/^[1-9]\d?$/.test(arg),"Choose an item and 1 to 99 crowns.");
      require(s.lots.length<24&&!s.lots.some(l=>l.seller===me),"Only one active listing per stall. There are 24 stalls.");
      pay({[id]:1});s.lots.push({id:s.rev,item:id,seller:me,price:+arg});
      message="Listed "+itemName(id)+" for "+arg+" crowns.";news("listed "+itemName(id)+" at the bazaar.");break;
    }
    case "take": case "cancel": {
      visit("market");
      const index=s.lots.findIndex(l=>String(l.id)===id);
      require(index!==-1,"This listing has ended.");
      const [l]=s.lots.splice(index,1);
      if(op==="take"){
        require(l.seller!==me,"Cancel your own listing instead.");
        pay({coin:l.price});
        const seller=s.players[l.seller]=structuredClone(s.players[l.seller]);seller.coin+=l.price;
        require(int(seller.coin,1e9),"The seller's purse is full.");
        news("paid #"+l.seller+" "+l.price+" crowns for "+itemName(l.item)+".");
      }else require(l.seller===me,"Only the seller can cancel.");
      gain(l.item);message=(op==="take"?"Purchased ":"Recovered ")+itemName(l.item)+".";break;
    }
  }
  if (before<level(p)) {p.hp=vitality(p,ls);p.energy=stamina(p,ls);message+=" Level "+level(p)+" · fully restored!";}
  require(heroOK(p)&&s.rev<=1e12,"Storage limit reached.");
  return {state:s,message};
}
