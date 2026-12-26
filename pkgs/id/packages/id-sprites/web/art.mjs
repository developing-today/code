// A small atlas of original pixel art. Coordinates and phase arithmetic use only
// integer samples on the grid. No canvas, fonts, clock, network or random state.
// Swatches line up across themes, so a game can recolor just one material ramp.
const inks = '#kslwd bcprRoyY gfvmatui BjhIVqQPxX'.replaceAll(' ', '')
function swatches(text) {
  return text.trim().split(/\s+/).map(hex => '#' + hex)
}
export const palettes = {
  grove: swatches(`
    15182f 303753 596482 9dacc2 fff9e4 48283b 905041 d8864e ffd499
    802e49 e44948 ff8837 ffc94c fff191 114844 20805b 6ab844 c4ea75
    103f60 107986 35d6bd abffee 253677 3e68ce 5bbaf8 c2eaff
    4b276d 9252b6 d497ff ffd4e7 b83377 ff7ca6`),
  ember: swatches(`
    230f25 412141 754158 bb7980 fff4cc 512130 9a3931 e66336 ffb36d
    a92834 ee3542 ff7225 ffb537 ffe784 712539 ab512a f58c40 ffd571
    432355 923559 ef6573 ffc6a6 362056 784080 bc73a8 fdd9d8
    621943 b52663 ff6792 ffd3b9 ca2457 ff8a89`),
  tide: swatches(`
    061730 103457 286987 84bcca effffd 1f3855 456776 73a191 f1d898
    952d52 e0505f ff8f62 ffc854 fff6a0 063d53 08666c 25b991 a0f6a2
    0c396d 0767a0 00bbdd 97ffef 152361 294fbd 419de3 c3edfb
    332679 7361d1 adafff f8e0ff b94086 ff92bd`),
  dusk: swatches(`
    110e30 241c4c 564b84 8b83bc fff6eb 411f4e 834176 cd6991 ffaea6
    752050 d23864 ff6d5c ffb582 fff0bf 1b2955 41528d 749bae b0e3c9
    1c366c 4064a8 72bcef c4f6ff 211e67 5746b8 9d88ff dbd4ff
    4a1f79 964bca e882ff ffd8fc b93190 ff8cc0`),
  orchid: swatches(`
    201835 51335b 936484 cf9fbb fffff5 552845 965161 d17d7d ffd1b6
    9e2454 ef3d6c ff7861 ffb464 fff188 411f62 8b3897 d56ebb f2bdea
    25455c 237473 51cec3 d4ffdb 3c347a 7760bc aa98f7 ebe3ff
    721c63 c74090 ff9cd2 ffe4ee b93076 ff7f9c`),
  frost: swatches(`
    081932 1e3a58 516f91 a2bfd8 ffffff 303655 646789 b4a5b7 f0d3c6
    663d78 d66894 fe9a94 ffcd94 fff2cf 143858 236499 59b3c6 c4f8e1
    0b4479 1984b5 55def5 c5fcff 202f71 4c65bf 97b8fa e5f2ff
    42356e 8362b3 cbb4fa ffe8fe ad5489 f6acce`),
  copper: swatches(`
    211411 473328 7d5e41 c7a877 fff4c2 482115 864328 d47939 ffc383
    792720 c63f23 f47d27 fdbb3f fff28a 3d3821 79632d bba440 f1e079
    233c3b 44644e 99b578 e5f6b1 2c3032 596059 b5b296 f1eccb
    4c2530 914737 d98554 ffe1a4 a64229 f69658`),
  moon: swatches(`
    0d1126 1c263e 37445d 71869f e3f6ff 27223f 494265 837a9c c0bbd1
    572e67 a14181 ea7992 f5bea3 fff7c0 102c43 215365 569399 afe4da
    143754 1d617b 3dbdc8 b2ffff 152865 3854a1 698add bdd9ff
    382667 6043a1 9d85e8 f7e1ff 863271 e873b8`)
}
const colors = Object.fromEntries([...inks].map((ink, index) => [ink, palettes.grove[index]]))
const W = 24
const bounce = [0, -1, -1, -1, 0, 1, 1, 1]
const wave = n => bounce[n & 7]
const wrap = (n, span = W) => (n % span + span) % span
// Stable, tile-local dithering. This also makes exported rasters deterministic.
function grain(x, y, seed = 0) {
  const bits = Math.imul(251 * x + 1301 * y + 43 * seed, 0x7feb352d)
  return (Math.imul(bits ^ (bits >>> 15), 0x846ca68b) >>> 17)
}
export const art = []
function create(name, count, ms, paint, meta = {}) {
  const [family] = name.split('/')
  const { slot = family, tags = [], ...extra } = meta
  const frames = Array.from({ length: count }, (_, n) => {
    const pixels = Array(W * W).fill('')
    function dot(x, y, ink) {
      if (x < 0 || x >= W || y < 0 || y >= W || ink === '.' || ink === ' ') return
      if (!colors[ink] && ink !== '_') throw new Error(name + ': unknown ink ' + ink)
      pixels[y * W + x] = colors[ink] || ''
    }
    function box(x, y, w, h, ink) {
      for (let j = y; j < y + h; j++)
        for (let i = x; i < x + w; i++) dot(i, j, ink)
    }
    function line(x, y, u, v, ink) {
      const d = Math.max(Math.abs(u - x), Math.abs(v - y), 1)
      for (let i = 0; i <= d; i++) dot(x + Math.round((u - x)*i/d), y + Math.round((v - y)*i/d), ink)
    }
    function oval(x, y, rx, ry, ink) {
      for (let i = -rx; i <= rx; i++)
        for (let j = -ry; j <= ry; j++)
          if (i*i/(rx + 0.36)**2 + j*j/(ry + 0.36)**2 <= 1) dot(x+i, y+j, ink)
    }
    function stamp(x, y, rows, remap = {}) {
      rows.forEach((row, j) => [...row].forEach((ink, i) => dot(x+i, y+j, remap[ink] ?? ink)))
    }
    function glint(x, y, ink = 'Y', r = 1) {
      box(x-r, y, 2*r+1, 1, ink)
      box(x, y-r, 1, 2*r+1, ink)
      dot(x, y, 'w')
    }
    paint({ dot, box, line, oval, stamp, glint }, n)
    return { ms: Array.isArray(ms) ? ms[n] : ms, pixels }
  })
  art.push({ name, slot, width: W, height: W, frames, tags: [family, ...tags], ...extra })
}

