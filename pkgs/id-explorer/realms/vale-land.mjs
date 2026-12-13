// Fixed landmarks keep old saves and route hints meaningful. Only the
// ground cover and the trees off the walking routes vary by realm.
import { lotsites, plotVisual } from "./vale-plots.mjs";
const width = 56, height = 40;
const addresses = new Map();
function district(zone, needs, places) {
  for (const [id, name, x, y] of places) {
    const site = {name, zone, x, y};
    if (needs) site.needs = needs;
    addresses.set(id, Object.freeze(site));
  }
}

district("Hearthcross", null, [
  ...lotsites,
  ["fire", "Campfire", 17,21], ["mira", "Mira", 15,21],
  ["pip", "Pip", 19,23], ["orin", "Orin", 17,18],
  ["market", "Bazaar", 12,18], ["workshop", "Workshop", 20,18],
  ["garden", "Herb garden", 20,25], ["inn", "Wayfarers’ inn", 13,25],
  ["tower", "Star beacon", 18,14], ["shrine", "Moon shrine", 22,27],
  ["bridge", "Glasswater bridge", 27,21],
  ["wood1", "Timber yard", 11,21], ["stone1", "Stone cart", 18,24],
  ["stone2", "Riverside quarry", 25,16], ["herb1", "Mint patch", 13,20],
  ["slime", "Dew slime", 24,25],
]);
district("June Orchard", null, [
  ["wood2", "Fallen cedar", 4,17], ["wood3", "Old apple tree", 7,30],
  ["herb2", "Wild thyme", 4,26], ["fish1", "Orchard pond", 8,24],
  ["fox", "Bramble fox", 8,16], ["chest1", "Root cellar", 4,34],
  ["waystone1", "Orchard waystone", 9,19],
]);
district("Glasswater Reach", "bridge", [
  ["wood4", "Driftwood", 39,25], ["fish2", "Falls pool", 40,14],
  ["stone3", "Shale bank", 50,26], ["herb3", "Reed bed", 44,32],
  ["crystal1", "Glass vein", 39,8], ["crystal2", "Star geode", 50,5],
  ["owl", "Echo owl", 37,16], ["boar", "Briar boar", 45,21],
  ["chest2", "Sunken cache", 51,33], ["waystone2", "River waystone", 35,21],
]);
district("Snowbell Heights", "tower", [
  ["crystal3", "Frost vein", 6,7], ["crystal4", "Dawn geode", 25,4],
  ["herb4", "Snowbells", 12,3], ["fish3", "Thaw pool", 10,5],
  ["wisp", "Frost wisp", 21,7], ["chest3", "Summit cache", 4,3],
  ["waystone3", "Summit waystone", 14,8],
]);
district("Ember Sanctuary", "shrine", [
  ["warden", "Ember warden", 21,35], ["chest4", "Ember vault", 26,33],
  ["waystone4", "Ember waystone", 16,33],
]);

export const spots = Object.freeze([...addresses.keys()]);
export const place = id => addresses.get(id);

function hash(x, y, world) {
  let h = Math.imul(x + 151, 92837111) ^ Math.imul(y + 17, 689287499) ^ Math.imul(world, 283923481);
  h = Math.imul(h ^ (h >>> 16), 0x45d9f3b);
  return (h ^ (h >>> 16)) >>> 0;
}

