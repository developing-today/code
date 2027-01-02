// Input and presentation metadata for both ID browser hosts (`../ABI.md`
// and `../../roc-world/ABI.md`, including declared `time.tick` capability
// subscriptions). The world remains responsible for the clock, physics,
// scores, and all move validation.
const arrows = [["a","←"],["w","↑"],["s","↓"],["d","→"]];
const game = (name, hint, keys, caps=[], seats) => ({name, hint, keys, caps, seats});
const clubGame = (family,mode,name,hint,keys,caps=[]) =>
  ({...game(name,hint,keys,caps),family,mode});
const playhouse = (family, name, hint, actions, caps=[]) => {
  const solo = ["arcade","console","puzzles"].includes(family);
  const keys = [...actions, ...(solo ? [] : [["u","Players"]]), ["v","Level"]];
  return { ...clubGame(family,solo ? "Solo" : "1–4 players",name,hint,keys,caps), playhouse:true };
};
export const midway = new Map([
  ["ribbon-rush", playhouse("arcade","Ribbon Rush",
    "Grow a ribbon by eating six fruits. Dodge your own tail and the patrolling beetle. Keep steering before the next beat. Walls end the run. X sheds the tail once.",
    [["a","Left"],["w","Up"],["s","Down"],["d","Right"],["x","Shed"]], ["time.tick"])],
  ["orbit-sweep", playhouse("arcade","Orbit Sweep",
    "Catch eight stars before the storm ends. Stars keep falling once you move. Pulse to clear debris.",
    [["a","Left"],["d","Right"],["w","Catch"],["x","Pulse"]], ["time.tick"])],
  ["artillery-wind", playhouse("arcade","Artillery Duel",
    "Set angle and power, read the wind, and land a shell beside the enemy cannon. Every landing digs a crater. The enemy fires back and aims closer every volley.",
    [["w","Angle +"],["s","Angle −"],["a","Power −"],["d","Power +"],["x","Fire"]])],
  ["binairo", playhouse("puzzles","Binairo",
    "Fill every square with 0 or 1. Each row and column needs equal counts, no three alike side by side, and no twin lines. X cycles the square. A ! marks a broken line.",
    [["a","Left"],["w","Up"],["s","Down"],["d","Right"],["x","Mark"]])],
  ["tents-and-trees", playhouse("puzzles","Tents and Trees",
    "Put one tent beside each tree. Tents never touch, even corner to corner. The numbers count tents in each row and column. X places a tent, F marks grass.",
    [["a","Left"],["w","Up"],["s","Down"],["d","Right"],["x","Tent"],["f","Grass"]])],
  ["shikaku", playhouse("puzzles","Shikaku",
    "Split the grid into rectangles. Each holds exactly one number, equal to its size. X marks a corner, X again draws the rectangle, F removes one.",
    [["a","Left"],["w","Up"],["s","Down"],["d","Right"],["x","Corner"],["f","Remove"]])],
  ["elevator-dispatch", playhouse("puzzles","Elevator Dispatch",
    "Tune how calls are handed to the cars, then run the day. Beat the nearest-car baseline's total wait. W and S pick a setting, A and D change it.",
    [["w","Pick up"],["s","Pick down"],["a","Lower"],["d","Raise"],["n","Step"],["g","Run day"],["e","Edit"]])],
  ["wildfire-spread", playhouse("puzzles","Wildfire Spread",
    "Wind, fuel and moisture drive a seeded fire. Clear firebreaks to save the target share of the forest before it burns out. Crews keep two squares from the flames.",
    [["a","Left"],["w","Up"],["s","Down"],["d","Right"],["x","Break"],["n","Step"],["g","Burn"]])],
  ["epidemic-grid", playhouse("puzzles","Epidemic Grid",
    "Place patient zero, set transmission, recovery and mobility, then watch the outbreak spread and fade on the chart. T, R and M step the knobs.",
    [["a","Left"],["w","Up"],["s","Down"],["d","Right"],["x","Patient zero"],["t","Transmission"],["r","Recovery"],["m","Mobility"],["n","Step"],["g","Run"]])],
  ["fish-tank-sim", playhouse("puzzles","Fish Tank",
    "Keep an aquarium healthy for eight days. Feed the fish, plant weeds that clean the water and change the water when it gets dirty. P runs the clock.",
    [["a","Left"],["d","Right"],["f","Feed"],["g","Plant"],["c","Change water"],["p","Run"],["n","Step"]], ["time.tick"])],
  ["bridge-builder", playhouse("puzzles","Bridge Builder",
    "Brace the deck with beams and cables under a budget, then send the truck. Overloaded members break and failures cascade. H, U, R and L add members from the cursor.",
    [["a","Left"],["w","Up"],["s","Down"],["d","Right"],["h","Across"],["u","Upright"],["r","Up-right"],["l","Up-left"],["x","Send truck"]], ["time.tick"])],
  ["mirror-market", playhouse("puzzles","Mirror Market",
    "Make your row mirror the north row: read right to left with every sign turned. A trade mirrors a span, swapping its ends and turning its signs; trading the same pair twice puts it back.",
    [["a","Left"],["d","Right"],["x","Pick end"],["u","Undo"],["v","Level"]])],
  ["window-tax", playhouse("puzzles","Window Tax",
    "Shutter rooms to match each row and column count; shutters never share a wall. A tenant's number counts its diagonals that reach the sky, and a shutter blocks any diagonal through it.",
    [["w","Up"],["a","Left"],["s","Down"],["d","Right"],["x","Shutter"],["z","Dot"]])],
  ["lantern-logic", playhouse("puzzles","Lantern Logic",
    "Light a lantern on every hidden switch. Row and column numbers count the switches, switches never touch, and windows count the switches around them.",
    [["a","Left"],["w","Up"],["s","Down"],["d","Right"],["x","Lantern"],["z","Dot"]])],
  ["minesweeper", playhouse("puzzles","Mine Sweep",
    "Open every safe square of the minefield. Numbers count the neighbouring mines. The first opening is always clear. Flag suspects, then open around a number whose flags match.",
    [["a","Left"],["w","Up"],["s","Down"],["d","Right"],["x","Open"],["f","Flag"]])],
  ["reef-rush", playhouse("puzzles","Reef Rush",
    "Steer a school of 48 fish with a lure around a shrinking reef into four kelp beds in turn. Each swim is ten ticks. Half the school must be in a bed to feed it.",
    [["a","Left"],["w","Up"],["s","Down"],["d","Right"],["x","Swim"],["r","Retry"]])],
  ["centipede-trail", playhouse("arcade","Centipede Trail",
    "Shoot the centipede as it winds down the mushroom field. Hit segments turn into mushrooms and split the chain. Watch for the flea, the spider and the scorpion.",
    [["a","Left"],["w","Up"],["s","Down"],["d","Right"],["x","Fire"]], ["time.tick"])],
  ["berzerk-rooms", playhouse("arcade","Berzerk Rooms",
    "Get out of three robot rooms. Walls are live, shots turn back once off a wall, and Otto walks in through the walls if you stay too long. X fires the way you face.",
    [["a","Left"],["w","Up"],["s","Down"],["d","Right"],["x","Fire"]], ["time.tick"])],
  ["cave-copter", playhouse("arcade","Cave Copter",
    "Hold Thrust to climb or release to fall. X toggles thrust on a keyboard. Keep clear of the rock as the cave narrows every 50 columns. Fly 240 to win.",
    [["x","Thrust"]], ["time.tick"])],
  ["maze-race", playhouse("arcade","Maze Race",
    "Collect every key, then reach the door before the solver ghost. It walks the shortest route through the keys at a fixed pace. Your first move starts the clock.",
    [["a","Left"],["w","Up"],["s","Down"],["d","Right"]], ["time.tick"])],
  ["particle-playground", playhouse("arcade","Particle Playground",
    "Steer a falling particle stream into the cup. Place gravity wells and bumpers, aim the emitter and set the drag. P runs the clock and N steps a beat.",
    [["a","Left"],["w","Up"],["s","Down"],["d","Right"],["q","Well"],["b","Bumper"],["e","Aim"],["r","Drag"],["p","Run"],["n","Step"]], ["time.tick"])],
  ["domino-topple", playhouse("arcade","Domino Topple",
    "Lay dominoes, turners, forks and balls, then tip the starter. Knock down every flag with the chain. F changes the piece under the cursor and X tips the starter.",
    [["a","Left"],["w","Up"],["s","Down"],["d","Right"],["f","Piece"],["c","Clear"],["x","Tip"]], ["time.tick"])],
  ["bomber-arena", playhouse("arcade","Bomber Arena",
    "Catch the rival R in a blast. Bombs burst in a cross three beats after they land and break + blocks, which can leave b for an extra bomb or r for more reach.",
    [["a","Left"],["w","Up"],["s","Down"],["d","Right"],["x","Bomb"]], ["time.tick"])],
  ["marble-roll", playhouse("arcade","Marble Roll",
    "Tilt the marble down the course to the goal before par. Open edges drop it back to the last checkpoint and a moving platform crosses the gap. X levels the course.",
    [["a","Tilt left"],["w","Tilt up"],["s","Tilt down"],["d","Tilt right"],["x","Level"]], ["time.tick"])],
  ["river-crossing", playhouse("arcade","River Crossing",
    "Hop across the road, then ride logs and turtles over the river into the three bays. Cars, water and diving turtles cost a life. Each life has 40 beats.",
    [["a","Left"],["w","Up"],["s","Down"],["d","Right"]], ["time.tick"])],
  ["tower-defense-grid", playhouse("arcade","Tower Defense",
    "Build and raise towers beside the walkers' route, then send six waves. Each tower reroutes the walkers. A walker that reaches the right gate costs a life.",
    [["a","Left"],["w","Up"],["s","Down"],["d","Right"],["x","Build"],["f","Wave"]], ["time.tick"])],
  ["orbit-arcade", playhouse("arcade","Gravity Gunner",
    "Shoot six satellites around a central mass. Inner rings orbit faster. Burn out or in to change rings and phase. Shots curve along their ring. Dodge or shoot the backwards debris.",
    [["w","Burn out"],["s","Burn in"],["x","Fire"]], ["time.tick"])],
  ["lemming-rescue", playhouse("arcade","Lemming Rescue",
    "Open the hatch and pick lemmings as they march. Spend a few blockers, builders, diggers and floaters to bring enough of the ten home before beat 300.",
    [["x","Start"],["a","Previous"],["d","Next"],["b","Block"],["u","Build"],["g","Dig"],["f","Float"]], ["time.tick"])],
  ["domino-docks", playhouse("boards","Domino Docks",
    "Cover two neighboring squares to load cargo. Match colors for bonuses. When no domino fits, most points wins.",
    [["a","Previous"],["d","Next"],["w","Back 8"],["s","Skip 8"],["x","Play"],["hint","Hint −2"]])],
  ["ice-crown", playhouse("boards","Ice Crown",
    "Slide across the ice in one of eight directions. The tile you leave falls away. Trap your rivals to be the last skater moving.",
    [["a","Previous"],["d","Next"],["x","Play"]])],
  ["brass-darts", playhouse("sports","Brass Darts",
    "Aim for a sector and a ring. Throw three darts per visit. Count down from 101, finishing exactly on a double or bull. Closest wins after eight rounds.",
    [["a","Left"],["d","Right"],["w","Ring +"],["s","Ring −"],["x","Throw"]])],
  ["vault-dice", playhouse("dice","Vault Dice",
    "Roll up to three times. Hold dice to form pairs, triples and runs. Choose each of six contracts once.",
    [["x","Roll"],["a","Left"],["d","Right"],["z","Hold"],["w","Previous"],["s","Next"],["f","Bank"]])],
  ["poker-dice", playhouse("dice","Poker Dice",
    "Roll five dice, hold any of them and re-roll up to twice. Stand on the best poker hand. Every seat plays eight hands and the highest total wins.",
    [["x","Roll"],["a","Left"],["d","Right"],["z","Hold"],["f","Stand"]])],
  ["lantern-lanes", playhouse("sports","Lantern Lanes",
    "Aim at a pocket beside the headpin, choose power and spin, then roll. Strike or spare for a bonus. Frame ten can grant two extra rolls.",
    [["a","Left"],["d","Right"],["w","Power"],["s","Spin"],["x","Roll"]])],
  ["tide-merge", playhouse("puzzles","Tide Merge",
    "Slide matching shells together to grow larger shells. Meet each lighthouse target to sail to a fresh inlet. Every slide brings a shell on the current. X shifts the incoming tide.",
    [["a","Left"],["w","Up"],["s","Down"],["d","Right"],["x","Surge"]])],
  ["pipe-puzzle", playhouse("puzzles","Pipe Puzzle",
    "Turn pipe tiles to join the source on the left to the drain on the right. Water starts flowing a few beats after your first move. A leak or a spill ends the run. F pours one square now for a bonus.",
    [["a","Left"],["w","Up"],["s","Down"],["d","Right"],["x","Rotate"],["f","Pour"]], ["time.tick"])],
  ["rune-caverns", playhouse("console","Rune Caverns",
    "Find each key to open the amber stairs. Walk into a foe to strike. Drink a tonic for health or use a frost rune to freeze nearby foes.",
    [["a","Left"],["w","Up"],["s","Down"],["d","Right"],["x","Wait"],["z","Tonic"],["f","Frost"]])],
  ["euchre-table", playhouse("cards","Euchre Table",
    "Partners sit opposite. Call the upcard suit or pass. If all pass, choose another suit. The dealer must call in round two. Follow suit, counting the matching-color jack as trump. First team to 10 wins.",
    [["a","Left"],["d","Right"],["x","Reveal / Play"],["z","Pass"],["f","Alone"]])],
  ["quarry-four", playhouse("boards","Quarry Four",
    "Drop a stone in the marked column. Connect four horizontally, vertically or diagonally before the quarry fills.",
    [["a","Previous"],["d","Next"],["x","Play"]])],
  ["compass-flip", playhouse("boards","Compass Flip",
    "Place a disc to bracket a line of rival colors. Every enclosed line flips. Most discs wins when nobody can move.",
    [["a","Previous"],["d","Next"],["x","Play"]])],
  ["citadel-race", playhouse("boards","Citadel Race",
    "March one square toward the opposite edge, capturing diagonally. Reach that edge or be the last army standing. The marked pawn moves to the bracketed square.",
    [["a","Previous"],["d","Next"],["x","Play"]])],
  ["coral-casino", playhouse("casino","Coral Casino",
    "Six rounds against a shared dealer. Stake two play chips per hand. Naturals win three. Double on your first two cards for one more card. Most chips wins.",
    [["x","Deal / Hit"],["z","Stand"],["d","Double"]])],
  ["summit-bluff", playhouse("dice","Summit Bluff",
    "Three dice per player. Bid the total count of a face at the table, raising the previous bid, or challenge it. No wilds. Loser gives up a die. Last cup wins.",
    [["a","Lower"],["d","Raise"],["w","+6"],["s","−6"],["x","Reveal / Bid"],["z","Challenge"]])],
  ["harbor-auction", playhouse("cards","Harbor Auction",
    "Bid one of your 13 ranks face down for each cargo. High bid wins. Tied highs carry the prize forward. Use every rank once and collect the most cargo.",
    [["a","Left"],["d","Right"],["x","Reveal / Bid"]])],
  ["burrow-bell", playhouse("arcade","Burrow Bell",
    "Dig to three * chimes and bring them home to H. The shade keeps hunting. Ring X to freeze it. Collect + for bonus ore.",
    [["a","Left"],["w","Up"],["s","Down"],["d","Right"],["x","Ring"]], ["time.tick"])],
  ["volt-vault", playhouse("console","Volt Vault",
    "W jumps. Stay airborne to coast forward. Grab * and exit each tower. Pulse X to disable the hovering sentry !.",
    [["a","Left"],["d","Right"],["w","Jump"],["s","Wait"],["x","Pulse"]], ["time.tick"])],
  ["comet-rally", playhouse("arcade","Comet Rally",
    "Keep racing between taps. Steer through gates, charge on +, then boost down clear straights. Avoid # debris.",
    [["a","Left"],["d","Right"],["w","Throttle"],["s","Brake"],["x","Boost"]], ["time.tick"])],
  ["morris-mill", clubGame("boards","Hotseat","Morris Mill",
    "Take turns placing three stones each. Then select your stone and slide one step along a track. Three in a row wins.",
    [["w","Up"],["a","Left"],["s","Down"],["d","Right"],["x","Play"],["z","Cancel"]])],
  ["pebble-sow", clubGame("boards","Solo","Pebble Sow",
    "Sow from the bottom row against the CPU. End in your bank to go again or in an empty pit on your side to capture the opposite pebbles. Next raises the CPU level.",
    [["a","Left"],["d","Right"],["x","Sow"],["hint","Hint −2"],["next","Next"]])],
  ["lantern-boxes", clubGame("boards","Hotseat","Lantern Boxes",
    "Cycle through open edges and light one at a time. Close the fourth side of a square to claim it and play again. One edge can earn two lanterns.",
    [["a","Prev"],["d","Next"],["x","Light"]])],
  ["twelve-bridges", clubGame("boards","Hotseat","Twelve Bridges",
    "Draw a colour, then cross a bridge of that colour, or any bridge when none matches. The bridge burns behind you, and the rival's island is off limits. A player with no bridge left loses before the next draw.",
    [["a","Prev"],["d","Next"],["x","Cross"]])],
  ["crown-crossing", clubGame("boards","Solo","Crown Crossing",
    "Move A up the court against the CPU. Walk straight or capture diagonally. Reach the far rank or block every rival pawn to win, then choose Next for a harder court.",
    [["w","Up"],["a","Left"],["s","Down"],["d","Right"],["x","Walk"],["z","Take L"],["f","Take R"],["hint","Hint −15"],["help","Help"],["next","Next"]])],
  ["orchard-eights", clubGame("cards","Solo","Orchard Eights",
    "Match the centre card by rank or active suit. Choose the next suit before playing a wild eight. Draw or pass only when blocked.",
    [["a","Left"],["d","Right"],["w","Suit"],["x","Play"],["z","Draw"]])],
  ["pyramid-sun", clubGame("cards","Solo","Pyramid Sun",
    "Take free cards totalling 13. A king clears alone. Use the visible sun card as a partner or rotate the reserve. Finish in twelve turns.",
    [["a","Left"],["d","Right"],["x","Pick"],["z","Use sun"],["w","Rotate"]])],
  ["pairs-parlor", clubGame("cards","Hotseat","Pairs Parlor",
    "Reveal two cards. Matching pairs score and earn another turn. After a miss, both players can study the cards before pressing Flip to hand over.",
    [["a","Left"],["d","Right"],["w","Up"],["s","Down"],["x","Flip"]])],
  ["crest-tricks", clubGame("cards","Solo","Crest Tricks",
    "Follow suit if you can. Hearts are trump. Take five of eight tricks to win the first match, then choose Next for a new deal.",
    [["a","Left"],["d","Right"],["x","Play"],["h","Hint −10"],["n","Next"]])],
  ["shutter-nine", clubGame("dice","Solo","Shutter Nine",
    "Move along the shutters and pick open numbers that add up to the roll. Shut the set to roll again. Closing 7, 8 and 9 switches to one die.",
    [["a","Left"],["d","Right"],["x","Pick"],["z","Shut"]])],
  ["pig-picnic", clubGame("dice","Hotseat or CPU","Pig Picnic",
    "Share the die or pick a CPU before rolling. Pack your basket to bank points or spend an acorn to shield it. Win two rounds, choosing Next between targets of 30, 35 and 40.",
    [["x","Roll"],["z","Pack"],["a","Shield"],["n","Next"],["h","Hotseat"],["c","Cautious"],["g","Greedy"],["d","Adaptive"]])],
  ["summit-dice", clubGame("dice","Solo","Summit Dice",
    "Choose the left or right die to climb its trail. Doubles climb twice. Spend a rope to use both dice on a split roll. Finished trails waste steps.",
    [["a","Left"],["d","Right"],["x","Rope"]])],
  ["fleet-five", clubGame("dice","Solo","Fleet Five",
    "Hold dice to collect a ship (6), captain (5) and crew (4). The other two dice are cargo. Bank early or take up to three rolls. Hint costs one token to open during play. Undo cannot refund Hint or Scout. Mode restarts, Next changes seed.",
    [["a","Left"],["d","Right"],["x","Hold"],["z","Roll"],["b","Bank"],
     ["t","Tack"],["s","Scout"],["r","Lock"],["c","Clear"],["u","Undo"],
     ["i","Hint"],["h","Help"],["l","Legend"],["m","Mode"],["next","Next"]])],
  ["velvet-twenty-one", clubGame("casino","Solo","Velvet Twenty-One",
    "Start with 10 fictional chips. X deals for two chips, then hits. Z stands and D doubles on two cards. Finish ahead after five hands.",
    [["x","Play"],["z","Stand"],["d","Double"]])],
  ["moon-wheel", clubGame("casino","Solo","Moon Wheel",
    "A/D cycles bet types. W/S selects a dozen, number, split or street. X spins for one fictional chip. Finish above six chips.",
    [["a","Prev"],["d","Next"],["w","Pick +"],["s","Pick -"],["x","Spin"]])],
  ["twin-banco", clubGame("casino","Solo","Twin Banco",
    "Choose Player, Bank or Tie, then X deals for one fictional chip. Bank wins on six push Bank bets. Finish above six chips.",
    [["a","Player"],["d","Bank"],["w","Tie"],["s","Stake"],["x","Deal"]])],
  ["gilded-draw", clubGame("casino","Solo","Gilded Draw",
    "X deals for one fictional chip. A/D moves, Z locks or frees the selected card, then X replaces the rest. Finish above five chips.",
    [["a","Left"],["d","Right"],["z","Hold"],["x","Play"]])],
  ["honey-run", clubGame("arcade","Solo","Honey Run",
    "Fly to different flowers to grow your pollen chain. Avoid wasps and spent blooms, then meet the hive on the top rail to bank 10 honey before dusk.",
    [["w","Up"],["a","Left"],["s","Down"],["d","Right"],["x","Hover"]], ["time.tick"])],
  ["pinwheel-pier", clubGame("arcade","Solo","Pinwheel Pier",
    "Nudge both marbles into pins for points. Pulse the flippers as the marbles reach the drain to earn two points each. Reach 16 before you run out of rounds.",
    [["a","Left"],["s","Brake"],["d","Right"],["x","Flip"]], ["time.tick"])],
  ["rain-diver", clubGame("arcade","Solo","Rain Diver",
    "Collect updrafts and dive before the rising water seals the exit. A gust crosses three rows through solid grates. Keep one gust in reserve to land.",
    [["a","Left"],["d","Right"],["s","Dive"],["w","Drift"],["x","Gust"]], ["time.tick"])],
  ["paper-comet", clubGame("console","Solo","Paper Comet",
    "Each pass starts on your first move, then glides automatically. Glide down one, dive down two or fold up one. A thermal lifts you two rows and a perch restores one fold. Reach each flag.",
    [["w","Fold"],["d","Glide"],["s","Dive"]], ["time.tick"])],
  ["crank-castle", clubGame("console","Simultaneous","Crank Castle",
    "A and D wind for Amber, J and L for Blue. Brake with S or K, use a coil with W or I. Queue X or M to catch your color's ring after the floor moves. Catch both to climb, and clear five floors before beat 45 ends.",
    [["a","A Left"],["d","A Right"],["s","A Brake"],["x","A Hook"],["w","A Coil"],
     ["j","B Left"],["l","B Right"],["k","B Brake"],["m","B Hook"],["i","B Coil"]], ["time.tick"])],
  ["glimmer-otter", clubGame("console","Solo","Glimmer Otter",
    "Bring three pearls to H in each of three rivers. Brace against currents. Press Z to dive under logs and Z again to surface. Rest on land to refill air.",
    [["w","North"],["a","West"],["s","South"],["d","East"],["x","Brace"],["z","Dive"],["wait","Wait"],["h","Hint up to 25 pts"],["u","Undo"],["n","Next"]])],
  ["night-ferryman", game("Night Ferryman",
    "Board one passenger per beat at P. Row against the current, then press X to land everyone at H. Rescue five before the river floods.",
    [...arrows,["x","Ferry"],["z","Anchor"]], ["time.tick"])],
  ["dockyard-dash", game("Dockyard Dash",
    "W or I launches both tugs. Steer around pilings, pull the tow clear and cross the dock with your barge. A uses WASD and X, B uses IJKL and M.",
    [["a","A ←"],["w","A go"],["s","A haul"],["d","A →"],["x","A burst"],
     ["j","B ←"],["i","B go"],["k","B haul"],["l","B →"],["m","B burst"]], ["time.tick"])],
  ["glass-orchard", game("Glass Orchard",
    "Take turns drafting pairs. X takes the neighbor to the right, Z the one below. On diagonals use X for down-right or Z for down-left. Reserve both seats before play for paired moves.",
    [...arrows,["x","Right"],["z","Down"],["p","Reserve seat"]], ["players"],["A · Amber","B · Blue"])],
  ["delta-works", game("Delta Works",
    "Fill both rings before water reaches the village tower. X digs brown ground or banks dark channels. S marks the dam. Move the cursor freely.",
    [...arrows,["x","Work"],["z","Wait"]])],
  ["tidal-abbey", game("Tidal Abbey",
    "Look for a switch, collect the pearl and ring the bell in each room. Return to a checkpoint with Z. Escape before the tide rises.",
    [...arrows,["x","Ring"],["z","Recall"]])],
  ["cistern-keep", game("Cistern Keep",
    "Keep all four districts supplied through 12 nights. Open or close gates with X, then press Z to end the day. Keep reserves for the last four dry nights.",
    [...arrows,["x","Gate"],["z","Night"]])],
  ["switchback", game("Switchback",
    "W starts the run. Steer with A/D and stay in low gear for bends. Press X on JUMP to clear the next gap.",
    [["a","←"],["w","Go / fast"],["s","Slow"],["d","→"],["x","Jump"]], ["time.tick"])],
  ["slipstream-sleds", game("Slipstream Sleds",
    "Hotseat: choose Coast, Draft or Boost for both riders to resolve a round. Tied drafts tuck in; trailing drafts on straights earn heat. Spend 2 heat to boost in turns. Race to 12; reset to rematch.",
    [["a","P1 Coast"],["s","P1 Draft"],["d","P1 Boost"],["j","P2 Coast"],["k","P2 Draft"],["l","P2 Boost"]])],
  ["lantern-karts", game("Lantern Karts",
    "Three laps. A uses WASD and X, B uses IJKL and M. Draft behind a rival or collect stars to charge a boost. Slow for water.",
    [["a","A ←"],["w","A fast"],["s","A slow"],["d","A →"],["x","A boost"],
     ["j","B ←"],["i","B fast"],["k","B slow"],["l","B →"],["m","B boost"]], ["time.tick"])],
  ["bellhop-peak", game("Bellhop Peak",
    "Ring all five bells. Aim with A/D before you jump, then brake with S above a narrow roof.",
    [["a","←"],["s","Brake"],["d","→"],["x","Jump"]], ["time.tick"])],
  ["drift-salvage", game("Drift Salvage",
    "Tap a direction to thrust. Coast to save fuel. Collect four crates and stop on H. Watch the next rock positions marked +.",
    [...arrows,["x","Stop"],["c","Coast"],["hint","Hint"],["help","Help"],["tick","Tick"]], ["time.tick"])],
  ["faultline", game("Faultline",
    "Dig to M and bring all three miners home to H. Avoid O and +. Collect air at T. B braces, U undoes a brace. Each hint (H) costs 25 points and forfeits Gold. Next (N) advances after rescue or retries after a loss.",
    [...arrows,["x","Wait"],["b","Brace"],["u","Undo"],["h","Hint"],["n","Next"]])],
  ["loomdeep", game("Loomdeep",
    "Step one day or run to winter’s end. Edit the highlighted instruction with ↑/↓, or send 12 letters. To duel, join as P1 then P2 before starting. Both players order each advance.",
    [["x","Day"],["z","+12"],["r","Run"],["c","Stop"],["t","Mode"],
     ["a","←"],["d","→"],["w","Op +"],["s","Op −"],["p","Join"],
     ["b","Build"],["f","Keep"],["h","Raid"],["g","Works"]], ["players","time.tick"],["Moss","Iris"])],
  ["emberhold", game("Emberhold",
    "Survive 24 days. Shift workers with X. Mine east for ore, forge bars and build a wall before day 12. Stock coal for winter. A gold gem marks ore, C coal and + food. Watch for steam at !.",
    [...arrows,["x","Shift crew"],["f","Forge"],["b","Wall"],["h","Hothouse"],["p","Wait"]])],
  ["prism-quay", game("Prism Quay",
    "Route the beam from > to O in four harbors. Move the brackets to a mirror and flip it. Try flip, up, up, flip.",
    [...arrows,["x","Flip"]])],
  ["tide-lines", game("Tide Lines",
    "Connect four after the row shifts. Use one anchor to skip the shift. Share the controls or have each player reserve a different seat before play.",
    [...arrows,["x","Drift"],["z","Anchor"],["p","Reserve seat"]], ["players"],["X · P1","O · P2"])],
  ["cairn", {...game("Cairn",
    "Play X against the CPU or toggle CPU off before building to share the board. Capture from a pile at least as high. Control a row or column for two bonus points.",
    [...arrows,["x","Build"],["z","Double"],["c","Toggle CPU"],["h","Hint −1"],["u","Undo"],["next","Next"]]), mode:"Solo or hotseat"}],
  ["rogue-fov-dungeon", game("Rogue FOV Dungeon",
    "Explore five shadowed floors with integer shadowcast sightlines. Bump foes to fight, drink potions with Z, read reveal scrolls with F, descend stairs with X, and claim the Floor 5 Amulet *.",
    [...arrows,["x","Wait / Stairs"],["z","Potion"],["f","Scroll"],["v","Difficulty"]])],
  ["sonar-hunt", game("Sonar Hunt",
    "Hunt the hidden submarine across thermal ridges with active sonar pings (X), passive hydrophone bearings (Z), and depth charges (F). Press U before turn 1 for a 2-player Ping Duel.",
    [...arrows,["x","Ping"],["f","Charge / Torpedo"],["z","Listen / Decoy"],["u","Mode"],["v","Difficulty"]], ["players"],["P1","P2"])],
  ["defender-scroll", game("Defender Scroll",
    "Patrol a wrap-around planetary sector with a live radar minimap. Shoot Landers before they abduct humanoids (H), catch falling humanoids mid-air, fire smart-bombs (Z), and jump via hyperspace (F).",
    [...arrows,["x","Laser"],["z","Smart-bomb"],["f","Hyperspace"],["p","Pause"],["v","Difficulty"]], ["time.tick"])],
  ["tempest-tunnel", game("Tempest Tunnel",
    "Ride the rim of cycling geometric tunnel webs (CIRCLE, SQUARE, V-WING). Fire bolts down lanes (X), unleash the per-wave superzapper (Z), and warp forward on wave clear.",
    [["a","Lane left"],["d","Lane right"],["x","Fire"],["z","Zapper"],["tick","Tick"],["v","Difficulty"]])],
  ["lunar-lander", game("Lunar Lander",
    "Tilt the lander (A/D) and burn the main engine (W/thrust) against gravity and gusts to land softly on scored terrain pads across three stages.",
    [["a","Tilt left"],["d","Tilt right"],["s","Level"],["w","Thrust"],["o","Coast"],["tick","Tick"],["x","Next stage"]])],
  ["snake-arena", game("Snake Arena",
    "Outmaneuver a deterministic 2-ply AI rival on a simultaneous-move 8x8 grid with tail-vacation collisions and multi-round match progression.",
    [["w","North"],["d","East"],["s","South"],["a","West"],["tick","Tick"],["x","Next round"]])],
  ["hex-tactics", game("Hex Tactics",
    "Radius-3 axial hex skirmish for two sides or a deterministic AI bot. Move infantry, archers and riders across seeded shrine, hill and forest terrain; hold the shrine three rounds or eliminate the rival squad.",
    [["end","End turn"],["bot","Computer plays B"],["reset","New match"]])],
  ["cart-runner", game("Cart Runner",
    "Fantasy-console fixed-tick endless runner with jump and slide physics, coin and boost pickups, double obstacles, speed progression, best score tracking and replay hash verification.",
    [["jump","Jump"],["slide","Slide"],["reset","Restart"]], ["time.tick"])],
]);

