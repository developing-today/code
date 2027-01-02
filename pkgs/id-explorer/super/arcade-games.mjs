// The catalog surface describes the guest. Many text guests have a dedicated
// browser renderer and touch deck. Keep the list small enough for the hotel
// shell without loading the entire player. curation.test checks both registries.
export const raceIds=Object.freeze(['summit-circuit','powder-gates','powerboat','windward','skyline-roll'])
const adapted=new Set([
  'peg-solitaire','mahjong-solitaire','hashi-bridges','set-daily','mirror-lasers',
  'traffic-jam','hex-minesweeper','mastermind','pair-paths','prism-match','word-search',
  ...raceIds,'rally','lanterns','driftline','aurora-reach','sky-courier','copper-current',
  'echo-bats','sundial-sprint','canopy-courier',
  'lights-out','eight-queens','knight-tour','fifteen-puzzle','nonogram-picross',
  'sudoku','akari-lightup','hitori','shogi',
  'tunnel-digger','chomper-maze','abyss-ledger','sokoban','rhythm-lanes','freecell',
  ...`artillery-wind asteroids backgammon basalt-borough battleship bellhop-peak berzerk-rooms
  binairo bomber-arena brass-darts bricks bridge burrow burrow-bell cairn cart-runner cave-copter cells
  centipede-trail checkers chess cistern-keep citadel-race cloud-cobbler comet-rally
  compass-flip connect-four coral-casino crank-castle craps crest-tricks crown-crossing
  defender-scroll delta-works dockyard-dash domino-docks domino-topple drift-salvage
  emberhold euchre-table farkle faultline fleet-five gilded-draw glass-orchard glimmer-otter
  go harbor-auction hearts hex-tactics honey-run ice-crown lantern-boxes lantern-karts lantern-lanes
  lantern-logic lemming-rescue light-trails loomdeep lunar-lander mancala marble-roll
  maze-race minesweeper mirror-market moon-wheel morris-mill night-ferryman orbit orbit-arcade orbit-sweep
  orchard-eights pacifism paddle-ball pairs-parlor paper-comet patience pebble-sow
  pig-picnic pinwheel-pier pipe-puzzle poker-dice prism-quay pyramid-sun quarry-four
  rain-diver reef-rush reversi ribbon-rush river-crossing rogue-fov-dungeon rune-caverns
  shikaku shutter-nine slipstream-sleds snake-arena sonar-hunt space-invaders spades
  summit-bluff summit-dice switchback tempest-tunnel tents-and-trees territory tic-tac-toe
  tidal-abbey tide-lines tide-merge tower-defense-grid trio-drop twelve-bridges twin-banco
  vault-dice velvet-twenty-one volt-vault window-tax yacht`.split(/\s+/),
  // Additional packaged.json category === "game" titles (kept explicit so unknown
  // bare terminals without catalog backing remain excluded).
  ...`anagram-arena arc-sling archivists-conspiracy axiom-blocks bastion-turn bloodline-ascent
  boids-flock brass-lantern-if bubble-keep bulls-and-cows cage-sudoku canasta chain-blobs core-arena
  cryptogram cube-drills daily-lexicon deck-delver diplomacy-at-dawn dragon-inn-door echo-spire
  eights ember-engine-idle ember-quest fillomino galley-rush gauntlet-crawl ghost-armada girder-climb gravity-slalom
  guildhall-frontier harbor-hex heirloom-bazaar horde-survival horde-vanguard joust-flap kenken
  killer-sudoku kuromasu letter-lattice lexicon-ledger loom-loop missile-command nurikabe
  orb-merge pinball-table riichi-mahjong sand-factory skyscrapers-puzzle slitherlink
  star-sector-bbs star-swarm stix-slice street-brawler stunt-bike-trials tangram tetromino-well
  twinstick-arena vaultbreak vector-tank wireworld-lab codenames
  gravity-flip hex-pulse mirror-vault signal-circuit well-plunge
  apex-chrono beat-cascade citadel-duel combo-forge hyperfold-maze starfall-barrage`.split(/\s+/),
])

// Callers also check category, namespace and route. A text title's votes,
// score and publishing tier cannot substitute for a playable interface.
export function hasArcadeControls(item) {
  const mode=String(item?.mode||item?.ui||'').toLowerCase()
  if(mode==='cli')return false
  if(mode==='gui'||mode==='form'||adapted.has(item?.id))return true
  return ['screen','canvas','html','semantic'].includes(String(item?.surface||'').toLowerCase())
}