// The feet stay anchored to y=21 throughout the run cycle. Scarves and
// headwear follow different phases so the weight of the gear is visible.
for (const [style, remap] of Object.entries({
  scout: {},
  keeper: { R:'q', r:'V', o:'Q', y:'P', u:'h', i:'I', a:'B' },
  ranger: { R:'f', r:'g', o:'v', y:'m', u:'y', i:'Y' },
  pilot: { R:'j', r:'B', o:'h', y:'i', u:'m', i:'Y', a:'g' },
  magus: { R:'x', r:'V', o:'X', y:'P', u:'Q', i:'P', a:'V' }
})) {
  create('hero/' + style, 8, 110, ({ stamp, box, dot, glint }, n) => {
    const y = 4 + (n % 4 === 1 ? -1 : 0)
    for (const side of [-1, 1]) {
      const foot = 10 + side * [2,3,2,1,0,-1,-2,0][n]
      const lift = side * wave(n+2) > 0 ? 1 : 0
      stamp(foot, 18-lift, ['#k#.', '#ks#', '#bs#', '####'])
    }
    stamp(5,y+9,['..#######...', '.#kslsstk#..', '#kkuyytkt#..', '#ssksksttk#.', '.#kbyybb##..', '.########...'],remap)
    stamp(16,y+10+wave(n),['.##.', '#lt#', '#cu#', '.##.'],remap)
    for (let x=1;x<12;x++) {
      const t=y+10+wave(x+n)+(x>6 ? 0 : 1)
      box(x,t,1,3,remap.r || 'r')
      box(x,t,1,2,remap.R || 'R')
      dot(x,t,remap.o || 'o')
    }
    stamp(6,y+8,['.#oooooyyR#', '#oRRRRRRrr#', '.#rrrooo##.', '..###rr#...'],remap)
    stamp(4,y,[
      '....########...',
      '..##ooyyyyoo##.',
      '.#oyYyoRRRRRRo#',
      '.#yoRr######RR#',
      '#oRr#atuiiiit##',
      '#oR##auwaaaau##',
      '#oRk#aauuaaua##',
      '.#r##aataaaat#.',
      '..#rr#######r#.',
      '...##rrRRrr##..'
    ],remap)
    if (style === 'keeper') stamp(4,y-2,['#....##.....#', '#y#.#YY#..#y#', '.#y#oyyo##y#.', '..#oyyyyyy#..', '...##u###....'])
    if (style === 'ranger') stamp(2,y-2,['..#mvv##......','...#vfmm#.....', '....##ff#####.', '.....#vmvvvff#', '....#vffgggggg###', '...#f###########.'])
    if (style === 'pilot') stamp(5,y-1,['...########.', '..#wsllsssk#', '.#wllsss##sk#', '#lss####yy###', '#sk#.......#k#'])
    if (style === 'magus') {
      stamp(2,y-3,['..........####','........##QqV#', '.......#QqqV#.', '.....##QqqqV##', '....#QqqVqVVVV#', '..##yyoooyyyyyy##', '##qqqqVVVVVVqqqqq##','..###############..'])
      glint(19,y-1,'y',1)
    }
    if (style === 'scout') stamp(4,y-2,['.##...','.#cy#.', '..#oy#','...#oo#'])
    stamp(4+wave(n),y+9-wave(n),['.###.', '#slsk', '#ktuk', '.#ck#', '..##.'],remap)
  }, { tags:['runner','walk','scarf',style], ...(style !== 'scout' ? {variantOf:'hero/scout'} : {}) })
}

// Common bounding box, varied gaits. Each critter has one painted pose,
// layered with procedural tails, wings, fins, paws or thrusters.
const critters = {
  fox: [
    '.##........##..', '.#o#......#o#..', '.#cY##..##Yc#..',
    '.#booyyyyoob#..', '.#oyoooooooc#..', '.#oo##ooo##o#..',
    '.#oY##oyo##Y#..', '..#wpp###pw#...', '...##wwwww#....',
    '..#oc#ppp#o#...', '..#obb#p#bo#...', '...########....'
  ],
  cat: [
    '.#.........#...', '.##.......##...', '.#Q#.....#Q#...',
    '.#qX#####Xq#...', '.#VVqVqVqVV#...', '#qQqqqqqqqqq#..',
    '#qq#i#qq#i#q#..', '#VqqqQXQqqqV#..', '.##VQwwQVV##...',
    '..#yyoYoyy#....', '..#qVVwqVq#....', '...#######.....'
  ],
  frog: [
    '..###....###...', '.#mvm#..#mvm#..', '.#w#w####w#w#..',
    '.#w#wvvvfw#w#..', '#fvvvmvvmvvvf#.', '#vXXvvvvvvXXv#.',
    '.#mv######vm#..', '.#fmpwwwwpmf#..', '#vv#pYYYYp#vv#.',
    '.##f#pppp#f##..', '...########....'
  ],
  rabbit: [
    '..###..###.....', '.#wPw##wPw#....', '.#wXw##wXw#....', '.#lXw##wXl#....',
    '..#lw##wl#.....', '..#wwwwww##....', '.#wwwwwwwww#...', '.#ww#wwww#w#...',
    '.#wP#wXXw#P#...', '.#lwwwwwwww#...', '..##lllll##....', '..#wl#ww#lw#...',
    '...########....'
  ],
  bear: [
    '.###......###..', '#cbc######cbc#.', '#bdcbbccbbdbd#.',
    '.#bccycccccb#..', '.#b#cccccc#b#..', '.#b#cppppc#b#..',
    '.#bcpp##ppcb#..', '.#dbcpddpcbd#..', '..#dbccccbd#...',
    '..#bbyyyobb#...', '.#bc#pppp#cb#..', '.#db#pccp#bd#..',
    '..##########...'
  ],
  turtle: [
    '...######......', '..#fmvffv##....', '.#vmvggvgfv###.',
    '#vfgggggf#vmmv#', '#ggvfvvff#vv#w#', '#gfgffggf#vmvv#',
    '#ymvvmmmmY#pp#.', '.#cooyyyoc###..', '..########.....'
  ],
  bee: [
    '...#.....#.....', '....#...#......', '..########.....',
    '.#yy#yy#yY##...', '#oyk#oyk#yyy#..', '#oyk#oyk#y#y#..',
    '.#ck#ock#yXX#..', '..#b#obk#oo#...', '...########....'
  ],
  bat: [
    '...#......#....', '...##....##....', '...#q####q#....',
    '...#VqQQqV#....', '..#qXqqqqXq#...', '..#VYYVVYYV#...',
    '...#VVwwVV#....', '....#qVVq#.....', '.....####......'
  ],
  bird: [
    '......##.##....', '.....#uuut#....', '....#iuittt#...',
    '..##uuiii#t#...', '.#tuutiii#iy##.', '#tuatttiiiiYyo#',
    '.#taattiii####.', '..##aattii#....', '....######.....'
  ],
  fish: [
    '......###......', '....##tytt#....', '..##uuuuuut##..',
    '.#ttiiuiiuiiu#.', '#uuiuttuuui#w#.', '.#atuuuiiuiii#.',
    '..##attttti##..', '....##yy###....', '......##.......'
  ],
  jelly: [
    '....#####......', '..##QPPQQ##....', '.#QPwwQQQQq#...',
    '.#QwQQQqQQq#...', '#QqQQqqqQqqq#..', '#QQ#wQQQQ#wQ#..',
    '#Qq##QQQQ##q#..', '#qXXqqqqqqXX#..', '.#QqQQqqQQq#...',
    '..##..##..##...'
  ],
  crab: [
    '.###......###..', '.#w#......#w#..', '.#w########w#..',
    '.#oooyyyyoRo#..', '#RooooyyooooR#.', '#Royo####oyoR#.',
    '.#RRRooooRRR#..', '..##########...'
  ],
  slime: [
    '.....###.......', '....#iuu#......', '...#iiuuu##....', '..#iwiuuuut#...',
    '.#iuiuuuuuut#..', '.#uu#uuuu#ut#..', '#uuu#uuuu#uut#.', '#tuuuuuuuuuut#.',
    '.#tttttttttt#..', '..##########...'
  ],
  bot: [
    '......#y#......', '...####k####...', '..#wllwwllls#..', '.#sl#######ls#.',
    '.#ks#auuau#sk#.', '.#ks#auaau#sk#.', '..#s#######s#..', '...##ssss##....',
    '...#ssyyssk#...', '..#sk#oR#ksk#..', '...########....'
  ]
}
for (const [species, pose] of Object.entries(critters)) {
  create('creature/'+species, 8, 120, ({ line, stamp, box, oval, dot }, n) => {
    const flies = ['bee','bat','bird','fish','jelly','bot'].includes(species)
    const step = species === 'frog' || species === 'slime' ? [0,0,-2,-4,-4,-2,0,0][n] : n % 4 === 2 ? -1 : 0
    const y = (flies ? 16 + wave(n) : 20 + step) - pose.length
    if (species === 'fox' || species === 'cat') {
      const f = species === 'fox'
      for (let i=0;i<6;i++) {
        const x=6-Math.min(i,3), j=y+pose.length-i-3+wave(n+i)
        const r=f?2:1
        oval(x,j,r+1,r+1,'#')
        oval(x,j,r,r,f ? i>3?'w':'o' : i>3?'Q':'q')
      }
    }
    if (['bee','bat','bird'].includes(species)) for (const s of [-1,1]) {
      const k=species==='bee', r=species==='bat'
      const a=y+(r ? 5 : 2)+wave(2*n)*3
      const cx=11+s*(k?4:7)
      oval(cx,a,k?3:4,3,'#')
      oval(cx,a,k?2:3,2,k?'i':r?'q':'u')
      line(cx-s,a+2,cx+s*2,a+1,k?'w':r?'V':'a')
      if (r) stamp(cx-2,a-4,['#..#.', '#q#q#', '.#q#.', '.....'])
    }
    if (species==='fish') stamp(2,y+2+wave(n),['##..', '#u##', '.#tu', '.#au', '#t##', '##..'])
    if (species==='jelly') for (let k=0;k<4;k++)
      for (let t=0;t<5;t++) {
        const x=7+k*3+wave(n+k+t), j=y+9+t
        box(x-1,j,3,1,'V')
        box(x,j,1,1,'Q')
      }
    if (species==='crab') for (const x of [0,18]) stamp(x,y+wave(n+x),['.#..#.', '#o##o#', '#RooR#', '.#RR#.', '..##..'])
    if (species==='bot') for (const x of [7,14]) stamp(x,y+10,['#t#','.u.',n%2?'.i.':'...'])
    if (!flies && species!=='slime') for (const s of [-1,1]) {
      const x = 10+s*3+wave(n)*s
      const j = y+pose.length-2-(wave(n+2)*s>0?1:0)
      stamp(x,j,['#k#.', '#sk#', '####'])
    }
    stamp(5,y,pose)
    if (species==='slime') box(9, y+8, 5, 1, n%2?'a':'t')
    if (species==='bot') dot(12,y,n<4?'y':'R')
  }, { tags:[species,'companion'] })
}

