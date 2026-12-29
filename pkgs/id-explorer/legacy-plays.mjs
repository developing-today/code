// Staging inputs, never progress from a player. The World adapter consumes
// the same key strings and serialized commands that the browser sends.
// Clock and presence messages (the "cap" tag) go through sendHostEvent.
// Each seed is paired with the route in the corresponding Roc game's tests.
const ticks = (count,interval=100,prior=0) => Array.from({length:count},(_,i) =>
  JSON.stringify({cap:"time.tick",interval,now:(prior+i+1)*interval}));
const action = (kind,fields) => JSON.stringify({kind,...fields});
const stair = name => action("OrderStair",{stair:name,priority:1,ready:true});
const move = (depth,slot) => action("Move",{depth,slot});
const dig = direction => action("Dig",{direction});
const advance = count => action("Step",{count});
const claim = (x,y) => action("Claim",{x,y});

export const seeds = {
  asteroids:777, backgammon:118, bricks:2, bridge:41, craps:3, farkle:5,
  hearts:7, orbit:1, pacifism:888, "paddle-ball":3, patience:3, "trio-drop":5, yacht:7,
};

export const plays = {
  asteroids:["w"," ",...ticks(6,33),"d","d","w"," ",...ticks(14,33,6)],
  backgammon:["roll","24/23","24/20","roll","1/4","1/7","roll","23/22","13/10"],
  "basalt-borough":[stair("stair_01"),advance(1),move(1,0),stair("stair_12"),advance(1),move(2,0),move(2,1)],
  battleship:["auto 7","ready fleet-one","as p2","auto 15","ready fleet-two","as p1","fire A1","as p2","fire B1"],
  bricks:["a","a",...ticks(16)],
  bridge:["bid 1C","as e","bid pass","as s","bid pass","as w","bid pass","as e","play 8C","as n"],
  burrow:[dig("E"),dig("E"),dig("S"),dig("E")],
  cells:["step","step","step","step"],
  checkers:["a"," ","w","d"," "],
  chess:[" ","w","w"," ","g1f3","b1c3"],
  chip8:["load 00E06004610EA212D01400E07001D014120AF09090F0",advance(5),advance(24),advance(32),advance(36)],
  "cloud-cobbler":["stitch","east","east","east"],
  codenames:["as red-spymaster","clue river 2","as red-agent","guess 1"],
  colony:[action("Mine",{direction:"E"}),action("Walk",{direction:"W"}),action("Deposit")],
  "connect-four":[..."01122323363"],
  craps:["pass","roll","roll","roll","roll","pass","roll"],
  farkle:["roll","k12456","bank","roll","k1456","bank","roll","k135"],
  go:["04","05","14","15","24","25","34","35","44","45","54","55","64","65","74","75","84","85","pass","pass"],
  // North and West pass from the seed-7 deal. Only the active seat's
  // projected hand enters each scene.
  hearts:["pass 6C JC KC","as e","as s","as w","pass QS QH AS"],
  "light-trails":["players 4","start",...ticks(9)],
  mancala:[..."441364534551623316"],
  orbit:[action("QueueControls",{id:"p1",for_tick:1,steer:1,fire:true}),action("Tick",{number:1}),action("NewWave")],
  pacifism:["d","d","d","d","d",...ticks(1)],
  "paddle-ball":["s","s","i","i",...ticks(14)],
  patience:["4>7","6>2","6>f","6>7","draw","draw","w>2","7>2","5>7"],
  reversi:["23","22","45","35","25","13","03","24","21"],
  "space-invaders":["d"," ",...ticks(5,500)],
  spades:["as e","bid 4","as s","bid nil","as w","bid 2","as n","bid 3"],
  territory:[JSON.stringify({cap:"players",event:"joined",participant:{id:1,name:"Fern"}}),
    claim(3,2),claim(4,2),claim(4,3),claim(4,4),claim(5,4),claim(6,4)],
  "tic-tac-toe":[..."03142"],
  "trio-drop":["a","a","x","tick","tick","tick","w","w","a","x","tick","tick","tick","d","x"],
  yacht:["roll","1","3","roll","roll","chance","roll"],
};