export function land(view) {
  const {world, me, levels, player, neighbors = []} = view;
  const ground = Array.from({length:height}, (_,y) => Array.from({length:width}, (_,x) => {
    const v = hash(x, y, world);
    if (x <= 30 && y < 12) return "snow";
    if (x < 11 && y > 12) return v % 7 ? "meadow" : "grass";
    if ((x < 31 && y > 28) || (x >= 34 && y > 23)) return v % 8 ? "moss" : "grass";
    if (x > 34 && y <= 10) return v % 3 ? "sand" : "meadow";
    return v % 6 ? "grass" : "meadow";
  }));
  const rect = (x1,y1,x2,y2,kind) => {
    for (let y=y1; y<=y2; y++) {
      for (let x=x1; x<=x2; x++) ground[y][x] = kind;
    }
  };
  const pool = (cx,cy,rx,ry,kind = "water",bank = "sand") => {
    for (let y=cy-ry-1; y<=cy+ry+1; y++) {
      for (let x=cx-rx-1; x<=cx+rx+1; x++) {
        const dx = x-cx, dy = y-cy;
        if ((dx/rx)**2 + (dy/ry)**2 <= 1) ground[y][x] = kind;
        else if ((dx/(rx+1))**2 + (dy/(ry+1))**2 <= 1) ground[y][x] = bank;
      }
    }
  };
  // Upper tarn, foothill outcrops, apple pond and the cascade feeding
  // three terraced pools in the Reach.
  pool(9,5,2,3,"water","snow");
  pool(19,3,3,2,"rock","snow");
  pool(8,25,2,2);
  pool(44,4,3,2,"water","rock");
  rect(43,5,44,13,"water");
  pool(43,14,3,3);
  rect(43,15,43,19,"water");
  pool(44,19,2,1);
  pool(44,27,2,2);
  pool(36,34,2,3);
  pool(23,14,2,1,"rock","moss");
  pool(52,14,2,4,"rock","moss");
  pool(15,37,2,1,"water","moss");
  pool(25,37,2,1,"water","moss");

  // Main river bends one tile at a time. The approaches on either bank
  // remain in place when the bridge is missing.
  for (let y=0; y<height; y++) {
    const left = y < 7 || (y >= 26 && y < 33) ? 30 :
      y >= 14 && y < 19 ? 28 : 29;
    ground[y][left-1] = ground[y][left+4] = "sand";
    rect(left,y,left+3,y,"water");
  }

  // Walkable spine to each interaction. Protection from the scenery pass
  // is independent of the elevation and gate pass below.
  const reserve = new Set();
  const key = (x,y) => y*width+x;
  function lane(x1,y1,x2,y2,kind = "path") {
    for (let y=y1; y<=y2; y++) {
      for (let x=x1; x<=x2; x++) {
        ground[y][x] = kind;
        reserve.add(key(x,y));
      }
    }
  }
  lane(4,22,28,22);
  lane(16,6,16,26);
  lane(11,19,20,19);
  lane(12,19,12,22);
  lane(20,19,20,22);
  lane(13,26,25,26);
  lane(16,24,17,24);
  lane(16,15,18,15);
  lane(16,17,25,17);
  lane(21,26,21,34);
  lane(12,23,12,26);
  lane(19,26,19,27);
  if (levels.market > 0) lane(11,19,11,20);
  if (levels.workshop > 0) lane(21,18,21,20);
  if (levels.inn > 0) lane(13,24,15,24);
  if (levels.garden > 0) lane(19,24,21,25,"meadow");

  lane(4,18,4,25);
  lane(4,18,9,18);
  lane(8,17,8,18);
  lane(8,23,8,23,"sand");
  lane(4,25,6,25);
  lane(6,25,6,35);
  lane(4,35,6,35);
  lane(3,6,26,6);
  lane(4,4,4,6);
  lane(12,4,12,6);
  lane(25,5,25,6);
  lane(14,7,16,7);
  lane(7,6,11,6,"bridge");
  lane(14,34,26,34);
  lane(20,33,22,34);
  lane(33,22,49,22);
  lane(38,9,38,31);
  lane(38,9,49,9);
  lane(49,5,49,32);
  lane(38,14,39,14);
  lane(38,31,49,31);
  lane(49,32,51,32);
  lane(42,9,45,9,"bridge");

  // Keep each district closed from all sides until its own project opens.
  // Crossing the central river cannot bypass either north or south gate.
  rect(0,11,29,12,"rock");
  rect(9,29,30,30,"water");
  rect(9,30,11,39,"water");
  if (levels.tower > 0) lane(16,11,16,12);
  if (levels.shrine > 0) lane(21,29,21,30,"bridge");
  if (levels.bridge > 0) lane(28,22,33,22,"bridge");
  rect(0,0,55,0,"rock");
  rect(0,39,55,39,"rock");
  rect(0,0,0,39,"rock");
  rect(55,0,55,39,"rock");

  const objects = [];
  const occupied = new Set();
  for (const id of spots) {
    const {x,y,name} = place(id);
    const kind = id === "bridge" ? "workshop" : id.replace(/[0-9]+$/, "");
    if (kind === "fish") ground[y][x] = "water";
    objects.push({
      id, kind, x, y, label:name, level:levels[id], seed:hash(x,y,world),
      asleep:player.battle?.id !== id && !!(player.spent?.includes(id) ||
        (id === "warden" ? !player.found?.includes(id) : player.found?.includes(id))),
      tamed:!!player.tamed?.includes(id), ...plotVisual(view,id),
    });
    occupied.add(key(x,y));
    // Leave a margin around points of interest so tall trees cannot
    // obscure workstations, people or their interaction tiles.
    for (let j=y-1; j<=y+1; j++) {
      for (let i=x-1; i<=x+1; i++) reserve.add(key(i,j));
    }
  }
  for (let y=0; y<height; y++) {
    for (let x=0; x<width; x++) {
      if (reserve.has(key(x,y))) continue;
      const floor = ground[y][x];
      if (floor === "water" || floor === "bridge" || floor === "path" || floor === "sand") continue;
      const seed = hash(x,y,world);
      const cliff = floor === "rock";
      const rows = x < 10 && y > 12 && x % 3 === 2 && y % 3 === 1;
      const dense = x < 3 || x > 52 || y === 1 || y === 38 || (x > 33 && y > 25);
      if (cliff ? seed % 4 > 0 : !rows && seed % (dense ? 4 : 11) !== 0) continue;
      objects.push({id:"prop-"+x+"-"+y, kind:cliff ? "cliff" : "tree",
        label:cliff ? "Cliff" : "Tree", x, y, seed, interactive:false});
      occupied.add(key(x,y));
    }
  }

  function landing(id) {
    const spot = place(id);
    if (!spot || (spot.needs && !levels[spot.needs])) return;
    for (const [dx,dy] of [[0,1],[0,-1],[-1,0],[1,0]]) {
      const x=spot.x+dx, y=spot.y+dy;
      if (!occupied.has(key(x,y)) && ["path","sand","bridge"].includes(ground[y][x])) return {x,y};
    }
  }
  const spawn = landing(player.position) ?? {x:15,y:22};
  occupied.add(key(spawn.x,spawn.y));
  let shown = 0;
  for (const friend of neighbors) {
    if (shown === 6) break;
    if (!Number.isInteger(friend.id) || friend.id === me) continue;
    const pos = landing(friend.position);
    if (!pos) continue;
    objects.push({id:"peer"+friend.id,kind:"peer",...pos,seed:friend.id,look:friend.look??0,
      label:"Hall #"+friend.id, blocking:false,interactive:true});
    occupied.add(key(pos.x,pos.y));
    shown++;
  }
  return {world,me,width,height,ground,objects,spawn,look:player.look??0,pet:player.pet ?? null};
}