// Each mask bit advertises a connected side. NESW = 1,2,4,8.
// Non-connected sides have bevels and a contact shadow. A connected edge
// is filled all the way to the next tile. No per-cell gutters are needed.
const terrain = {
  grass: 'gfvm', moss: 'agft', dune: 'bcpy', frost: 'BhIi', rock: 'kslw',
  basalt: '#ksl', crystal: 'VqQP', water: 'atui', lava: 'rRoy'
}
for (const [material, ramp] of Object.entries(terrain)) {
  const liquid = ['water','lava'].includes(material)
  for (let mask=0;mask<16;mask++) create('terrain/'+material+'-'+mask, liquid ? 4 : 1, 180, ({ dot }, n) => {
    for (let y=0;y<W;y++) for (let x=0;x<W;x++) {
      const top = mask&1 ? W : y
      const east = mask&2 ? W : W-1-x
      const south = mask&4 ? W : W-1-y
      const west = mask&8 ? W : x
      const minX = Math.min(east,west), minY = Math.min(top,south)
      const edge = Math.min(minX,minY,minX+minY-2)
      if (edge<0) continue
      const h = grain(x,y,7)
      let ink = ramp[1]
      if (liquid) {
        const u = wrap(x+n*2,8), v = wrap(y + wave(x+n*2),8)
        if (v===3) ink = ramp[2]
        if (v===4 && u<3) ink = ramp[3]
        if (v===6 && u>4) ink = ramp[0]
      } else if (['rock','basalt'].includes(material)) {
        // Four courses of brick, with alternating half-brick offsets.
        const u=wrap(x+(y%12>=6 ? 6:0),12)
        if (y%6===0 || !u) ink=ramp[0]
        else if (y%6===1 || u===1 || h%24===1) ink=ramp[2]
      } else if (material==='frost' || material==='crystal') {
        ink = ramp[(x+y)%12<4 || ((x+y)%12===6) ? 2 : 1]
        if (h%81===0) ink=ramp[3]
      } else {
        const a = wrap(x+2*y,12)
        if (h%11===0 || (a<3 && y%7===0)) ink=ramp[2]
        if (h%37===0) ink=ramp[3]
        if (h%23===0) ink=ramp[0]
      }
      if (edge===0) ink = ramp[0]
      else if (edge===1 && south>1 && east>1) ink=ramp[3]
      else if (edge===1 || south===2) ink=liquid?ramp[2]:ramp[0]
      else if (edge===2 && top<4) ink=ramp[2]
      dot(x,y,ink)
    }
  }, { slot:'terrain-'+mask, tags:[material,'autotile'], tileset:material, mask })
}

for (const [material, ramp] of Object.entries({ boardwalk:'dbcp', road:'ksly', rail:'dbsl', conduit:'Bati' })) {
  for (let mask=0;mask<16;mask++) create('path/'+material+'-'+mask,1,200,({dot}) => {
    for (let y=0;y<W;y++) for (let x=0;x<W;x++) {
      const u=Math.max(x-12,11-x), v=Math.max(y-12,11-y)
      const col = (mask & (y<12?1:4)) !== 0, row = (mask & (x<12?8:2)) !== 0
      const d=Math.min(col?u:W,row?v:W,Math.max(u,v))
      if (d>5) continue
      const k=(col && d===u || !row && v>u) ? y : x
      let a=d===5 ? 0 : d===4 ? 2 : 1
      if (material==='road' && d===0 && k%8<4) a=3
      if (material==='boardwalk' && d<5) a=k%4===0?0:k%4===1?3:2
      if (material==='rail') {
        if (d===3 || d===2) a=d===3?2:3
        else if (k%4===0) continue
        else a=k%4===1?0:1
      }
      if (material==='conduit' && d<4) a=d===0?3:d===1?2:1
      dot(x,y,ramp[a])
    }
  }, { slot:'path-'+mask, tags:[material,'autotile','overlay'],tileset:material,mask })
}

// All periods divide 24. Patterns can be repeated by the renderer with
// integer offsets. Animated patterns also have a whole number of phases.
const fills = {
  checker:(x,y) => ((x>>2)+(y>>2))%2 ? 'h':'B',
  herringbone:(x,y) => (y+Math.abs(x%12-6))%6<2 ? 'm':'g',
  circuit:(x,y) => x%12===6 && y%12===6 ? 'i': x%12===6 || y%12===6 ? 't': (x+y)%8===3 ? 'a':'#',
  gingham:(x,y) => 'wXx'[(x%8<4?1:0)+(y%8<4?1:0)],
  plaid:(x,y) => y%12===0 || x%12===0 ? 'y': 'gtk'[(x%12<5?1:0)+(y%12<5?1:0)],
  scales:(x,y) => (y+Math.round((x%8-4)**2/6))%6===0 ? 'u':'a',
  diamonds:(x,y) => (Math.abs(x%8-4)+Math.abs(y%8-4))%4===0 ? 'Q':'V',
  confetti:(x,y) => grain(x,y)%7 ? 'k':'yoiQvm'[grain(x,y,3)%6],
  tartan:(x,y) => x%12===8 || y%12===8 ? 'c': (x%12<5)!==(y%12<5) ? 'r': (x+y)%2?'R':'r',
  basket:(x,y) => (Math.floor(x/4)+Math.floor(y/4))%2 ? 'dbcp'[x%4]:'dbcp'[y%4],
  lace:(x,y) => (Math.abs(x%12-6)*Math.abs(y%12-6))%6===1?'w':'q',
  halftone:(x,y) => (x%6-3)**2+(y%6-3)**2<6?'o':'d',
  stardust:(x,y,n) => grain(x,y,2)%25===0 || (x===5 && y===9) ? 'sliw'[wrap(n+x,4)]:'#',
  stripes:(x,y,n) => 'RRooyyoo'[wrap(x+y-n,8)],
  surf:(x,y,n) => 'atuiut'[wrap(y+wave(x+n),6)],
  pulse:(x,y,n) => 'VqQPQqVV'[wrap(Math.abs(x%12-6)+Math.abs(y%12-6)-n,8)],
  marquee:(x,y,n) => (x%3 || y%3)?'#':'bcoYYocb'[wrap(x+y-n,8)],
  vellum:(x,y) => grain(x,y,8)%13===2?'p':(x*y)%47===1?'Y':'w',
  grid:(x,y) => x%8===0 || y%8===0 ? 't' : 'a',
  stars:(x,y) => (x%12===6 && y%12===6)?'w':Math.abs(x%12-6)*Math.abs(y%12-6)===0 && Math.abs(x%12-6)+Math.abs(y%12-6)<3 ? 'y':'V'
}
for (const [key, fill] of Object.entries(fills)) create('pattern/'+key, fill.length===3?8:1, 140, ({dot},n) => {
  for(let y=0; y<W; y++) for(let x=0; x<W; x++) dot(x,y,fill(x,y,n))
}, {tags:['seamless','repeat',key]})