export function gameKey(key) {
  if (typeof key !== "string") return null;
  if (key === " " || key === "Enter") return "x";
  const arrow = ["ArrowLeft","ArrowUp","ArrowDown","ArrowRight"].indexOf(key);
  if (arrow >= 0) return arrows[arrow][0];
  // Word commands that a touch button sends as is. No keyboard event's key is
  // spelled in lower case like these, so they never shadow a typed key.
  if (["reset","tick","end","bot","jump","slide","next","hint","help","wait"].includes(key)) return key;
  return /^[a-z]$/i.test(key) ? key.toLowerCase() : null;
}

// Only sample a standard controller when this game has focus. A held button
// generates one order, even when the browser paints faster than the game.
export function gamepadEdges(pads, previous, dual) {
  const held = new Set(), events = [];
  if (!pads || typeof pads[Symbol.iterator] !== "function") return {held,events};
  const prev = previous && typeof previous.has === "function" ? previous : new Set();
  const bindings = [[14,"a","j"],[12,"w","i"],[13,"s","k"],[15,"d","l"],
    [0,"x","m"],[1,"z"],[2,"f"],[3,"b"],[4,"h"],[5,"p"]];
  let seat = 1;
  for (const pad of pads) {
    if (!pad || pad.mapping !== "standard") continue;
    const buttons = pad.buttons;
    if (!buttons || typeof buttons !== "object") continue;
    for (const binding of bindings) {
      const key = binding[seat];
      if (!key || !buttons[binding[0]]?.pressed) continue;
      held.add(key);
      if (!prev.has(key)) events.push(key);
    }
    if (!dual || ++seat > 2) break;
  }
  return {held,events};
}

