import { figure } from "./motion.mjs";

// Every position comes from a printed cell. Coordinates and sprites use
// integer rectangles so the same frames work on a low-resolution canvas.
function ink(ctx) {
  function box(x, y, w, h, color) {
    ctx.fillStyle = color
    ctx.fillRect(x, y, w, h)
  }
  function disc(x, y, radius, color) {
    for (let v = -radius; v <= radius; v += 2) {
      const dx = Math.round(Math.sqrt(radius * radius - v * v))
      box(x - dx, y + v, 2 * dx + 1, 2, color)
    }
  }
  function sprite(x, y, rows, palette, size = 2) {
    const left = x - Math.floor(size * rows[0].length / 2)
    const top = y - Math.floor(size * rows.length / 2)
    for (const [j, row] of rows.entries()) {
      for (let i = 0; i < row.length;) {
        const color = palette[row[i]]
        let end = i + 1
        while (row[i] === row[end]) end++
        if (color) box(left + size * i, top + size * j, size * (end - i), size, color)
        i = end
      }
    }
  }
  function sparkle(x, y, color) {
    box(x - 3, y, 8, 2, color)
    box(x, y - 3, 2, 8, color)
  }
  function label(x, y, text, color, size = 12) {
    ctx.font = 'bold ' + size + 'px monospace'
    ctx.textAlign = 'center'
    ctx.textBaseline = 'middle'
    ctx.fillStyle = color
    ctx.fillText(text, x, y)
  }
  const actor = (key,x,y,size) => figure(ctx,'actor',key,x,y,size)
  return {box, disc, sprite, sparkle, label, actor}
}

const bee = [
  '....kkk...kkk....',
  '...kwwwk.kwwwk...',
  '...kwccckcccwk...',
  '....kccckccck....',
  '.....kkkkkkk.....',
  '...kkyykyyyykk...',
  '..kyykkkywwyyyk..',
  '..kyykkkyykyyyk..',
  'kkyyykkkyykyyyk..',
  '..kooykkyoopoyk..',
  '...kookkooookk...',
  '....kkkkkkkk.....',
  '.....k....k......'
]
const hornet = [
  '..k.........k..',
  '...k.......k...',
  '.kk.kkkkkkk.kk.',
  'kwckrrrrrrrkcwk',
  'kckkkrrrrrkkkck',
  '.kkwwkrrrkwwkk.',
  '..krwwkrkwwrk..',
  '..kkrrrrrrrkk..',
  '...kkyyyyykk...',
  '....kkkkkkk....',
  '......krk......',
  '.......k.......'
]
const hive = [
  '.....kkkkk.....',
  '....kyyyook....',
  '...kkkkkkkkk...',
  '..kywwyyyyook..',
  '..koooooooooo..',
  '.kywyyyyyyyoook',
  '.koooooooooook.',
  'kyyyyykkkyyyook',
  'koyyykkkkkyyook',
  'kooyykkkkkyoook',
  '.kkkkkkkkkkkkk.'
]
const flower = [
  '.....kkk.....',
  '....kwwpk....',
  '..kkkwwpkkk..',
  '.kwwpppppwwk.',
  '.kwppyyypwwk.',
  '..kpyyoyypk..',
  '.kwppyoypppk.',
  '.kwwpppppppk.',
  '..kkkpppkkk..',
  '....kkgkk....',
  '.kggkgsgggk..',
  '..ksggssk....',
  '....kkk......'
]
const bugs = {k:'#311d35', w:'#fffce3', c:'#81e4f4', y:'#ffdf42', o:'#e88c1b', p:'#ff8c71', r:'#f74052'}
const petals = ['#ffafc5', '#f8de55', '#d0acff', '#fff0da']