// Orchard and settlement scenery.
const crowns = {
  oak:'gfvm', plum:'VqQP', maple:'rRoy', birch:'gfmy',
  pine:'agft', cedar:'gfvm', fir:'Btui', willow:'gtum', cherry:'rxXP'
}
for (const [kind, ramp] of Object.entries(crowns)) {
  create('tree/'+kind,4,240,({stamp, box, line, oval, dot},n)=>{
    const sway=wave(2*n), fir=['pine','cedar','fir'].includes(kind)
    stamp(6,11,['....#cb#....','.#..#cb#..#.','.#b##cb#.#b#','..#b#cb##b#.','...#bcbdb#..','....#cb##...','....#cb#....','...#ccb#....','..#ccbbd#...','.#cbbdbbb#..','###########.'],kind==='birch'?{b:'l',c:'w',d:'k'}:{})
    if (fir) {
      for (let t=2; t>=0; t--) {
        const cx=11+(t===0?sway:0)
        for (let y=0; y<=6+t; y++) {
          const r=Math.floor(y*0.85), row=1+4*t+y
          box(cx-r-1,row,r*2+3,1,'#')
          if (y>0 && y<6+t) for (let x=-r; x<=r; x++) dot(cx+x,row,ramp[y===6+t-1 || x>r-2?0:x===-r ? 3:x<1 && grain(x,y)%3 ? 2:1])
        }
      }
    } else {
      for (const [x,y,r] of [[7,10,5],[16,10,5],[11,12,4],[9,7,5],[14,6,4],[11,5,4]]) {
        const cx=x+(y<=7?sway:0)
        oval(cx,y,r,r,'#')
        oval(cx,y,r-1,r-1,ramp[0])
        oval(cx-1,y-1,r-2,r-2,ramp[1])
        for(let dx=-r+1;dx<r;dx++) for(let dy=-r+1;dy<r;dy++) {
          if(dx*dx+dy*dy>=r*r-2) continue
          const h=grain(dx+x,dy+y,3)%12
          if(h<6 && dx+dy<0) dot(cx+dx,y+dy,ramp[h===0?3:2])
          if(h===6 && dx+dy>0) dot(cx+dx,y+dy,ramp[1])
        }
      }
      if(kind==='willow') for(const x of [3,5,8,16,18,20]) {
        const t=13+grain(x,4)%6
        line(x,10,x+sway,t,'t')
        line(x,11,x+sway,t-2,'u')
      }
      if(kind==='cherry' || kind==='plum') for(const x of [3,17]) dot(x+sway,12+(2*n+x)%8,ramp[3])
    }
  }, {tags:[kind,'forest','foliage']})
}

for(const [crop, ramp] of Object.entries({
  wheat:'bcmy', corn:'gfvy', berry:'gfRx', sunflower:'gfyo', rose:'gfrR',
  lavender:'gfqQ', mushroom:'dcRw', clover:'gfvm', carrot:'gfoy', cactus:'gfvm'
})) {
  create('crop/'+crop,4,260,({box, dot, oval, line, stamp},n)=>{
    oval(11,19,9,3,'d')
    oval(11,18,8,2,'b')
    for (let x=5;x<=18;x+=3) dot(x,18+(x%2),'c')
    for (const [x,y] of [[6,11],[17,9],[11,5]]) {
      const u=x+wave(2*n+x)
      if (crop==='mushroom') {
        stamp(u-4,y+3, ['..####..','.#RwoR#.','#oRRRwo#','#wRRRRo#','########','..#wp#..','..#pp#..','..####..'])
        continue
      }
      if(crop==='cactus') {
        oval(u,y+3,2,4,'g')
        box(u-2,y+3,5,16-y,'g')
        box(u-1,y+1,2,16-y,'v')
        dot(u,y,'m')
        dot(u+1,y+3,'m')
        continue
      }
      line(x,18,u,y,ramp[0])
      line(x+1,18,u+1,y,ramp[1])
      for (let i=0;i<2;i++) {
        const dx=i?2:-2
        oval(x+dx,15-i*3,2,1,ramp[1])
        dot(x+dx,14-i*3,'m')
      }
      if(crop==='wheat' || crop==='lavender' || crop==='corn') {
        for(let j=0;j<6;j++) box(u+(j%2?0:-1),y+j,2,1,ramp[2+j%2])
      } else if(crop==='carrot') {
        oval(x,17,2,2,ramp[2])
        box(x-1,15,3,1,ramp[3])
      } else {
        oval(u,y+1,3,3,ramp[0])
        oval(u,y+1,2,2,ramp[2])
        oval(u,y+1,1,1,ramp[3])
        dot(u-1,y,'Y')
      }
    }
  }, {tags:['farm',crop,'garden']})
}

for (const [kind, roof] of Object.entries({
  cottage:'rRoy',mill:'agfv',inn:'rRcY',market:'BjhI',tower:'kslw',
  observatory:'VqQP',workshop:'dbcp',shrine:'atui',bakery:'rxXP',lodge:'gfvm'
})) {
  create('building/'+kind,8,150,({box,dot,line,oval,stamp,glint},n)=>{
    const edge = ['mill','tower'].includes(kind)?6:4, w=24-2*edge
    const roofY=kind==='tower'?6:10
    box(edge,roofY,w,22-roofY,'#')
    box(edge+1,roofY+1,w-2,20-roofY,kind==='tower'?'s':'p')
    box(edge+1,roofY+1,2,20-roofY,'b')
    box(21-edge,roofY+1,2,20-roofY,'d')
    box(edge+1,roofY+1,w-2,2,'c')
    box(edge+1,20,w-2,1,'b')
    stamp(9,14,['.####.','#dccc#','#dbcb#','#dbcb#','#dbby#','#dbbd#','#dbbd#','######'])
    if (edge===4) for(const x of [5,15]) stamp(x,14,['####','#yY#','#oY#','####','bbbb'])
    if(['cottage','bakery','workshop','inn'].includes(kind)) {
      box(15,4,4,6,'#')
      box(16,4,2,6,'b')
      box(14,3,6,2,'#')
      box(15,3,4,1,'c')
      dot(16+wave(n),2,'s')
      dot(17+wave(n+1),1,'l')
      dot(18+wave(n+2),0,'s')
    }
    const e=edge-2
    if(kind==='tower') {
      box(e,5,24-2*e,4,'#')
      box(e+1,6,22-2*e,2,'s')
      for (let x=e;x<20;x+=4) {
        box(x,3,3,3,'#')
        box(x+1,4,1,3,'l')
      }
      stamp(10,9,['.##.','#YY#','#oy#','####'])
      box(11,0,1,6,'#')
      for(let x=0;x<6;x++) box(12+x,1+wave(x+n),1,2,x<3?'R':'y')
    } else if(kind==='observatory') {
      oval(11,10,9,7,'#')
      oval(11,10,8,6,'V')
      oval(10,9,6,5,'q')
      oval(8,8,2,2,'Q')
      box(3,11,17,2,'k')
      line(12,9,19,3,'#')
      line(13,9,20,3,'l')
      line(14,9,21,3,'#')
      oval(20,3,2,2,'#')
      dot(20,3,'i')
      if(n===1 || n===2) glint(4,5,'Q')
    } else {
      for(let y=0;y<=8;y++) {
        const k=1+Math.floor((11-e)*y/8)
        box(12-k,roofY-7+y,2*k,1,'#')
        if (y>0 && y<8) {
          box(13-k,roofY-7+y,2*k-2,1,roof[y%2?1:0])
          box(13-k,roofY-7+y,k-1,1,roof[y%2?2:1])
          dot(13-k,roofY-7+y,roof[3])
        }
      }
    }
    if(kind==='mill') {
      for (const a of [0,2,4,6]) {
        const dx=[0,4,6,4,0,-4,-6,-4][(n+a)&7],dy=[-6,-4,0,4,6,4,0,-4][(n+a)&7]
        line(11,9,11+dx,9+dy,'d')
        line(11+dx/2,9+dy/2,11+dx,9+dy,'Y')
        line(12+dx/2,9+dy/2,12+dx,9+dy,'w')
      }
      oval(11,9,1,1,'d')
    }
    if(kind==='bakery' || kind==='market') for(let i=0;i<10;i++) {
      box(2+i*2,10,2,4,'#')
      const hem=wave(n+i)===1?1:0
      box(2+i*2,10,2,2+hem,i%2?'w':roof[1])
      box(2+i*2,12+hem,2,1,i%2?'p':roof[0])
    }
    if(kind==='shrine' || kind==='lodge' || kind==='inn') {
      box(11,0,1,5,'#')
      for(let x=0;x<6;x++) box(12+x,1+wave(x+n),1,2,roof[2])
    }
    if(kind==='workshop') {
      oval(11,9,3,3,'#')
      oval(11,9,2,2,'l')
      line(11-wave(n),9-wave(n+2),11+wave(n),9+wave(n+2),'k')
    }
    if(n===7 && edge===4) dot(7,15,'w')
    if(kind==='tower') dot(11,10,n===7?'w':'y')
  },{tags:['village','architecture',kind]})
}

