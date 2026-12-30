// Seed-zero playthroughs shared by the host oracles (`../ABI.md` `web_*` ABI v1
// and `../../roc-world/ABI.md` `plaza_init(0)`, `plaza_update`, `plaza_records`,
// `plaza_wants`) and the store preview builder. A dot sends a `time.tick` with
// the interval requested by the game.
const bends = Array.from({length:32}, (_, i) =>
  (i < 4 || i >= 28 ? "d" : i >= 12 && i < 20 ? "a" : i % 16 === 9 ? "x" : "e") + "."
).join("");
export const routes = [
  // ~ is an explicit player tick for games without a time.tick subscription.
  ["tempest-tunnel", "x~~dx~~ax~~z~~", "in_progress", {tick:8}],
  ["lunar-lander", "a~~~sw~~~~o~~~", "in_progress", {ticks:34}],
  ["snake-arena", "w~~d~~s~", "in_progress", {ticks:8}],
  ["orbit-sweep","aawddwddwaaw".repeat(2),"won",{p1:1142}],
  ["artillery-wind","xxddddddx","won",{p1:640,volley:3}],
  ["binairo","xxdxxdxddxxasxxaaaxsxxdxddddxxasxxaxxaxaaxsxxdxdxxdxdxxdsxxaxaxxaxaxxax","won",{p1:600,marks:38,blanks:24}],
  ["tents-and-trees","xddxddddxaasxaaaasxdddddddxaaaaaassxddddddxaaaaaaassxddddxddsxaaaax","won",{p1:620,presses:12,trees:12}],
  ["shikaku","xdsssxdwwwxsxdwxssxdwwxssssxdwwwwxsssxdwwwxssxaaaaxsssxdwwxssxdddwwxsxaaaaaaxdsxddddwxssxawxsxddwxsxaaaaaaxdxdxdx","won",{p1:1140,presses:30,clues:15}],
  ["epidemic-grid","xg","ended",{p1:1100,untouched:110,peak:14}],
  ["wildfire-spread","aawwwwwxsxsxsxsxsxsxsxsxsxg","won",{p1:1640,saved:59,ticks:19}],
  ["elevator-dispatch","sddsdddddg","won",{p1:1500,wait:64,baseline:114}],
  ["minesweeper","xwwxwxwxaxwxwxwwxaxaxssxaxsxaxaxwxwxwxaxaxdsxsxaxsxssssxdxdxdwxwxdwxdwxdxsxsxaxsxaxddxassxaxaxsxaxaxwxaxdddssxdxdxdxwxassxddxdxdxdxsxaxddxdsxdxsxaxaxsxaxdddxdxdxwxwxwwwwwwwwwwwxwxwxaaxdsxsxaaaaaaaaaaawxssssssssssssssxaxaax","won",{p1:616,opened:216,turns:81}],
  ["reef-rush","ddddddsssxxxxxxxxxxxxxaaaaaaaaaaaaaxxxxxxxxxdddddddddddddwwwwwwwxxxxxxxxxxxxxxxxxxaaaaaaaaaaaaaxxxxxxxx","won",{p1:780,beds:4,swims:48}],
  ["centipede-trail","d.d.d.x.x.x.w.x....x.a.a.a.x.d.d.x.w.a.x.d.d.d.x.x.x.x.a.a.x.d.x..x.w.x..x.","won",{p1:1622,kills:11,beats:40}],
  ["berzerk-rooms","w.w.w.d.x..w.d.d.x.d.d.d.d.w.w..a.w.x..w.w.w.w.w.w.d.w..a.a.a.w.a.a.w.w.w.a.a.a.","won",{p1:1400,kills:12,beats:42}],
  ["lemming-rescue","x.......u....u.........g.....df..ddg..af................................","won",{p1:1379,saved:10,lost:0,beats:61}],
  ["cave-copter","x....x...........x...........x............x..........x............x............x.........x........x.......x...........x...........x......x.......x.......x.........x.......x........x........x........x........x.....x..........x.........x......x.......x.......x..........","won",{p1:2900,distance:240}],
  ["bomber-arena","d.x..a.s.w.d.d.s.s.d.d.x.d.d.w.s.x.a.a.s.w.d..x.d.d.w.","won",{p1:852,cleared:8,beats:28}],
  ["particle-playground","waaaaqp..................................................................","filled",{p1:2670,caught:25,supply:67,ticks:66}],
  ["domino-topple","sffffdfffsfffdfffffaaawfffwfffffwwffffafffffddfffffdddffwfffffwwwwfffafffffx................................","won",{p1:1220,flags:3,pieces:13,ticks:33}],
  ["fish-tank-sim","aaaagddddddddgp....................fddfddfaaaa.........................fddfddfaaaa.........................fddfddfaaaa.........................fddfddfaaaa.........................fddfddfaaaa.........................fddfddfaaaa.........................fddfddfaaaa.........................fddfddfaaaa.........................fddfddfaaaa....................","ended",{p1:1196,fish:7,born:4,lost:3,dirt:4,ticks:240}],
  ["bridge-builder","llwrrdsllwhdsllwllddsrrdrrwhdsrrwhx...............","won",{p1:1200,progress:8,spent:25,ticks:16}],
  ["marble-roll","ds.x.dw.xd.s.xd.a..s.xs.d.a.d..w.xd....w..xd.xw..x.d.x.d.x................d.w.xd.a.d....w.....a.","won",{p1:1470,falls:0,par:92,ticks:58}],
  ["mirror-market","dxdddxaaxdxaxx","won",{p1:575,trades:3,par:3,stalls:5}],
  ["window-tax","ddxdddxsaaaaxdddxsaaaaxsddddxssaaaaxddx","won",{p1:700,marks:8,shutters:8,tenants:5}],
  ["lantern-logic","ddxdddxssaaaaaxsddddxssaaaaxddx","won",{p1:650,marks:6,switches:6,windows:8}],
  ["maze-race","d.s.a.s.d.d.d.d.d.d.w.d.s.d.w.w.a.a.a.s.a.w.a.s.w.d.s.d.w.d.d.d.s.s.s.a.s.s.a.s.a.w.w.d.w.a.a.s.a.s.d.s.a.a.w.a.s.a.w.w.d.w.d.a.s.a.s.s.d.w.d.s.d.d.w.a.w.d.w.d.d.s.a.s.s.d.d.d","won",{p1:1010,keys:2,beats:175}],
  ["river-crossing","w.w.w.w.a.w.a..w.w.wa.d.w.w.w.w.w.d.d.d.w.w.a.ww.w.d.d.w.w.a.a.a.a.w.w.a.w.w","won",{p1:1326,homes:3,lives:5}],
  ["tower-defense-grid","aaaassxddwxaawxf..............xf................................xf..................ddsxxf...................aasxxf....................f........................","won",{p1:635,lives:9,wave:6,kills:38}],
  ["orbit-arcade","w..sx.sx.w...sx.wwx...ssx...........wx....","won",{p1:1178,kills:6,fuel:8,hull:3}],
  ["ice-crown","uuu"+"x".repeat(16),"p3",{p1:11,p2:9}],
  ["domino-docks","uuu"+"x".repeat(24),"p3",{p1:42,p2:30,p3:50,p4:41,turns:24}],
  ["ribbon-rush","d".repeat(8)+"s".repeat(6)+"a".repeat(8)+"wwwdddd","won",{p1:781}],
  ["tide-merge","aawwwaaxaw","won",{p1:771,slides:9}],
  ["pipe-puzzle","dxxsxxxdxxwdssxdxxwwxxdxsxsssxxdxxwx"+"f".repeat(18),"won",{p1:470,filled:18,pours:18}],
  ["rune-caverns","d".repeat(10)+"s".repeat(6)+"a".repeat(10)+"s".repeat(6),"won",{seat:1,p1:474}],
  ["burrow-bell","ssssssssddddddddddwwwxwwwwwaaaaaaaaaa","won",{p1:435,turns:37}],
  ["volt-vault","ddwdddddxdddwddddd"+"dddwddddxddwdddddd"+"dwddddddxdddwddddd","won",{p1:1451}],
  ["comet-rally","awxdwxdwxawxawxdwx","won",{p1:880}],
  ["quarry-four","uuu"+"xdxddxdddx".repeat(3)+"x","p1",{p1:136,p2:3,p3:3,p4:3,turns:13}],
  ["citadel-race","uuu"+[1,0,0,0,0,0,2,0,0,0,2,0,2,3,0,0,0,0].map(k=>"d".repeat(k)+"x").join(""),"p1",{p1:59,p2:8,p3:0,p4:8,turns:18}],
  // The guest picks legal practice moves for humans, explicit c steps
  // for the three rivals. Check bounded termination on every host.
  // Seed-zero matches. Record every legal move, including CPU steps.
  // Practice assists can run out before a match is over.
  ["brass-darts","xxxcccccccccxxxc","p2",{"humans":1,"difficulty":2,"cpu":false,"p1":90,"p2":101,"p3":81,"p4":79}],
  ["vault-dice","bbcccccccccbbbbcccccccccccbbbbcccccccccccbbbbccccccccccccbbbbccccccccccccbbbbcccccccccccc","p4",{"humans":1,"difficulty":2,"cpu":false,"p1":132,"p2":112,"p3":94,"p4":150}],
  ["poker-dice","xfcccccccccxfcccccccccccxfccccccccccccxfcccccccccccxfcccccccccccxfcccccccccccxfccccccccccxfcccccccccccc","p2",{"humans":1,"difficulty":2,"cpu":false,"p1":30,"p2":94,"p3":84,"p4":56,"turns":32}],
  ["lantern-lanes","xxccccccxxcccccxxcccccxxccccccxxcccccxxcccccxxccccccxxccccxxccccccxxccccccccc","p4",{"humans":1,"difficulty":2,"cpu":false,"p1":69,"p2":177,"p3":157,"p4":190,"turns":77}],
  ["compass-flip","bcccbcccbcccbcccbcccbcccbcccbcccb","p2",{"humans":1,"difficulty":2,"cpu":false,"p1":7,"p2":20,"p3":14,"p4":8,"turns":33}],
  ["euchre-table","xcxcdddxcdxcdxcxcxcxcxcxcxcxcxcdddxcxcddxxcxcxcdxcxcxcxcxcxcxcxcxcxcxcxxcxxcdxcxcxcxcxcdxcxcxcxcxcxcxcxcxxcxcxcxcxcxcxxcxcxcxcdxcxc","p2",{"humans":1,"difficulty":2,"cpu":false,"p1":6,"p2":10,"p3":6,"p4":10,"deals":10}],
  ["harbor-auction","bcccbcccbcccbcccbcccbcccbcccbcccbcccbcccbcccbcccbccc","p3",{"humans":1,"difficulty":2,"cpu":false,"p1":5,"p2":15,"p3":45,"p4":17}],
  ["coral-casino","bbccccccbbbccccbbbcccccbbbccccbbbbcccccbbccc","p4",{"humans":1,"difficulty":2,"cpu":false,"p1":24,"p2":30,"p3":29,"p4":32}],
  ["summit-bluff","xccczczxccczxccczccccccccccccccccccccccccccc","p2",{"humans":1,"difficulty":2,"cpu":false,"p1":0,"p2":3,"p3":0,"p4":0}],
  ["morris-mill","xsxwdxssdxwxsaaxwddxwx","A",{"turns":7,"a_stones":3,"b_stones":3}],
  ["pebble-sow","xdxaxx","A",{"turns":8,"a_score":8,"b_score":4,"score":105}],
  ["lantern-boxes","xxxdxxxxxxxxx","B",{"turns":12,"a_score":0,"b_score":4}],
  ["twelve-bridges","xdxxxxxx","A",{"turns":7,"draws":7,"bridges":5}],
  ["crown-crossing","xsdxsdfxx","A",{"turns":9,"a_pawns":3,"b_pawns":3,"score":162,"grade":"A"}],
  ["orchard-eights","xxxxx","won",{"turn":5,"hand":0,"rival":1,"score":203}],
  ["pyramid-sun","xdxdxdxaaaaxaxazaxaxax","cleared",{"turn":6,"cleared":10,"score":130}],
  ["pairs-parlor","xdssxwwxsaxddwxssxwwdxsaxaxddsxwxdsx","rose",{"turn":6,"rose":6,"teal":0}],
  ["crest-tricks","xddxxddxdddxxxx","won",{"turn":8,"score":95,"tricks":6,"rival":2}],
  ["shutter-nine","aaaxzaaxzdxdddxzdddxddxzddxzaxz","blocked",{"score":44,"turns":6,"remaining":1}],
  ["pig-picnic","xxxxzxxxzxnxxxxxzxxxzxxxzxxzxzx","p1",{"score":36,"p1":36,"p2":9,"rolls":23,"round":2,"p1_rounds":2,"p2_rounds":0}],
  ["summit-dice","xdxddddaa","summited",{"score":33,"peaks":3,"pitches":9,"steps":12}],
  ["fleet-five","dxzbdxdxzzddxdxzdxz","delivered",{"score":15,"voyages":3,"ships":3}],
  ["velvet-twenty-one","xxzxzxzxzxz","draw",{"chips":10,"rounds":5}],
  ["moon-wheel","dxxxaxxax","won",{"chips":22,"rounds":6,"pocket":1}],
  ["twin-banco","dxaxdxaxdxax","won",{"chips":12,"rounds":6}],
  ["gilded-draw","xdzaazxxxxxxxxzdzdzx","won",{"chips":7,"rounds":5}],
  ["honey-run","wddwwaawwdwddsdwwwaaawwwddsdwwwaaawwx".replace(/[a-z]/g, key => key + "."),"harvested",{honey:40,ticks:14,score:590}],
  ["pinwheel-pier","s......x................x.","jackpot",{"rounds":3,"ticks":23,"score":16}],
  ["rain-diver","s.s.s.x.s.s.s.x.s.s.x.s.s.s.","landed",{"depth":30,"gusts":1,"ticks":14,"score":415}],
  ["paper-comet","dddddwddddwddsdddwddddwddddwddsdwddd","won",{"passes":3,"folds":0,"stars":3,"perches":4}],
  ["crank-castle","a.x.dl.m.m.dl.x.aj.x.dl.dl.m.d.x.aj.j.m.dl.m.aj.j.x.","won",{"floors":5,"hooks":10,"beats":22}],
  ["glimmer-otter","dddswddaawwawaddddwdddzddwwdddddssddsssdssdwwwawwdwzdddssssddddwaaawwddddwddsdwddwwxsssaasxaawaawwaaxaadwzaaa","won",{"pearls":3,"air":7,"steps":103,"stage":3,"lives":3,"grade":"S"}],
  ["loomdeep", "tfzzzz", "draw", {day:48}],
  ["night-ferryman", "xxwwwwwwdddddxssssssaaa.xxwwawwwwddddxss.ssssaaaaaaxwwwwwwdddx".replace(/[a-z]/g,(letter)=>letter+"."), "rescued", {ticks:62, rescued:5, trips:1}],
  ["dockyard-dash", "wx"+".".repeat(17), "A", {ticks:17, a:14, b:13, a_hits:4, b_hits:4}],
  ["glass-orchard", "xzdxzsxzdxzsxzdxz", "B", {plays:12, amber_score:2, blue_score:18}],
  ["delta-works", "xsssdxaassxddddsx"+"z".repeat(11), "irrigated", {turn:15, works:4, ponds:2}],
  ["tidal-abbey", "ddwwxssddwwddddss"+"wwssssddddxwwwwddddss"+"wwddddddxaassssddwwdd", "won", {room:3, bells:3, pearls:3, turns:59}],
  ["cistern-keep", "dxsxaxwzxdxzxsxzxaxzxwxzxdxzxsxzxaxzzzzz", "survived", {night:12, rain:48, spilled:0, drawn:60}],
  ["switchback", "w"+bends.repeat(2), "finished", {stars:15, row:64}],
  ["faultline", "d".repeat(12)+"ssss"+"a".repeat(11)+"ssssawwwwwwww", "rescued", {saved:3, turns:40}],
  // P2 starts behind, earns heat twice, passes on the first turn, then coasts home.
  ["slipstream-sleds", "ak".repeat(3)+"al"+"aj".repeat(7), "P2", {round:11, distance_p1:11, distance_p2:12}],
  ["lantern-karts", "wi"+".".repeat(45), "draw", {a:72, b:72}],
  ["drift-salvage", "d........x.s....x.a........x.w....x.", "docked", {cargo:4, fuel:16}],
  ["emberhold", "xxdddxxfbwxaaaxxsxaaxxfbfbawawdwpp", "survived", {day:24}],
  ["bellhop-peak", "x....".repeat(3)+"ax..s..aw...s.", "won", {bells:5}],
  ["prism-quay", "xwwx"+"xssdddddxwwwx"+"xwwxdddxssssxaaaaaxwwwx"+"xssxddddddwwwwxaaaasssxdddddwwx", "won", {flips:16}],
  ["cairn","zxssxxxsx","X",{"plays":12,"x_score":28,"o_score":2,"grade":"S"}],
  ["tide-lines", "xsxwddxsxwxsxwddx", "X", {plays:7}],
  ["rogue-fov-dungeon", "afddddddddddddsxwaaaaaaaaaadddsssssaaaaaaddddaazaaaaxdddddddddwdsdsssswwwddddwwwwwwxaaaaaaaaaawwwwwaaaaaassswwwwwddddwwwaaaaaxwaaassaaaaawsddddddddsssdzwawwdddddssssssdd", "won", {floor:5, kills:12, score:2896}],
  ["sonar-hunt", "xddddssf", "won", {score:1540, tick:2, charges:13, solo_hp:0}],
  // Commands of several letters are listed one by one.
  ["hex-tactics", ["move 1,1 0,0", "end", "end", "end", "end", "end", "end"], "A", {round:3, shrine_holder:"A", shrine_hold:3, hp_a:10, hp_b:10}],
  ["cart-runner", "............s................w................w................", "in_progress", {ticks:60, coins:1, speed:3}],
  ["defender-scroll", "wax.sx.wx.wx.sx.wx.d.d.d.d.d.d.d.d.d.d.ssssssssx.wx.ssx.x.x.d.d.d.wwx.sx.wwx.sx.wwx.sx.wx.ssx.x.wx.x.wx.x.wx.x.d.x.x.sx.wx.d.d.d.d.ssssx.x.x.x.x.z.d.wwwwwwx.sx.wx.ssx.wx.d.d.d.d.d.d.ssssssx.x.wx.sx.z.z.d.d.wwwwwwx.sx.z.d.x.x.x.sx.x.z.z.d.d.wwx.x.x.sx.z.x.x.x.wwwx.sx.wx.ssssx.wx.ssx.x.ssx.x.", "won", {wave:5, kills:46, humanoids:7, score:18200}],
];

// The practice tables choose a legal move from the current public
// turn. Stop immediately on a result, just as the cross-host oracle does.
export function* replayKeys(guest, tape) {
  for (const key of tape) {
    if (key==="~") { yield "tick"; continue; }
    if (key!=="?") { yield key; continue; }
    const frame=guest.records();
    if (frame.app_result.outcome!=="in_progress") return;
    yield frame.cpu ? "c" : "b";
  }
}