function meadow({box, disc, sprite, sparkle, actor}, lines) {
  box(0, 0, 480, 288, '#368657')
  for (const [i, sky] of ['#65cbbb','#85dfc4','#b5ebc0','#ffe8a0','#ffcf88'].entries()) {
    box(0, i * 16, 480, 16, sky)
  }
  disc(394, 50, 27, '#fff3bb')
  disc(394, 50, 21, '#fffbd7')
  for (let n = 0; n < 16; n++) {
    const x = (n * 137) % 475, y = 16 + 6 * (n % 7)
    box(x, y, 22 + (n % 4) * 7, 3, '#fff5d0')
  }
  for (let n = 0; n < 22; n++) {
    const x = n * 24 - 10, y = 86 - (n * 17) % 31
    disc(x, y, 30, '#63bb77')
    disc(x, y + 10, 30, '#3e9862')
    disc(x, y + 27, 32, '#297452')
  }
  for (const [i, green] of ['#479858','#428c4f','#3b854f','#367d4b','#317149'].entries()) {
    box(0, 87 + 37 * i, 480, 37, green)
  }
  for (let i = 0; i < 185; i++) {
    const x = (i * 139) % 480, y = 93 + (i * 47) % 187
    box(x, y, 5, 2, '#276845')
    box(x + 2, y - 2, 2, 3, i % 3 ? '#7eb851' : '#56a14c')
  }
  for (let x = 0; x < 485; x += 15) {
    const y = 281 + (x % 7)
    disc(x, y, 15, '#194b40')
    disc(x + 3, y - 5, 9, '#236648')
    box(x, y - 11, 7, 3, '#70ac4f')
    if (x % 30 === 0) box(x + 9, y - 7, 4, 3, '#f0b64f')
  }
  for (const edge of [0,480]) {
    for (let i = 0; i < 8; i++) {
      const x = edge + (edge ? -1 : 1) * i * 12
      disc(x, -4 - (i % 3) * 5, 36 - 2 * i, '#175043')
      disc(x, -9 - (i % 3) * 5, 34 - 2 * i, '#389153')
      box(x - 4, 8 + (i % 3), 10, 4, '#7cc84c')
    }
  }
  box(145, 6, 190, 6, '#51332b')
  box(145, 6, 190, 2, '#edc568')
  for (let n = 0; n < 5; n++) {
    box(166 + n * 36, 10, 4, 5, '#51332b')
  }
  for (let j = 0; j < 7; j++) {
    for (let i = 0; i < 13; i++) {
      const x = 24 + i * 36, y = 32 + j * 37
      const tile = lines[1 + j][2 + 2 * i]
      box(x - 2, y, 4, 3, j < 2 ? '#358864' : '#aace69')
      if (tile === 'H' || tile === '@') {
        actor('hive',x,y,30)
        box(x - 3, 6, 6, 20, '#5e322a')
        box(x - 1, 7, 2, 19, '#ecae51')
        sprite(x, y, hive, bugs)
      }
      if (tile === '*' || tile === '-') {
        box(x - 7, y + 10, 14, 3, '#194a41')
        if (tile === '*') {
          const p = petals[(i + 2 * j) % petals.length]
          sprite(x, y, flower, {p, k:'#233a3d', w:'#fffbea', y:'#ffeb4d', o:'#d2762b', g:'#a8dc4c', s:'#479442'})
          sparkle(x + 12, y - 10, '#fff2ad')
        } else {
          box(x - 2, y, 4, 10, '#234d44')
          box(x - 7, y - 2, 14, 5, '#162c39')
          box(x - 5, y - 1, 10, 2, '#fee7b4')
        }
      }
      if (tile === '!') {
        disc(x, y, 14, '#802b46')
        sprite(x, y, hornet, bugs)
      }
      if (tile === 'B' || tile === '@') {
        const by = tile === '@' ? y + 12 : y
        actor('bee',x,by,34)
        disc(x, by, 17, '#fff9be')
        disc(x, by, 15, '#ffc143')
        sprite(x, by, bee, bugs)
        sparkle(x - 14, by - 13, '#fffbd6')
        sparkle(x + 15, by + 10, '#ffe266')
      }
    }
  }
}

const wheel = [
  '......kmkk.....',
  '.....kmpmk.....',
  '.....kpmkk.....',
  '.kkkkkpmk..kk..',
  '.kbbkkmmkkkpmk.',
  '.kkbbkkmkpmmpk.',
  '..kbbbkykmmkk..',
  '..kkkbkykbkkk..',
  '..kkmmkykbbbk..',
  '.kpmmpkmkkbbkk.',
  '.kmpkkkmmkkbbk.',
  '..kk..kmpkkkkk.',
  '.....kkmpk.....',
  '.....kmpmk.....',
  '.....kkmk......'
]