for(const [kind, shape] of Object.entries({
  airship:[
    '......##########.....','....##yyYYYyyooo##...','...#yoYwoyooorRRRo#..','..#oRyYyooyyoRrrRRo#.',
    '##RoRoyoRooyoRrrRoRo#','#uRoRoyoRoyoRRrrRrRo#','#uRrrrrRrrRRrrrrrRR#.',
    '##.##rrrrrrrrrrrr##..','.....############....','.......#.....#.......',
    '......#k#####k#......','......#bcycucb#......','.......#bbbbd#.......','........#####........'
  ],
  skiff:[
    '..........#..........','.........#b#.........','........#wb##........','.......#wwb#w##......',
    '......#YYwb#www#.....','.....#oyYwb#Yww#.....','....#ooyYwb#YYww#....','...########.######...',
    '..........b..........','##......##b##.....###','#c################cb#','.#cbbbccccccccccbbb#.',
    '..#dbboobboobboobb#..','...##ddddddddddd##...','.....###########.....'
  ],
  shuttle:[
    '.......##............','.......#i##..........','.......#huu##........','..##...#Bhuuu##......',
    '.#lw###########......','.#sllsskklllwtit##...','##slsllwwlws#atiit##.','#btkk#uy##ss#######s#',
    '##slsllwwllsyyyyyys#.', '.#ls##########ss###..','..##...#Bhuuu###.....','.......#huu###.......',
    '.......#i##..........','.......##............'
  ],
  rocket:[
    '.........##..........','........#oR#.........','.......#yoRR#........','.......#oRRr#........',
    '......#wwllss#.......','......#w####s#.......','......#w#iukl#.......','......#l#takl#.......',
    '......#l####s#.......','.....##wwllss##......','....#o#RRooRR#R#.....','...#oR#wwllss#rR#....',
    '...#Rr########rr#....','...##..#kskk#..##....','.......######........'
  ],
  saucer:[
    '........#####........','......##uiiuu##......','.....#tiwwiuuut#.....','.....#tuuuuuuut#.....',
    '....#############....','..##ssllwwllssssk##..','.#QqQqqqVVqqQQqVqqq#.',
    '#lluykkyykkyykkuyslk#','.##sssssssssssskk##..','...###############...','.......#uuuuuu#......',
    '........######.......'
  ],
  rover:[
    '.........##..........','..##....#oo##........','..#k#..#R##oR#.......','...#k###R#i#oR#......',
    '.###kk##R#ti#oR#.....','#llssll#R####RR####..','#skslll#ooRRRoooooR#.',
    '#k#kaaa#rrRrrRRrryR#.','#kk####ksllkkkkkkks#.','####################.',
    '..#kkks#......#kkks#.','..#klsk#......#klsk#.','..#kskk#......#kskk#.','...####........####..'
  ],
  tram:[
    '....##########.......','...#lsssssssssk#.....','..###############....',
    '.#hihhhhihhhihhhh##..','.#i##hh##hh##hh###h#.','.#j#u#j#u#j#u#j#iu#j#',
    '.#j#t#j#t#j#t#j#tu#j#','.#j###j###j###j###jj#','.#ByyyyyyyyyyyyyyyyB#',
    '.#BBBBBBBBBBBBBBBByB#','.###################.','..##ssk#......##ssk#.',
    '...####........####..'
  ]
})) {
  create('vehicle/'+kind,8,120,({stamp,box,dot,line},n)=>{
    const ground=['rover','tram'].includes(kind)
    const y=(ground?22:18)-shape.length+(ground?0:wave(n))
    if(kind==='skiff') for(let i=0;i<20;i++) dot(i+2,19+wave(i+n),'u')
    if(kind==='shuttle') box(0,y+6,4,3,'o')
    if(kind==='rocket') for(let i=0;i<4;i++) box(9+i,y+15,1,3+wave(i+n*2),i===0||i===3?'o':'Y')
    if(kind==='airship') line(1,y+4+wave(2*n)*2,1,y+5-wave(2*n)*2,'s')
    if(kind==='saucer') for(const i of [0,1,2]) dot(9+i*3,y+12+(n+i*2)%4,'u')
    stamp(1,y,shape)
    if(kind==='shuttle') dot(0,y+7,n%2?'y':'Y')
    if(ground) for(const x of [5,17]) dot(x+wave(n*2),20+wave(n*2+2),'w')
  }, {tags:[kind,'travel','transport']})
}

