// Playable shared 52-card table model + crisp DOM panel renderer for the Bar.
// Hands stay strictly private per actorId via publicCardView(state, viewerId).

export const SUITS = Object.freeze(['♠', '♥', '♦', '♣'])
export const RANKS = Object.freeze(['A', '2', '3', '4', '5', '6', '7', '8', '9', 'T', 'J', 'Q', 'K'])
export const DECK_SIZE = 52

const isCard = n => Number.isInteger(n) && n >= 0 && n < DECK_SIZE
const isActor = id => typeof id === 'string' && id.length > 0 && id.length <= 128

export const isRedCard = card => isCard(card) && card >= 13 && card < 39
export const cardLabel = card =>
  isCard(card) ? RANKS[card % 13] + SUITS[Math.floor(card / 13)] : '🂠'

export function createDeck(rng = Math.random) {
  const deck = Array.from({ length: DECK_SIZE }, (_, i) => i)
  for (let i = deck.length - 1; i > 0; i--) {
    const r = Number(rng())
    const frac = Number.isFinite(r) ? Math.min(0.999999999, Math.max(0, r)) : 0
    const j = Math.floor(frac * (i + 1))
    ;[deck[i], deck[j]] = [deck[j], deck[i]]
  }
  return deck
}

function cloneHands(hands) {
  const out = {}
  for (const [k, list] of Object.entries(hands || {})) {
    out[k] = Array.isArray(list) ? list.filter(isCard) : []
  }
  return out
}

function normalizePlayers(players) {
  const out = []
  for (const p of Array.isArray(players) ? players : []) {
    if (isActor(p) && !out.includes(p)) out.push(p)
  }
  return out
}

export function createCardTable({ players = [], rng = Math.random } = {}) {
  const seats = normalizePlayers(players)
  const hands = {}
  for (const id of seats) hands[id] = []
  return {
    version: 1,
    deck: createDeck(rng),
    hands,
    pile: [],
    players: seats,
    turnIndex: 0,
    turn: seats[0] ?? null,
    seq: 0,
    lastAction: 'reset',
  }
}

function nextState(state, patch) {
  const players = patch.players ?? state.players
  const rawIdx = patch.turnIndex ?? state.turnIndex
  const turnIndex = players.length ? ((rawIdx % players.length) + players.length) % players.length : 0
  return {
    version: 1,
    deck: patch.deck ?? [...state.deck],
    hands: patch.hands ?? cloneHands(state.hands),
    pile: patch.pile ?? state.pile.map(item => ({ ...item })),
    players: [...players],
    turnIndex,
    turn: players[turnIndex] ?? null,
    seq: (state.seq || 0) + 1,
    lastAction: patch.lastAction ?? state.lastAction,
  }
}

export function seatPlayer(state, actorId) {
  if (!state || !isActor(actorId)) return state
  if (state.players.includes(actorId)) return state
  const players = [...state.players, actorId]
  const hands = cloneHands(state.hands)
  if (!Object.hasOwn(hands, actorId)) hands[actorId] = []
  return nextState(state, { players, hands, lastAction: 'seat' })
}

export function shuffleDeck(state, actorId = null, rng = Math.random) {
  if (!state) return createCardTable({ rng })
  const deck = [...state.deck]
  for (let i = deck.length - 1; i > 0; i--) {
    const r = Number(rng())
    const frac = Number.isFinite(r) ? Math.min(0.999999999, Math.max(0, r)) : 0
    const j = Math.floor(frac * (i + 1))
    ;[deck[i], deck[j]] = [deck[j], deck[i]]
  }
  return nextState(state, { deck, lastAction: actorId ? 'shuffle' : 'shuffle' })
}

export function dealCards(state, count = 1, actorId = null) {
  if (!state || !Number.isInteger(count) || count <= 0 || !state.players.length) return state
  const deck = [...state.deck]
  const hands = cloneHands(state.hands)
  let dealt = 0
  for (let round = 0; round < count; round++) {
    for (const seat of state.players) {
      if (!deck.length) break
      if (!Object.hasOwn(hands, seat)) hands[seat] = []
      hands[seat].push(deck.pop())
      dealt++
    }
    if (!deck.length) break
  }
  if (!dealt) return state
  return nextState(state, { deck, hands, lastAction: actorId ? 'deal' : 'deal' })
}

export function drawCard(state, actorId) {
  if (!state || !isActor(actorId) || !state.deck.length) return state
  const s = state.players.includes(actorId) ? state : seatPlayer(state, actorId)
  const deck = [...s.deck]
  const hands = cloneHands(s.hands)
  if (!Object.hasOwn(hands, actorId)) hands[actorId] = []
  hands[actorId].push(deck.pop())
  return nextState(s, { deck, hands, lastAction: 'draw' })
}