function pier({box, disc, sparkle, label, sprite, actor}, lines) {
  const frame = '#180f30', purple = '#341750', ice = '#50f4ed', pink = '#ff62bc', gold = '#ffd168'
  box(0, 0, 480, 288, frame)
  // Stepped chrome rails and a lit backglass around a deep violet table.
  for (const [pad, color] of [[2,'#47225d'],[5,'#f08187'],[8,'#5c2d65'],[11,'#271544'],[14,'#9271c0'],[16,frame]]) {
    box(10 + pad, pad, 460 - 2 * pad, 288 - 2 * pad, color)
    box(pad, 10 + pad, 480 - 2 * pad, 268 - 2 * pad, color)
  }
  box(28, 19, 424, 250, purple)
  for (let i = 0; i < 44; i++) {
    const x = 24 + i * 10
    box(x, 4, 5, 4, i % 3 ? '#fff0ad' : pink)
    box(x, 280, 5, 4, i % 3 ? '#ffd188' : ice)
  }
  for (let j = 0; j < 9; j++) {
    const y = 32 + j * 27
    box(30, y - 12, 420, 25, j % 2 ? '#2b1748' : '#30194c')
    box(11, y - 6, 12, 14, '#221039')
    label(17, y + 1, String(j), j === 7 ? gold : '#ceb3ee', 11)
    disc(463, y, 6, '#130e28')
    disc(463, y, 4, j === 7 ? gold : j % 2 ? ice : pink)
    box(461, y - 2, 3, 2, '#fffae6')
  }
  for (const [r, color] of [[84,'#5a286b'],[80,'#35194d'],[67,'#452261'],[63,'#241440']]) {
    disc(240, 132, r, color)
  }
  sprite(240, 132, wheel, {k:'#231440',m:'#63285e',p:'#7d365a',b:'#244469',y:'#905379'}, 6)
  for (let i = 0; i < 30; i++) {
    const x = 36 + (i * 137) % 408, y = 26 + (i * 113) % 191
    sparkle(x, y, '#784a89')
  }
  const raised = lines[9].includes('=')
  const ready = lines[10].includes('ready')
  const pulse = lines[8].includes('A') || lines[8].includes('B') || lines[8].includes('8')
  for (const side of [0,1]) {
    const c = side ? pink : ice
    const shade = side ? '#953d84' : '#247694'
    for (let i = 0; i < 12; i++) {
      const x = side ? 432 - i * 15 : 33 + i * 15
      const y = (raised ? 249 - i : 246 + i)
      box(x, y, 16, 15, '#140c26')
      box(x, y, 15, 11, ready || raised ? shade : '#553668')
      box(x, y + 1, 15, 5, ready || raised ? c : '#896292')
      box(x, y, 15, 2, ready || raised ? '#fff9e6' : '#b280b1')
    }
    disc(side ? 433 : 47, 252, 8, frame)
    disc(side ? 433 : 47, 252, 5, c)
    box(side ? 440 : 31, 45, 6, 116, shade)
    box(side ? 441 : 33, 45, 2, 116, c)
    for (let i = 0; i < 8; i++) {
      const x = side ? 439 - i * 6 : 35 + i * 6
      box(x, 163 + i * 5, 7, 8, shade)
      box(x, 163 + i * 5, 7, 3, c)
    }
  }
  label(240, 256, raised ? 'FLIP' : pulse && ready ? 'X!' : '▼', raised ? ice : gold, 14)
  for (let j = 0; j < 9; j++) {
    for (let i = 0; i < 15; i++) {
      const x = 44 + i * 28, y = 32 + j * 27, tile = lines[j + 1][2 + i * 2]
      if (tile === '.') {
        box(x - 1, y - 1, 3, 3, '#946ea2')
      } else if ('<>^*'.includes(tile)) {
        const c = tile === '^' ? ice : tile === '*' ? gold : pink
        disc(x, y + 2, 13, frame)
        disc(x, y, 12, c)
        disc(x, y, 9, '#48194f')
        disc(x, y, 7, '#260f38')
        if (tile === '*') {
          sparkle(x, y, gold)
          box(x - 1, y - 5, 3, 12, '#fff5bb')
        } else {
          for (let k = -3; k <= 3; k++) {
            const dx = tile === '^' ? k * 2 : (tile === '<' ? -1 : 1) * (3 - Math.abs(k) * 2)
            const dy = tile === '^' ? Math.abs(k) * 2 - 3 : k * 2
            box(x + dx - 1, y + dy - 1, 3, 3, c)
          }
        }
      } else if ('AB8'.includes(tile)) {
        for (const letter of tile === '8' ? ['A','B'] : [tile]) {
          const aqua = letter === 'A'
          const px = tile === '8' ? x + (aqua ? -9 : 9) : x
          actor(letter,px,y,26)
          if (j === 7 && ready) {
            box(px - 12, y + 14, 24, 3, gold)
            sparkle(px + 12, y - 10, gold)
          }
          disc(px, y + 2, 13, '#150b29')
          disc(px, y, 12, '#fff8f0')
          disc(px, y + 1, 10, aqua ? '#0d799c' : '#be3871')
          disc(px - 1, y - 1, 9, aqua ? ice : '#ff97be')
          box(px - 7, y - 7, 5, 3, '#ffffff')
          label(px + 1, y + 1, letter, '#14122f', 14)
        }
      }
    }
  }
}

