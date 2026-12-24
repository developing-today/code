// The catalog surface describes the guest. Many text guests have a dedicated
// browser renderer and touch deck. Keep the list small enough for the hotel
// shell without loading the entire player. curation.test checks both registries.
export const raceIds=Object.freeze(['summit-circuit','powder-gates','windward','skyline-roll'])
const adapted=new Set([
  'peg-solitaire','mahjong-solitaire','hashi-bridges','set-daily','mirror-lasers',
  'traffic-jam','hex-minesweeper','mastermind','pair-paths','prism-match','word-search',
  ...raceIds,'rally','lanterns','driftline','aurora-reach','sky-courier','copper-current',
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
])

// Callers also check category, namespace and route. A text title's votes,
// score and publishing tier cannot substitute for a playable interface.
export function hasArcadeControls(item) {
  const mode=String(item?.mode||item?.ui||'').toLowerCase()
  if(mode==='cli')return false
  if(mode==='gui'||mode==='form'||adapted.has(item?.id))return true
  return ['screen','canvas','html','semantic'].includes(String(item?.surface||'').toLowerCase())
}