export function watchControllers(surface, id, send) {
  if (!surface || typeof globalThis.navigator?.getGamepads !== "function") return () => {};
  let held = new Set(), frame = null;
  function poll() {
    frame = null;
    let pads;
    try { pads = globalThis.navigator.getGamepads(); } catch { return; }
    const state = gamepadEdges(pads,held,id === "lantern-karts" || id === "dockyard-dash" || midway.get(id)?.mode === "Simultaneous");
    held = state.held;
    for (const key of state.events) send(key);
    frame = requestAnimationFrame(poll);
  }
  const onFocus = () => {
    if (frame !== null) return;
    frame = requestAnimationFrame(poll);
  };
  const onBlur = () => {
    if (frame !== null) {
      cancelAnimationFrame(frame);
      frame = null;
    }
    held.clear();
  };
  surface.addEventListener("focus", onFocus);
  surface.addEventListener("blur", onBlur);
  return () => {
    onBlur();
    surface.removeEventListener?.("focus", onFocus);
    surface.removeEventListener?.("blur", onBlur);
  };
}

// Decorate the guest's text without reconstructing game state. Keep the
// exact characters, including blanks, for screen readers and selection.
const ranges = new Map([
  ["night-ferryman",[1,9]], ["dockyard-dash",[2,17]], ["glass-orchard",[3,7]],
  ["delta-works",[2,10]], ["tidal-abbey",[2,8]], ["cistern-keep",[2,5]],
  ["loomdeep",[2,7]], ["faultline",[1,9]], ["switchback",[1,10]], ["emberhold",[2,8]],
  ["lantern-karts",[6,14]], ["drift-salvage",[1,11]], ["bellhop-peak",[2,14]],
  ["tide-lines",[3,7]], ["cairn",[2,6]], ["prism-quay",[1,7]],
]);
export function highlightBoard(surface, id) {
  const pre = surface.querySelector(".plain-pre");
  if (!pre || !midway.has(id)) return;
  // Only the race view has track rows. Keep Help and its legend as prose.
  if (id === "lantern-karts" && !pre.textContent.startsWith("LANTERN KARTS C")) return;
  const [start,end] = ranges.get(id) ?? [-1,-1];
  const duo = id === "tide-lines" || id === "cairn";
  const colors = new Map();
  for (const [tone, chars] of [
    ["ground",".:|="], ["water","~<>"], ["rock","#O!+"],
    ["reward","*MTH"], ["player","@[]^"],
    ...(duo ? [["player","X"],["secondary","O"]] : []),
    ...(["lantern-karts","glass-orchard","dockyard-dash"].includes(id) ? [["player","Aa"],["secondary","Bb"]] : []),
    ...(id === "night-ferryman" ? [["reward","P"]] : []),
    ...(id === "tidal-abbey" ? [["reward","B>"],["secondary","o"]] : []),
    ...(id === "delta-works" ? [["reward","OV"],["water","S"]] : []),
    ...(id === "emberhold" ? [["reward","+OC"]] : []),
    ...(id === "prism-quay" ? [["reward","+"],["secondary","/\\O"]] : []),
  ]) for (const c of chars) colors.set(c,tone);
  const fragment = document.createDocumentFragment();
  const append = (tone,text)=>{
    if (!tone) { fragment.append(text); return; }
    const span = document.createElement("span");
    span.className = "midway-"+tone;
    span.textContent = text;
    fragment.append(span);
  };
  for (const [row,line] of pre.textContent.split("\n").entries()) {
    if (row) fragment.append("\n");
    if (row < start || row > end) {
      append(row===0 ? "title" : null,line);
      continue;
    }
    let run="", last;
    for (const c of line) {
      const tone = colors.get(c);
      if (run && tone !== last) { append(last,run); run=""; }
      last=tone;
      run+=c;
    }
    append(last,run);
  }
  pre.replaceChildren(fragment);
}