const loot = {
  heart:['..###...###..','.#XoR#.#XoR#.','#XPXXR#XoRRr#','#XwXRRRRRRRr#','#XRRRRRRRRrr#','.#RRRRRRRrr#.','..#RRRRRrr#..','...#RRRrr#...','....#Rrr#....','.....#r#.....','......#......'],
  star:['......#......','.....#Y#.....','.....#Y#.....','....#wYy#....','####YYYYy####','#YYwYYYYyyyo#','.#YwYYyyyyc#.','..#YYyyyyo#..','...#yyyyy#...','..#Yyocooy#..','..#oc#.#co#..','..##.....##..'],
  crystal:['.....###.....','....#Yiu#....','...#Ywiuu#...','..#iwiuuut#..','.#iwiuuuat#..','.#iiuuuuat#..','.#iuuuutat#..','..#iuttat#...','...#utaa#....','....#ta#.....','.....##......'],
  diamond:['..#########..','.#iwwiuiiut#.','#wiiiuigiuua#','#############','.#jhhuiuuuB#.','..#jhhuuuB#..','...#BhhuB#...','....#Bhu#....','.....#B#.....','......#......'],
  apple:['.......#vg#..','.....#b#gf#..','..####b###...','.#XoRRrRRo#..','#XwXRRRRRRr#.','#XXRRRRRRRr#.','#RRRRRRRRrr#.','.#RRRRRRrr#..','..#RrrrRr#...','...##..##....'],
  pear:['.......##....','.....##b#....','....#vvv#....','...#mvfv#....','...#mvvvf#...','..#mYvvvf#...','.#mYvvvfff#..','.#mvvvffff#..','.#vvvffffg#..','..#ffffgg#...','...######....'],
  potion:['....#####....','....#cbc#....','...##bbb##...','...#iiuut#...','....#iut#....','...#iuuut#...','..#iwwuutt#..','.#iwQQqqqqV#.','.#iQQqqqVQV#.','.#QQwqqqqVV#.','..#QqqVqVV#..','...#######...'],
  flask:['....#####....','....#lll#....','...##sss##...','...#wwaai#...','....#iat#....','....#iat#....','..##iiaat##..','.#iwiuuiuat#.','#iwmmmmvvvvf#','#iivvvmvvvff#','#tuvvvffvffg#','.###########.'],
  key:['....#####....','...#YYwyy#...','..#Yy###yc#..','..#Yy#.#yo#..','..#yy###oc#..','...#yyooo#...','....#yo##....','....#yo#.....','....#yo###...','....#yyyo#...','....#yo###...','....#yyo#....','....#####....'],
  book:['..#########..','.#wwwwlllc#..','#bhhhhhhhj#..','#bhYyyyYhj#..','#bhyhjhyhj#..','#bhyjYjyhj#..','#bhyhjhyhj#..','#bhYyyyYhj#..','#bjjjjjjjB#..','#bcbbbbbbd#..','.####RR###...','.....#r#.....'],
  scroll:['..##########.','.#YYYYYYYYyc#','.##pwwwpp##c#','..#pbbbbw###.','..#pwwwwp#...','..#pbcbbp#...','..#pwwwwp#...','..#pbbccp#...','..#pwwwwp#...','.#########...','#Yyyyyyyp#...','.########....'],
  chest:['..#########..','.#ccycccYcc#.','#cbbBybbBybc#','#bdboybboybd#','#############','#cyyyYYYyyyc#','#dbbo#k#obby#','#dbbo#y#obbd#','#dbybbbbbbyd#','#bcbbbbbbbbb#','#############'],
  shell:['....#####....','..##wPPPX##..','.#PwXXXXXXx#.','#PpXxXXXxXpx#','#PxPpXXXpXpx#','#XxXpXxXpXxx#','.#XxXpxpXxx#.','..#Xxxpxxx#..','...#xXXXx#...','...#PPPXx#...','....#####....'],
  egg:['.....###.....','....#www#....','...#wwmww#...','...#wmvmw#...','..#wwwwwwl#..','..#vwwwwfl#..','.#wmwwvvmll#.','.#wwmvvvwwl#.','.#lwwmwwwwl#.','..#llwwlll#..','...#######...'],
  leaf:['..........##.','........##m#.','.....###mmv#.','...##mmvmvf#.','..#mmvvmvvf#.','.#mmvvmvvvg#.','.#mvvmyvvf#..','.#vvmyvvfg#..','.#vmyvffg#...','..#mffgg#....','.#g#####.....','#g#..........'],
  ore:['.....###.....','...##lss#....','..#wlssk#....','.##llkkks##..','#llsslyyysk#.','#sskkiYookk#.','#syyskoo#sk#.','#kookk##kkk#.','.##########..'],
  bread:['........###..','......##pYy#.','....##pcooy#.', '..##yccooyy#.', '.#Yypcooyyc#.', '#Yyypooyyc#..','#pyocooyc#...','#coooycc#....','.######......'],
  fish:['......#......','....##u##..#.', '..##uiiuu##u#','.#uiiwiuuuut#','#ui#uiuuuttt#','#ttiitttat#u#','.##ttaat#.#t#','...#####...##'],
  moon:['....######...','...#Yyycc#...','..#Yyo###....','.#Yyo#.......','.#Yyc#.......','.#Yyc#.......','.#Yyyc#....#.','..#Yyyc####y#','...#Yyyyyyyc#','....#oyyyoc#.','.....#####...'],
  bolt:['......######.','.....#Ywyy#..','....#Ywyy#...','...#Ywyy#....','..#Ywyyyyy##.','.#YYYYyyyyc#.','.#####yyyo#..','.....#yyo#...','....#yyo#....','...#yyo#.....','..#yo#.......','..###........']
}
for(const [name,rows] of Object.entries(loot)) {
  create('pickup/'+name,8,130,({stamp,glint},n)=>{
    const y=12-Math.floor(rows.length/2)+wave(n)
    stamp(5,y,rows)
    if(n===1 || n===2) glint(15,y,'Y',n)
  },{tags:['collectible','item',name]})
}
create('pickup/coin',8,130,({oval,box,dot,glint},n)=>{
  const r=[7,5,2,1,2,5,7,7][n], y=12+wave(n)
  oval(11,y,r+1,8,'#')
  oval(11,y,r,7,'c')
  oval(11,y-1,r,6,'Y')
  oval(11,y,Math.max(0,r-2),5,'o')
  oval(11,y+1,Math.max(0,r-3),4,'y')
  if(r>=5) {
    box(10,y-3,2,7,'Y')
    box(9,y-2,1,1,'Y')
    box(9,y+3,4,1,'Y')
    dot(12,y,'c')
    if(n===0 || n===7) glint(7,y-5,'Y',1+n%2)
  }
},{tags:['gold','currency','collectible']})

// Eight-sample effect loops can be played once by the host, or chained
// with a character's movement. Use pulse/halo as overlays and portal behind.
for(const [kind,ramp] of Object.entries({flame:'rRoyY',wisp:'Batui',plasma:'VqxXP'})) {
  create('fx/'+kind,8,85,({oval,box,dot},n)=>{
    for(let i=0;i<5;i++) {
      const r=7-i,base=14+i
      oval(11,base,r,Math.max(2,r-1),ramp[i])
      for(let t=0;t<12-i*2;t++) {
        const w=Math.max(0, Math.floor((r*2-t)/3))
        const x=11+wave(n+t)*Math.floor(t/3)
        box(x-w,base-t,2*w+1,1,ramp[i])
      }
    }
    for(const j of [0,1,2]) dot(5+j*6+wave(n+j),9-wrap(n+3*j,8),ramp[4-j])
  },{tags:['light','magic',kind]})
}
for(const [kind, ramp] of Object.entries({
  portal:'VqQP',halo:'atui',pulse:'rRoy',nova:'BjhI',spark:'bcoy',
  splash:'atiu',bubbles:'atui',confetti:'Ryuv',smoke:'kslw',aurora:'VQim',
  rain:'atui',snow:'lhIw',shock:'VqQP',heal:'gfvm'
})) {
  create('fx/'+kind,8,95,({box, dot, oval, line,glint},n)=>{
    if(['portal','halo','pulse','nova'].includes(kind)) {
      const r=kind==='portal'?9:kind==='halo'?9+wave(n):3+n
      for(let y=-11;y<=11;y++) for(let x=-11;x<=11;x++) {
        const d=x*x*(kind==='portal'?2:1)+y*y
        if(d<=(r+1)**2 && d>(r-2)**2) {
          const index=wrap(x+y+n,8)
          dot(x+11,y+11,ramp[index>=4?7-index:index])
        } else if(kind==='nova' && d<r*r && n<5) dot(x+11,y+11,ramp[3])
      }
      if(kind==='portal') glint(11+wave(n)*5,11+wave(n+2)*7,'Q')
    }
    if(kind==='shock') {
      for(let i=0;i<5;i++) {
        const a=11+wave(i*3+n)*4,b=11+wave((i+1)*3+n)*4
        line(a-1,i*4+1,b-1,i*4+5,'q')
        line(a+1,i*4+1,b+1,i*4+5,'Q')
        line(a,i*4+1,b,i*4+5,'w')
      }
    }
    if(['spark','splash','confetti','nova'].includes(kind)) {
      for(let i=0;i<8;i++) {
        const rise=kind==='splash' || kind==='confetti'
        const r=3+n
        const x=11+r*wave(i), y=11+r*wave(i+2)+(rise?Math.floor((n-3)**2/3)-3:0)
        if(kind==='spark') glint(x,y,'y',n<4?1:0)
        else box(x,y,2,1+n%2,ramp[i%4])
      }
    }
    if(['rain','snow','aurora'].includes(kind)) {
      for(let i=0;i<15;i++) {
        const x=wrap(grain(i,2)+wave(n+i)), y=wrap(grain(i,0)+(kind==='aurora'?-3:3)*n)
        if(kind==='snow' && i%4===0) glint(x,y,'I')
        else if(kind==='rain') line(x,y,x-1,y+3,ramp[i%4])
        else dot(x,y,ramp[wrap(n+i,4)])
      }
    }
    if(['smoke','bubbles','heal'].includes(kind)) {
      for(let k=0;k<5;k++) {
        const a=(n+3*k)%8
        const x=6+k*3+wave(a+k), y=20-2*a, r=1+(a%3)
        if(kind==='smoke') oval(x,y,r,r,ramp[Math.floor(a/2)])
        if(kind==='heal') glint(x,y,ramp[a%4],r%2+1)
        if(kind==='bubbles') {
          oval(x,y,r,r,'u')
          oval(x,y,r-1,r-1,'_')
          dot(x-r+1,y-1,'w')
        }
      }
    }
  },{tags:['effect','particle',kind]})
}