export function playCard(state, actorId, cardIndex = 0, { faceUp = true } = {}) {
  if (!state || !isActor(actorId)) return state
  const current = Object.hasOwn(state.hands, actorId) ? state.hands[actorId] : null
  if (!current || !Number.isInteger(cardIndex) || cardIndex < 0 || cardIndex >= current.length) {
    return state
  }
  const hands = cloneHands(state.hands)
  const [card] = hands[actorId].splice(cardIndex, 1)
  const pile = state.pile.map(item => ({ ...item }))
  pile.push({ card, faceUp: Boolean(faceUp), by: actorId })
  const nextTurnIndex = state.players.length && state.turn === actorId
    ? (state.turnIndex + 1) % state.players.length
    : state.turnIndex
  return nextState(state, {
    hands,
    pile,
    turnIndex: nextTurnIndex,
    lastAction: faceUp ? 'play-up' : 'play-down',
  })
}

export function flipTopPile(state, actorId = null) {
  if (!state || !state.pile.length) return state
  const pile = state.pile.map(item => ({ ...item }))
  const top = pile[pile.length - 1]
  top.faceUp = !top.faceUp
  return nextState(state, { pile, lastAction: actorId ? 'flip' : 'flip' })
}

export function passTurn(state, actorId = null) {
  if (!state || !state.players.length) return state
  if (actorId && state.turn && state.turn !== actorId) return state
  return nextState(state, {
    turnIndex: (state.turnIndex + 1) % state.players.length,
    lastAction: 'pass',
  })
}

export function returnHandToDeck(state, actorId, { rng = null } = {}) {
  if (!state || !isActor(actorId)) return state
  const current = Object.hasOwn(state.hands, actorId) ? state.hands[actorId] : null
  if (!current || !current.length) return state
  const hands = cloneHands(state.hands)
  const returned = hands[actorId].splice(0, hands[actorId].length)
  const deck = [...state.deck, ...returned]
  if (typeof rng === 'function') {
    for (let i = deck.length - 1; i > 0; i--) {
      const r = Number(rng())
      const frac = Number.isFinite(r) ? Math.min(0.999999999, Math.max(0, r)) : 0
      const j = Math.floor(frac * (i + 1))
      ;[deck[i], deck[j]] = [deck[j], deck[i]]
    }
  }
  return nextState(state, { deck, hands, lastAction: 'return-hand' })
}

export function resetCardTable(state, players = null, rng = Math.random) {
  const seats = normalizePlayers(players ?? state?.players ?? [])
  return createCardTable({ players: seats, rng })
}

// Strict privacy boundary: only viewerId's own hand and face-up pile cards are exposed.
export function publicCardView(state, viewerId = null) {
  if (!state) return null
  const players = Array.isArray(state.players) ? [...state.players] : []
  const handCounts = {}
  const hands = {}
  for (const [actorId, cards] of Object.entries(state.hands || {})) {
    const count = Array.isArray(cards) ? cards.length : 0
    handCounts[actorId] = count
    if (viewerId && actorId === viewerId) {
      hands[actorId] = cards.filter(isCard)
    }
  }
  const pile = (Array.isArray(state.pile) ? state.pile : []).map(item => ({
    card: item.faceUp ? item.card : null,
    label: item.faceUp ? cardLabel(item.card) : '🂠',
    faceUp: Boolean(item.faceUp),
    by: item.by,
  }))
  const top = pile.length ? pile[pile.length - 1] : null
  return {
    version: state.version ?? 1,
    deckCount: Array.isArray(state.deck) ? state.deck.length : 0,
    pile,
    pileCount: pile.length,
    topCard: top,
    hands,
    handCounts,
    players,
    turn: state.turn ?? null,
    turnIndex: state.turnIndex ?? 0,
    seq: state.seq ?? 0,
    lastAction: state.lastAction ?? 'idle',
  }
}

function el(parent, tag, text = '') {
  const node = document.createElement(tag)
  node.textContent = text
  parent?.append?.(node)
  return node
}

function paintCardButton(btn, card, faceUp = true) {
  btn.textContent = faceUp && isCard(card) ? cardLabel(card) : '🂠'
  btn.style.cssText =
    'min-width:44px;min-height:60px;padding:4px 6px;border-radius:8px;' +
    'border:1px solid #3c2f57;font-weight:700;font-size:16px;cursor:pointer;' +
    (faceUp && isCard(card)
      ? `background:#fdf7ea;color:${isRedCard(card) ? '#bc2950' : '#241942'}`
      : 'background:repeating-linear-gradient(45deg,#2c2352,#2c2352 4px,#403274 4px,#403274 8px);color:#f3e9d2')
}