const diver = [
  '..nn....nn....',
  '.nssn..nssn...',
  '.nwwnnnnwwn..n',
  '..nnbbbbn...nr',
  '...nbccbn..nrr',
  '..nnnyynnnnrrn',
  '.nyyyyyyynnnn.',
  'nyygggggyyn...',
  'nygnnnnngyn...',
  'nygnccwcngyn..',
  'nygnwwccngyn..',
  '.nygnnnngyn...',
  '..nyyyyyyn....',
  '...nnnnnn.....'
]
const diverColors = {n:'#101837',s:'#f8054f',w:'#eeffef',b:'#247bb8',c:'#4ef4ff',r:'#ff5327',g:'#b36220',y:'#ffdb49'}
const shaftPin = [
  '.nnnnnnnnnnnnnnnn.',
  'nhhhhhhhhhhhhhhhhn',
  'nsggggggggggggggsn',
  'nnnnyyynnnyyynnynn',
  'nnnyyynnnyyynnnyyn',
  'nnyyynnnyyynnnyyyn',
  'nyyynnnyyynnnyyynn',
  'nyynnnyyynnnyyynnn',
  'nsggggggggggggggsn',
  '.nnnnnnnnnnnnnnnn.'
]

function tower({box, disc, sparkle, sprite, label, actor}, lines) {
  const dark = '#11152f', copper = '#9c563b', brass = '#f8ba62', water = '#5ddaff', mist = '#74fdca'
  const flood = Number(lines[10].match(/Flood in (\d+)/)?.[1] ?? 24)
  const depth = Number(lines[1].slice(0, 2))
  const ticks = 24 - flood
  box(0, 0, 480, 288, '#152143')
  for (let i = 0; i < 6; i++) {
    box(0, i * 48, 480, 48, ['#322657','#373268','#3b4681','#435998','#4772a0','#6595b3'][i])
  }
  // A moon behind the bell tower, then silhouettes and diagonal rain.
  disc(328, 89, 54, '#5265a5')
  disc(328, 89, 45, '#6f93bb')
  disc(328, 89, 37, '#a8c7cc')
  for (let i = 0; i < 14; i++) {
    const x = 64 + i * 26, y = 150 + (i * 53 + depth) % 78
    box(x, y, 29, 288 - y, '#263661')
    box(x + 5, y - 12, 15, 13, '#263661')
    box(x + 10, y - 22, 3, 15, '#263661')
    for (let j = 0; j < 6; j++) {
      box(x + 6 + (j % 2) * 10, y + 8 + j * 8, 5, 7, j % 3 ? '#455886' : '#997479')
    }
  }
  for (let i = 0; i < 105; i++) {
    const x = 66 + (i * 43) % 348, y = (i * 67 + ticks * 13) % 288
    box(x, y, 2, 7, '#83aacf')
    box(x - 2, y + 7, 2, 5, '#638cbb')
  }
  for (const left of [0, 418]) {
    box(left, 0, 62, 288, dark)
    for (let y = -24; y < 288; y += 24) {
      box(left + 3, y, 56, 21, '#3c3551')
      box(left + 4, y, 54, 3, '#514461')
      box(left + ((y + 24) % 48 ? 14 : 33), y, 3, 22, dark)
    }
    for (const x of [left + 5, left + 49]) {
      box(x - 3, 0, 14, 288, dark)
      box(x, 0, 8, 288, copper)
      box(x + 1, 0, 2, 288, brass)
      for (let i = 0; i < 5; i++) {
        const y = 17 + i * 60
        box(x - 3, y - 2, 14, 12, dark)
        box(x - 3, y, 14, 7, copper)
        box(x - 3, y, 14, 2, brass)
      }
    }
  }
  // Each of the 24 cells measures one beat of rising water.
  box(434, 14, 30, 260, '#161730')
  box(437, 17, 24, 254, copper)
  box(439, 19, 20, 250, '#202340')
  for (let i = 0; i < 24; i++) {
    const y = 255 - i * 10
    box(441, y, 16, 8, i < ticks ? '#1871bb' : '#374460')
    box(441, y, 16, 3, i < ticks ? water : '#475875')
    if (i % 4 === 3) box(437, y, 5, 2, brass)
  }
  for (const y of [15, 273]) {
    disc(449, y, 12, dark)
    disc(449, y, 10, copper)
    disc(449, y, 7, brass)
    box(448, y - 6, 2, 6, dark)
    box(449, y, 4, 2, dark)
  }
  for (let j = 0; j < 9; j++) {
    const row = lines[1 + j], y = 24 + j * 30
    box(16, y - 10, 30, 20, dark)
    label(31, y, row.slice(0, 2), row.includes('#') ? brass : '#b2d7f8', 14)
    for (let i = 0; i < 9; i++) {
      const x = 88 + i * 38
      const tile = row[5 + i * 2]
      if (tile === '#') {
        sprite(x, y, shaftPin, {n:'#1a1933',h:'#f5c47c',g:'#ab6546',s:'#ffe6b1',y:'#f49745'})
      } else if (tile === '=') {
        box(x - 19, y + 1, 38, 20, dark)
        box(x - 19, y, 38, 5, '#16b389')
        box(x - 19, y, 38, 2, '#ccffec')
        box(x - 10, y + 9, 20, 4, mist)
      } else if (tile === '^') {
        disc(x, y, 14, '#103969')
        disc(x, y, 12, '#087d88')
        for (let k = -4; k <= 4; k++) {
          const dy = Math.abs(k) * 2
          box(x + 2 * k - 1, y + dy - 9, 3, 4, '#e2fff3')
          box(x + 2 * k - 1, y + dy - 2, 3, 4, mist)
        }
        sparkle(x + 11, y - 9, '#a2ffe7')
      } else if ('vV!'.includes(tile)) {
        actor('diver',x,y,31)
        const tint = tile === '!' ? '#ff624f' : tile === 'V' ? mist : '#ffec82'
        if (tile === 'V') {
          for (const dx of [-9, 0, 9]) {
            box(x + dx - 2, y - 24, 4, 17, water)
            box(x + dx - 1, y - 18, 2, 14, '#efffff')
          }
        }
        disc(x, y, 15, tint)
        sprite(x, y, diver, diverColors)
        if (tile === '!') {
          disc(x + 11, y - 6, 8, '#df213d')
          label(x + 11, y - 6, '!', '#fffce6')
        }
      } else {
        box(x - 2, y - 1, 4, 3, '#a1c7d7')
      }
    }
  }
}

export function draw(ctx, id, lines) {
  const art = ink(ctx)
  ctx.save()
  if (id === 'honey-run') meadow(art, lines)
  else if (id === 'pinwheel-pier') pier(art, lines)
  else tower(art, lines)
  ctx.restore()
  return [1, id === 'honey-run' ? 7 : 9]
}