// Seven-bit UI glyphs with double-sized pixels on an enamel button.
const badges={
  play:[32,48,60,63,60,48,32],pause:[54,54,54,54,54,54,54],
  stop:[0,62,62,62,62,62,0],plus:[0,8,8,62,8,8,0],minus:[0,0,0,62,0,0,0],
  up:[8,28,62,127,28,28,28],down:[28,28,28,127,62,28,8],
  back:[8,24,56,127,56,24,8],next:[8,12,14,127,14,12,8],
  close:[65,34,20,8,20,34,65],accept:[0,1,2,68,40,16,0],
  menu:[0,127,0,127,0,127,0],more:[0,0,0,85,0,0,0],
  save:[127,101,101,127,65,93,127],sound:[9,26,57,121,57,26,9],
  lock:[28,34,34,127,119,119,127],home:[8,28,62,127,54,54,54],
  info:[8,0,24,8,8,8,28],chat:[127,65,85,65,127,48,32],
  help:[28,34,2,4,8,0,8],search:[28,34,34,34,28,2,1],
  rewind:[0,9,27,63,27,9,0],forward:[0,36,54,63,54,36,0],
  repeat:[4,62,69,65,81,62,16]
}
for(const [key,glyph] of Object.entries(badges)) create('badge/'+key,1,200,({box,dot})=>{
  box(3,1,18,22,'#')
  box(1,3,22,18,'#')
  box(3,3,18,18,'k')
  box(2,4,20,14,'a')
  box(4,2,16,18,'a')
  box(4,2,16,1,'u')
  dot(3,3,'i')
  dot(20,3,'i')
  glyph.forEach((row,y)=>{
    for(let i=0;i<7;i++) if(row&(64>>i)) box(5+2*i,4+2*y,2,2,'i')
  })
},{tags:['ui','button',key]})

// Representative 24x24 animated stock sprites for the 16 CLI game archetypes.
// Uses family/slot `arcade` and only palettes.grove inks.
create('arcade/rogue-hero',4,140,({box,dot,line,glint},n)=>{
  const bob=n%2
  box(8,3+bob,8,5,'#'); box(9,4+bob,6,3,'j'); box(10,4+bob,4,1,'h')
  box(8,8+bob,8,4,'#'); box(9,8+bob,6,3,'p'); dot(10,9+bob,'#'); dot(13,9+bob,'#')
  box(7,12+bob,10,6,'#'); box(8,12+bob,8,5,'B'); box(9,13+bob,6,3,'j')
  box(5,12+bob,2,5,'#'); box(5,13+bob,2,3,'c'); dot(6,14+bob,'y')
  line(18,7+bob-(n===2?1:0),18,16+bob,'l'); dot(18,6+bob-(n===2?1:0),'w')
  box(17,15+bob,3,1,'y'); dot(18,16+bob,'b')
  box(9,18,2,4,'#'); box(13,18,2,4,'#'); box(9,20,2,2,'d'); box(13,20,2,2,'d')
  if(n===1||n===3) glint(19,6+bob,'Y',1)
},{tags:['cli','roguelike','dungeon','adventurer']})

create('arcade/snake-head',4,140,({box,dot,oval,glint},n)=>{
  const dy=n%2
  oval(12,12+dy,8,6,'#'); oval(12,12+dy,7,5,'f'); oval(12,11+dy,6,4,'v')
  box(8,9+dy,8,2,'m')
  box(7,10+dy,3,3,'w'); dot(8,11+dy,'#')
  box(14,10+dy,3,3,'w'); dot(15,11+dy,'#')
  dot(10,15+dy,'#'); dot(13,15+dy,'#')
  const tLen=n===0||n===2?3:5
  box(11,17+dy,2,tLen,'R')
  dot(10,17+dy+tLen,'R'); dot(13,17+dy+tLen,'R')
  if(n===2) glint(18,6,'Y',1)
},{tags:['cli','snake','serpent','pellet']})

create('arcade/sokoban-crate',4,140,({box,dot,line,glint},n)=>{
  const glow=n%2===0?'u':'i'
  box(2,2,20,20,'#'); box(3,3,18,18,'a')
  box(4,4,3,1,glow); box(4,4,1,3,glow)
  box(17,4,3,1,glow); box(19,4,1,3,glow)
  box(4,19,3,1,glow); box(4,17,1,3,glow)
  box(17,19,3,1,glow); box(19,17,1,3,glow)
  box(5,5,14,14,'#'); box(6,6,12,12,'b'); box(7,7,10,10,'c')
  box(7,7,10,2,'p'); box(7,15,10,2,'d')
  line(7,7,16,16,'b'); line(16,7,7,16,'b')
  box(10,10,4,4,n===2?'Y':'y'); dot(11,11,'w')
  if(n===1||n===3) glint(18,6,'i',1)
},{tags:['cli','sokoban','crate','warehouse']})

create('arcade/starfighter',4,140,({box,dot,line,glint},n)=>{
  const f=2+(n%3)
  box(10,2,4,3,'#'); box(11,3,2,2,'w')
  box(8,5,8,6,'#'); box(9,5,6,5,'l'); box(10,6,4,3,'h'); dot(11,6,'I')
  box(4,11,16,5,'#'); box(5,12,14,3,'j'); box(8,11,8,5,'l'); box(10,12,4,3,'u')
  box(2,14,3,4,'#'); box(3,14,1,3,n%2?'y':'o')
  box(19,14,3,4,'#'); box(20,14,1,3,n%2?'y':'o')
  box(9,16,6,2,'k')
  box(10,18,4,f,'o'); box(11,18,2,Math.max(1,f-1),'Y')
  if(n===3) glint(12,2,'I',1)
},{tags:['cli','space-shooter','ship','laser']})

create('arcade/maze-sentry',4,140,({box,dot},n)=>{
  const scan=8+n*2
  box(6,3,12,9,'#'); box(7,4,10,7,'s'); box(8,4,8,2,'l')
  box(8,7,8,3,'#'); box(scan,7,2,3,'R'); dot(scan,8,'Y')
  box(5,12,14,6,'#'); box(6,13,12,4,'k'); box(8,14,8,2,'s')
  box(3,13,2,4,'l'); box(19,13,2,4,'l')
  box(7,18,4,4,'#'); box(13,18,4,4,'#')
  box(8,19+(n%2),2,2,'l'); box(14,20-(n%2),2,2,'l')
},{tags:['cli','maze-arcade','robot','patrol']})

create('arcade/bomber-hero',4,140,({box,dot,oval,glint},n)=>{
  const bob=n%2
  oval(10,8+bob,6,5,'#'); oval(10,8+bob,5,4,'w'); box(7,7+bob,6,3,'p')
  dot(8,8+bob,'#'); dot(11,8+bob,'#'); box(9,2+bob,2,2,'X')
  box(6,13+bob,8,5,'#'); box(7,13+bob,6,4,'j'); box(7,16+bob,6,1,'y')
  box(7,18,2,4,'#'); box(11,18,2,4,'#'); box(7,20,2,2,'R'); box(11,20,2,2,'R')
  oval(18,15,4,4,'#'); oval(18,15,3,3,'k'); dot(17,14,'l')
  box(18,10,1,2,'c'); glint(18+(n%2),9,'Y',n%2)
},{tags:['cli','bomber','bomb','blast']})