export function renderCardTable(api, table, options = {}) {
  const viewerId = options.viewerId || api?.player?.id || 'guest'
  const rng = options.rng || Math.random
  const key = options.key || 'barCards'
  const root = api.panel(options.title || (table?.booth ? 'Bar cards · ' + table.booth : 'Bar cards'))
  const status = el(root, 'p', '')
  status.setAttribute('role', 'status')
  let playFaceUp = true

  function readState() {
    const raw = api.read?.(key, null)
    if (raw && Array.isArray(raw.deck) && raw.hands && Array.isArray(raw.pile)) return raw
    const base = createCardTable({ players: [viewerId], rng })
    return base
  }

  let current = seatPlayer(readState(), viewerId)

  function commit(next, label) {
    current = next
    if (api.write && api.online?.()) {
      api.write(key, next)
    } else if (api.save) {
      api.save(key, next)
    }
    if (label) status.textContent = label
    draw()
  }

  const body = el(root, 'div')

  function draw() {
    body.replaceChildren?.()
    const view = publicCardView(current, viewerId)
    status.textContent =
      `Deck: ${view.deckCount} · Pile: ${view.pileCount}` +
      (view.turn ? ` · Turn: ${view.turn === viewerId ? 'You' : view.turn}` : '') +
      ` · Last: ${view.lastAction}`

    const tableRow = el(body, 'div')
    tableRow.style.cssText = 'display:flex;gap:12px;align-items:center;flex-wrap:wrap;margin:8px 0'

    const deckBtn = el(tableRow, 'button', `Deck (${view.deckCount})`)
    deckBtn.type = 'button'
    paintCardButton(deckBtn, null, false)
    deckBtn.textContent = `🂠 ${view.deckCount}`
    deckBtn.setAttribute('aria-label', `Draw from deck (${view.deckCount} left)`)
    deckBtn.onclick = () => commit(drawCard(current, viewerId), 'Drew a card.')

    const pileBtn = el(tableRow, 'button', '')
    pileBtn.type = 'button'
    if (view.topCard) {
      paintCardButton(pileBtn, view.topCard.card, view.topCard.faceUp)
      pileBtn.setAttribute(
        'aria-label',
        view.topCard.faceUp
          ? `Top card ${view.topCard.label}. Tap to flip face-down.`
          : 'Face-down card on pile. Tap to flip face-up.'
      )
      pileBtn.onclick = () => commit(flipTopPile(current, viewerId), 'Flipped top pile card.')
    } else {
      pileBtn.textContent = 'Empty'
      pileBtn.disabled = true
      pileBtn.style.cssText = 'min-width:44px;min-height:60px;border-radius:8px;opacity:0.6'
    }

    const modeBtn = el(tableRow, 'button', playFaceUp ? 'Play: Face-up' : 'Play: Face-down')
    modeBtn.type = 'button'
    modeBtn.onclick = () => {
      playFaceUp = !playFaceUp
      draw()
    }

    const others = view.players.filter(id => id !== viewerId)
    if (others.length) {
      const oppRow = el(body, 'div')
      oppRow.style.cssText = 'display:flex;gap:10px;flex-wrap:wrap;margin:6px 0'
      for (const id of others) {
        const count = view.handCounts[id] ?? 0
        el(oppRow, 'span', `${id}: ${count} ${count === 1 ? 'card' : 'cards'} ${'🂠'.repeat(Math.min(count, 6))}`)
      }
    }

    const handLabel = el(body, 'small', `Your hand (${(view.hands[viewerId] || []).length})`)
    handLabel.style.display = 'block'
    const handRow = el(body, 'div')
    handRow.style.cssText = 'display:flex;gap:6px;flex-wrap:wrap;margin:6px 0'
    const myHand = view.hands[viewerId] || []
    myHand.forEach((card, idx) => {
      const b = el(handRow, 'button', '')
      b.type = 'button'
      paintCardButton(b, card, true)
      b.setAttribute('aria-label', `Play ${cardLabel(card)} ${playFaceUp ? 'face-up' : 'face-down'}`)
      b.onclick = () => commit(playCard(current, viewerId, idx, { faceUp: playFaceUp }), `Played ${playFaceUp ? cardLabel(card) : 'a face-down card'}.`)
    })

    const actions = el(body, 'div')
    actions.style.cssText = 'display:flex;gap:6px;flex-wrap:wrap;margin-top:8px'
    const act = (label, fn) => {
      const b = el(actions, 'button', label)
      b.type = 'button'
      b.onclick = fn
      return b
    }
    act('Shuffle', () => commit(shuffleDeck(current, viewerId, rng), 'Shuffled deck.'))
    act('Deal 5', () => commit(dealCards(current, 5, viewerId), 'Dealt up to 5 cards each.'))
    act('Pass turn', () => commit(passTurn(current, viewerId), 'Passed turn.'))
    act('Return hand', () => commit(returnHandToDeck(current, viewerId, { rng }), 'Returned hand to deck.'))
    act('Reset', () => commit(resetCardTable(current, current.players, rng), 'Reset 52-card table.'))
  }

  draw()
  api.watch?.(key, value => {
    if (value && Array.isArray(value.deck) && value.hands && Array.isArray(value.pile)) {
      current = value
      draw()
    }
  })
  return { root, getState: () => current, publicView: () => publicCardView(current, viewerId) }
}