create('arcade/centipede-bug',4,140,({box,dot,oval},n)=>{
  const s=n%2
  oval(7,12+s,4,4,'#'); oval(7,12+s,3,3,'v'); dot(6,11+s,'R'); dot(8,11+s,'R')
  dot(4,8+s,'y'); dot(5,9+s,'y'); dot(9,8+s,'y'); dot(8,9+s,'y')
  oval(13,13-s,4,4,'#'); oval(13,13-s,3,3,'f'); box(12,12-s,2,2,'m')
  oval(18,12+s,4,4,'#'); oval(18,12+s,3,3,'v'); box(17,11+s,2,2,'m')
  for(const lx of [6,12,17]){
    box(lx,16+(lx===12?-s:s),1,3,'y')
    box(lx+2,16+(lx===12?s:-s),1,3,'y')
  }
},{tags:['cli','centipede','crawler','mushroom']})

create('arcade/defense-turret',4,140,({box,dot,oval,glint},n)=>{
  const recoil=n===1?1:0
  box(10,2+recoil,4,8,'#'); box(11,3+recoil,2,6,'l'); dot(11,3+recoil,'i')
  box(4,16,16,6,'#'); box(5,17,14,4,'k'); box(6,18,12,2,'s')
  oval(12,13,6,5,'#'); oval(12,13,5,4,'s'); oval(12,12,4,3,'l')
  oval(12,13,2,2,n%2?'u':'h'); dot(12,12,'w')
  if(n===1) glint(12,2,'Y',1)
  if(n===3) dot(12,13,'i')
},{tags:['cli','tower-defense','turret','cannon']})

create('arcade/cart-runner',4,140,({box,dot,oval},n)=>{
  const bounceY=n%2
  box(2,19,20,2,'l'); box(2,21,20,1,'s')
  for(let rx=3;rx<21;rx+=4) box(rx,21,2,2,'b')
  box(5,9+bounceY,14,7,'#'); box(6,10+bounceY,12,5,'j'); box(7,10+bounceY,10,2,'h')
  box(9,5+bounceY,6,4,'#'); box(10,6+bounceY,4,3,'y'); box(11,7+bounceY,2,2,'p')
  box(19,11+bounceY,2,2,'Y'); if(n%2===0) box(21,11+bounceY,2,2,'i')
  oval(8,17,2,2,'#'); oval(16,17,2,2,'#')
  dot(8+(n%2?1:0)-1,17,'l'); dot(16+(n%2?1:0)-1,17,'l')
},{tags:['cli','platformer-runner','cart','minecart']})

create('arcade/tetromino-block',4,140,({box,dot},n)=>{
  const cells=[[9,4],[3,10],[9,10],[15,10]]
  cells.forEach(([cx,cy],idx)=>{
    const hi=idx===n?'i':'u'
    box(cx,cy,6,6,'#')
    box(cx+1,cy+1,4,4,'t')
    box(cx+1,cy+1,4,1,hi)
    box(cx+1,cy+1,1,4,hi)
    box(cx+2,cy+2,2,2,idx===n?'w':'u')
    dot(cx+4,cy+4,'a')
  })
},{tags:['cli','tetromino','blocks','puzzle']})

create('arcade/artillery-tank',4,140,({box,dot,glint},n)=>{
  const shift=n%2
  box(14,7,8,3,'#'); box(15,8,6,1,'l')
  box(6,6,9,6,'#'); box(7,7,7,4,'f'); box(8,7,5,2,'v')
  box(3,12,18,5,'#'); box(4,13,16,3,'g'); box(5,13,14,2,'f')
  box(3,17,18,4,'#'); box(4,18,16,2,'k')
  for(let tx=4+shift;tx<20;tx+=3) box(tx,18,2,2,'s')
  if(n===2) glint(22,8,'Y',1)
  if(n===3) dot(21,8,'o')
},{tags:['cli','artillery-tank','tank','cannon']})

create('arcade/sonar-sub',4,140,({box,dot,oval},n)=>{
  const dy=n%2
  box(10,4+dy,2,5,'#'); box(10,4+dy,5,2,'#'); box(11,5+dy,3,1,'y')
  box(8,8+dy,6,4,'#'); box(9,9+dy,4,3,'y')
  oval(12,14+dy,9,4,'#'); oval(12,14+dy,8,3,'o'); oval(12,13+dy,7,2,'y')
  box(7,13+dy,2,2,'h'); box(11,13+dy,2,2,'h'); box(15,13+dy,2,2,'h')
  box(2,12+dy,2,4,'s'); dot(2,13+dy+n%2,'i')
  const r=n+2
  dot(18+n,6,'i'); dot(20,4+n,'u'); dot(12,21-(r%3),'u')
},{tags:['cli','submarine-sonar','submarine','ocean']})

create('arcade/lunar-lander',4,140,({box,dot,line,oval},n)=>{
  const flame=2+(n%3)
  box(7,3,10,8,'#'); box(8,4,8,6,'y'); box(9,4,6,2,'Y')
  box(10,6,4,3,'#'); box(11,6,2,2,'h'); dot(11,6,'I')
  box(5,11,14,4,'#'); box(6,12,12,2,'l'); box(8,12,8,2,'s')
  line(6,15,3,20,'l'); box(2,20,3,1,'w')
  line(17,15,20,20,'l'); box(19,20,3,1,'w')
  box(10,15,4,flame,'o'); box(11,15,2,Math.max(1,flame-1),'Y'); dot(11,15,'w')
},{tags:['cli','lander','lunar','rocket']})

create('arcade/sea-mine',4,140,({box,dot,oval,glint},n)=>{
  for(const [sx,sy] of [[11,2],[11,20],[2,11],[20,11],[5,5],[17,5],[5,17],[17,17]]){
    box(sx,sy,2,2,'#'); dot(sx,sy,'l')
  }
  oval(12,12,7,7,'#'); oval(12,12,6,6,'k'); oval(11,11,4,4,'s')
  dot(9,9,'l'); dot(10,9,'w')
  oval(12,12,2,2,n%2===0?'R':'o')
  if(n===0||n===2) glint(12,12,'Y',1)
},{tags:['cli','minesweeper-logic','mine','logic']})

create('arcade/brawler-mage',4,140,({box,dot,line,glint},n)=>{
  const bob=n%2
  box(9,2+bob,6,2,'#'); box(7,4+bob,10,3,'#'); box(8,4+bob,8,2,'q'); box(10,3+bob,4,1,'Q')
  box(8,7+bob,8,4,'#'); box(9,8+bob,6,2,'p'); dot(10,8+bob,'#'); dot(13,8+bob,'#')
  box(6,11+bob,12,8,'#'); box(7,12+bob,10,6,'V'); box(9,12+bob,6,5,'q'); box(11,13+bob,2,4,'y')
  line(19,6,19,20,'b'); box(18,5,3,3,n%2?'u':'i'); dot(19,6,'w')
  if(n%2===0) glint(19,6,'I',2)
  box(8,19,3,3,'#'); box(13,19,3,3,'#')
},{tags:['cli','horde-brawler','mage','arena']})

create('arcade/sandbox-atom',4,140,({dot,oval,glint},n)=>{
  oval(12,12,4,4,'#'); oval(12,12,3,3,'u'); dot(11,11,'w')
  const pts=[[12,4],[19,8],[19,16],[12,20],[5,16],[5,8]]
  for(let i=0;i<pts.length;i++){
    const [px,py]=pts[i]
    dot(px,py,'B')
  }
  const a=pts[(n*2)%6], b=pts[(n*2+3)%6]
  oval(a[0],a[1],2,2,'#'); oval(a[0],a[1],1,1,'y'); dot(a[0],a[1],'w')
  oval(b[0],b[1],2,2,'#'); oval(b[0],b[1],1,1,'X'); dot(b[0],b[1],'P')
  if(n%2) glint(12,12,'i',1)
},{tags:['cli','sim-sandbox','sandbox','simulation']})

