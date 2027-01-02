import assert from 'node:assert/strict'
import test from 'node:test'
import { leagueResponse } from '../src/league.mjs'
import { catalogDb } from '../test/catalog-db.mjs'
import { cabinetView, fetchCabinetScores } from './cabinet.mjs'

function makeMiniDom() {
  class MiniClassList {
    constructor() { this._set = new Set() }
    add(...names) { for (const n of names) if (n) this._set.add(n) }
    remove(...names) { for (const n of names) this._set.delete(n) }
    toggle(name, force) {
      const on = force === undefined ? !this._set.has(name) : Boolean(force)
      if (on) this._set.add(name); else this._set.delete(name)
      return on
    }
    contains(name) { return this._set.has(name) }
  }

  class MiniEl extends EventTarget {
    constructor(tag) {
      super()
      this.tagName = String(tag).toUpperCase()
      this.children = []
      this.parentNode = null
      this.attrs = new Map()
      this.classList = new MiniClassList()
      this.className = ''
      this.textContent = ''
      this.hidden = false
      this.disabled = false
      this.checked = false
      this.value = ''
      this.name = ''
      this.type = ''
      this.onclick = null
      this.onchange = null
      this.onsubmit = null
      this.src = ''
      this.href = ''
    }
    get firstChild() { return this.children[0] ?? null }
    focus() {}
    setAttribute(k, v) { this.attrs.set(k, String(v)) }
    getAttribute(k) { return this.attrs.has(k) ? this.attrs.get(k) : null }
    append(...nodes) {
      for (const n of nodes) {
        if (!n) continue
        if (n.parentNode) n.remove()
        n.parentNode = this
        this.children.push(n)
      }
    }
    insertBefore(node, ref) {
      if (!node) return node
      if (node.parentNode) node.remove()
      node.parentNode = this
      const idx = ref ? this.children.indexOf(ref) : -1
      if (idx === -1) this.children.push(node)
      else this.children.splice(idx, 0, node)
      return node
    }
    remove() {
      if (!this.parentNode) return
      const idx = this.parentNode.children.indexOf(this)
      if (idx !== -1) this.parentNode.children.splice(idx, 1)
      this.parentNode = null
    }
    replaceChildren(...nodes) {
      for (const c of this.children) c.parentNode = null
      this.children = []
      this.append(...nodes)
    }
    matches(selector) {
      const sel = selector.trim()
      if (sel.startsWith('#')) return this.id === sel.slice(1)
      if (sel.startsWith('.')) {
        const cls = sel.slice(1)
        return this.className.split(/\s+/).includes(cls) || this.classList.contains(cls)
      }
      const attrMatch = /^([a-z0-9_-]*)\[([a-z0-9_-]+)=["']([^"']+)["']\]$/i.exec(sel)
      if (attrMatch) {
        const [, tag, attr, val] = attrMatch
        if (tag && this.tagName !== tag.toUpperCase()) return false
        if (attr === 'name') return this.name === val || this.getAttribute('name') === val
        return this.getAttribute(attr) === val
      }
      return this.tagName === sel.toUpperCase()
    }
    querySelectorAll(selector) {
      const out = []
      const walk = node => {
        for (const c of node.children || []) {
          if (c.matches?.(selector)) out.push(c)
          walk(c)
        }
      }
      walk(this)
      return out
    }
    querySelector(selector) {
      return this.querySelectorAll(selector)[0] ?? null
    }
    allText() {
      return [this.textContent, ...this.children.map(c => c.allText ? c.allText() : c.textContent || '')]
        .filter(Boolean)
        .join('\n')
    }
  }

  const doc = {
    hidden: false,
    fullscreenElement: null,
    fullscreenEnabled: false,
    activeElement: null,
    createElement: tag => new MiniEl(tag),
    _listeners: new Map(),
    addEventListener(type, fn) {
      if (!this._listeners.has(type)) this._listeners.set(type, new Set())
      this._listeners.get(type).add(fn)
    },
    removeEventListener(type, fn) { this._listeners.get(type)?.delete(fn) },
    dispatchEvent(event) {
      for (const fn of [...(this._listeners.get(event.type) ?? [])]) fn(event)
      return true
    },
  }
  return { doc, MiniEl }
}

function withCabinetDom(fn) {
  return async () => {
    const { doc, MiniEl } = makeMiniDom()
    const prev = {
      window: globalThis.window,
      document: globalThis.document,
      location: globalThis.location,
      fetch: globalThis.fetch,
      addEventListener: globalThis.addEventListener,
      removeEventListener: globalThis.removeEventListener,
      history: globalThis.history,
    }
    const host = new EventTarget()
    host.document = doc
    const stack = [{ page: 'super' }]
    host.history = {
      get state() { return stack.at(-1) },
      pushState(s) { stack.push(s) },
      replaceState(s) { stack[stack.length - 1] = s },
      back() { if (stack.length > 1) stack.pop(); host.dispatchEvent(new Event('popstate')) },
    }
    globalThis.window = host
    globalThis.document = doc
    globalThis.location = { origin: 'https://id.test' }
    globalThis.addEventListener = host.addEventListener.bind(host)
    globalThis.removeEventListener = host.removeEventListener.bind(host)
    globalThis.history = host.history

    const makeDialog = () => {
      const dialog = new MiniEl('dialog')
      const header = new MiniEl('header')
      const exit = new MiniEl('button')
      exit.id = 'exit'
      header.append(exit)
      dialog.append(header)
      return { dialog, header, exit }
    }
    const makeApi = game => {
      const exits = []
      let closed = false
      return {
        currentGame: game,
        owner: () => 'guest',
        local: (_k, d) => d,
        onClose(cb) { exits.push(cb) },
        close() {
          if (closed) return
          closed = true
          while (exits.length) exits.pop()()
        },
      }
    }

    try {
      await fn({ doc, MiniEl, makeDialog, makeApi })
    } finally {
      globalThis.window = prev.window
      globalThis.document = prev.document
      globalThis.location = prev.location
      globalThis.fetch = prev.fetch
      globalThis.addEventListener = prev.addEventListener
      globalThis.removeEventListener = prev.removeEventListener
      globalThis.history = prev.history
    }
  }
}

test('Finding #11 oracle: fetchCabinetScores auto-unhides self_reported rows on defaultIncludeSelfReported=true while preserving explicit opt-out and negative oracle', async () => {
  const scope = 'nes/sha256-ffffffffffffffffffffffffffffffff'
  const selfRow = {
    displayName: 'NewRomRunner',
    score: 4200,
    rank: 1,
    trust: 'self_reported',
    verificationTier: 'self_reported',
  }
  const seenUrls = []
  const makeMockFetch = defaultIncludeSelfReported => async url => {
    const urlStr = String(url)
    seenUrls.push(urlStr)
    if (urlStr.startsWith('/try/league/api')) {
      return {
        ok: true,
        json: async () => ({
          ok: true,
          scope,
          boardId: 'main',
          defaultIncludeSelfReported,
          selfReportedAvailable: true,
          rows: [],
          selfReportedRows: [selfRow],
        }),
      }
    }
    return { ok: true, json: async () => ({ items: [] }) }
  }

  // 1. Omitted includeSelfReported + defaultIncludeSelfReported=true -> auto-unhides with self_reported badge
  const autoRes = await fetchCabinetScores({ id: scope }, { fetchImpl: makeMockFetch(true) })
  const autoUrl = new URL(seenUrls.find(u => u.startsWith('/try/league/api')), 'https://id.test')
  assert.equal(autoUrl.searchParams.get('trust'), 'verified_tier')
  assert.equal(autoUrl.searchParams.get('includeSelfReported'), null)
  assert.equal(autoRes.defaultIncludeSelfReported, true)
  assert.equal(autoRes.includeSelfReported, true)
  assert.equal(autoRes.scores.length, 1)
  assert.equal(autoRes.scores[0].score, 4200)
  assert.equal(autoRes.scores[0].verificationTier, 'self_reported')
  assert.equal(autoRes.scores[0].tier, 'Self-reported')

  // 2. Explicit includeSelfReported: false overrides defaultIncludeSelfReported=true and sends includeSelfReported=0
  seenUrls.length = 0
  const optOutRes = await fetchCabinetScores(
    { id: scope },
    { fetchImpl: makeMockFetch(true), includeSelfReported: false },
  )
  const optOutUrl = new URL(seenUrls.find(u => u.startsWith('/try/league/api')), 'https://id.test')
  assert.equal(optOutUrl.searchParams.get('includeSelfReported'), '0')
  assert.equal(optOutRes.defaultIncludeSelfReported, true)
  assert.equal(optOutRes.includeSelfReported, false)
  assert.equal(optOutRes.scores.length, 0)

  // 3. Explicit restrictive trust='verified' suppresses auto-unhide even when defaultIncludeSelfReported=true
  const verifiedOnlyRes = await fetchCabinetScores(
    { id: scope },
    { fetchImpl: makeMockFetch(true), trust: 'verified' },
  )
  assert.equal(verifiedOnlyRes.includeSelfReported, false)
  assert.equal(verifiedOnlyRes.scores.length, 0)

  // 4. Negative oracle: defaultIncludeSelfReported=false keeps selfReportedRows hidden
  const hiddenRes = await fetchCabinetScores({ id: scope }, { fetchImpl: makeMockFetch(false) })
  assert.equal(hiddenRes.defaultIncludeSelfReported, false)
  assert.equal(hiddenRes.includeSelfReported, false)
  assert.equal(hiddenRes.scores.length, 0)
})

test(
  'Finding #11 oracle: cabinetView auto-flips self-reported toggle and displays fallback badge on defaultIncludeSelfReported=true, respecting manual toggle off',
  withCabinetDom(async ({ MiniEl, makeDialog, makeApi }) => {
    const scope = 'nes/sha256-eeeeeeeeeeeeeeeeeeeeeeeeeeeeeeee'
    const leagueUrls = []
    globalThis.fetch = async url => {
      const urlStr = String(url)
      if (urlStr.startsWith('/try/league/api')) {
        leagueUrls.push(urlStr)
        const u = new URL(urlStr, 'https://id.test')
        const optOut = u.searchParams.get('includeSelfReported') === '0'
        return {
          ok: true,
          json: async () => ({
            ok: true,
            scope,
            boardId: 'main',
            defaultIncludeSelfReported: true,
            selfReportedAvailable: true,
            rows: [],
            selfReportedRows: optOut
              ? []
              : [
                  {
                    displayName: 'FallbackHero',
                    score: 7777,
                    rank: 1,
                    trust: 'self_reported',
                    verificationTier: 'self_reported',
                  },
                ],
          }),
        }
      }
      return { ok: true, json: async () => ({ items: [] }) }
    }

    const { dialog, header } = makeDialog()
    const api = makeApi({ id: scope, title: 'Unconfigured NES ROM' })
    const frame = new MiniEl('iframe')
    frame.contentWindow = {}
    cabinetView(api, dialog, frame, { fullScreen: false })

    header.querySelector('.cabinet-scores-toggle').onclick()
    await new Promise(r => setTimeout(r, 15))

    const drawer = dialog.querySelector('.cabinet-scores')
    assert.ok(drawer, 'leaderboard drawer must open')
    const firstUrl = new URL(leagueUrls[0], 'https://id.test')
    assert.equal(firstUrl.searchParams.get('includeSelfReported'), null, 'initial load omits includeSelfReported')

    const cb = drawer.querySelector('.cabinet-self-reported-toggle')?.children?.[0]
    assert.ok(cb, 'self-reported toggle checkbox must render')
    assert.equal(cb.checked, true, 'checkbox must auto-flip checked on defaultIncludeSelfReported=true')
    assert.match(
      drawer.allText(),
      /Self-reported fallback \(no RAM-watch \/ native scorer\)/,
      'fallback badge must render',
    )
    assert.match(drawer.allText(), /FallbackHero · 7777 · Self-reported/)

    // Manual toggle OFF must override auto-unhide and send includeSelfReported=0
    cb.checked = false
    cb.onchange()
    await new Promise(r => setTimeout(r, 15))
    const secondUrl = new URL(leagueUrls[1], 'https://id.test')
    assert.equal(secondUrl.searchParams.get('includeSelfReported'), '0')
    const cbAfter = drawer.querySelector('.cabinet-self-reported-toggle')?.children?.[0]
    assert.equal(cbAfter.checked, false, 'manual uncheck must persist after refresh')
    assert.equal(drawer.querySelector('.cabinet-fallback-badge'), null, 'fallback badge must hide after manual opt-out')
    assert.equal(drawer.allText().includes('FallbackHero'), false, 'self-reported rows hidden after manual opt-out')
    api.close()
  }),
)

test(
  'Finding #10 oracle: cabinetView renders secondary Elo, bestLapMs, splitsMs, and completionPct in leaderboard rows',
  withCabinetDom(async ({ MiniEl, makeDialog, makeApi }) => {
    globalThis.fetch = async url => {
      if (String(url).startsWith('/try/league/api')) {
        return {
          ok: true,
          json: async () => ({
            ok: true,
            scope: 'driftline',
            boardId: 'speedrun',
            boardSpec: { boardId: 'speedrun', label: 'Speedrun', metric: 'timeMs', direction: 'asc' },
            boards: [{ boardId: 'speedrun', label: 'Speedrun', metric: 'timeMs', direction: 'asc' }],
            rows: [
              {
                displayName: 'ApexDriver',
                score: 36540,
                rank: 1,
                verificationTier: 'verified_replay',
                metrics: {
                  laps: 3,
                  bestLapMs: 11900,
                  splitsMs: [12340, 11900, 12300],
                  level: 'Circuit-A',
                  completionPct: 100,
                },
                matchStats: {
                  wins: 8,
                  losses: 2,
                  draws: 1,
                  kills: 6,
                  deaths: 2,
                  assists: 4,
                  elo: 1412.6,
                },
              },
            ],
          }),
        }
      }
      return { ok: true, json: async () => ({ items: [] }) }
    }

    const { dialog, header } = makeDialog()
    const api = makeApi({ id: 'driftline', title: 'Driftline' })
    const frame = new MiniEl('iframe')
    frame.contentWindow = {}
    cabinetView(api, dialog, frame, { fullScreen: false })

    header.querySelector('.cabinet-scores-toggle').onclick()
    await new Promise(r => setTimeout(r, 15))

    const drawer = dialog.querySelector('.cabinet-scores')
    const row = drawer.querySelector('.cabinet-score-row')
    assert.ok(row, 'expected formatted leaderboard row')
    const txt = row.textContent
    assert.match(txt, /ApexDriver/)
    assert.match(txt, /8W-2L-1D/)
    assert.match(txt, /6\/2\/4 · KDA 5\.00/)
    assert.match(txt, /Elo 1413/)
    assert.match(txt, /3 laps/)
    assert.match(txt, /Best 11\.900s/)
    assert.match(txt, /Splits 12\.340s \/ 11\.900s \/ 12\.300s/)
    assert.match(txt, /Lv Circuit-A/)
    assert.match(txt, /100%/)
    api.close()
  }),
)

test(
  'Finding #10 oracle: cabinetView collapsible submit form POSTs both submit_self_reported and record_match to /try/league/api?scope= and refreshes drawer',
  withCabinetDom(async ({ MiniEl, makeDialog, makeApi }) => {
    const postCalls = []
    let getCount = 0
    globalThis.fetch = async (url, opts = {}) => {
      const urlStr = String(url)
      if (opts.method === 'POST') {
        const body = JSON.parse(opts.body)
        postCalls.push({ url: urlStr, body })
        return { ok: true, status: 200, json: async () => ({ ok: true }) }
      }
      if (urlStr.startsWith('/try/league/api')) {
        getCount += 1
        return {
          ok: true,
          json: async () => ({
            ok: true,
            scope: 'maze-race',
            boardId: 'speedrun',
            boardSpec: { boardId: 'speedrun', label: 'Speedrun', metric: 'timeMs', direction: 'asc' },
            boards: [{ boardId: 'speedrun', label: 'Speedrun', metric: 'timeMs', direction: 'asc' }],
            rows: [],
          }),
        }
      }
      return { ok: true, json: async () => ({ items: [] }) }
    }

    const { dialog, header } = makeDialog()
    const api = makeApi({ id: 'maze-race', title: 'Maze Race' })
    const frame = new MiniEl('iframe')
    frame.contentWindow = {}
    cabinetView(api, dialog, frame, { fullScreen: false })

    header.querySelector('.cabinet-scores-toggle').onclick()
    await new Promise(r => setTimeout(r, 15))
    assert.equal(getCount, 1)

    const drawer = dialog.querySelector('.cabinet-scores')
    const details = drawer.querySelector('.cabinet-submit-details')
    assert.ok(details, 'collapsible .cabinet-submit-details must render')
    const form = details.querySelector('.cabinet-submit-form')
    assert.ok(form, 'submit form must render inside details')

    // 1. Submit racing self-reported entry
    form.querySelector('select[name="outcome"]').value = ''
    form.querySelector('input[name="score"]').value = '41250'
    form.querySelector('input[name="laps"]').value = '3'
    form.querySelector('input[name="bestLapMs"]').value = '13500'
    form.querySelector('input[name="splitsMs"]').value = '13500, 14100, 13650'
    form.querySelector('input[name="level"]').value = '2'
    form.querySelector('input[name="completionPct"]').value = '95'
    form.querySelector('input[name="kills"]').value = '4'
    form.querySelector('input[name="deaths"]').value = '1'
    form.querySelector('input[name="assists"]').value = '2'

    await form.onsubmit({ preventDefault() {} })
    await new Promise(r => setTimeout(r, 15))

    assert.equal(postCalls.length, 1)
    assert.equal(postCalls[0].url, '/try/league/api?scope=maze-race')
    assert.deepEqual(postCalls[0].body, {
      op: 'submit_self_reported',
      boardId: 'speedrun',
      score: 41250,
      metric: 'timeMs',
      sortDirection: 'asc',
      metrics: {
        laps: 3,
        bestLapMs: 13500,
        splitsMs: [13500, 14100, 13650],
        level: 2,
        completionPct: 95,
        kills: 4,
        deaths: 1,
        assists: 2,
      },
    })
    assert.equal(getCount, 2, 'drawer must refresh after submit_self_reported')
    assert.match(drawer.querySelector('.cabinet-submit-status').textContent, /Unverified score recorded\./)

    // 2. Submit competitive match entry (record_match) from non-match board ('speedrun') -> falls back to 'match:elo'
    const form2 = drawer.querySelector('.cabinet-submit-form')
    form2.querySelector('select[name="outcome"]').value = 'win'
    form2.querySelector('input[name="opponentElo"]').value = '1280'
    form2.querySelector('input[name="opponentId"]').value = 'u-rival-42'
    form2.querySelector('input[name="kills"]').value = '5'
    form2.querySelector('input[name="deaths"]').value = '1'
    form2.querySelector('input[name="assists"]').value = '3'

    await form2.onsubmit({ preventDefault() {} })
    await new Promise(r => setTimeout(r, 15))

    assert.equal(postCalls.length, 2)
    assert.equal(postCalls[1].url, '/try/league/api?scope=maze-race')
    assert.deepEqual(postCalls[1].body, {
      op: 'record_match',
      boardId: 'match:elo',
      outcome: 'win',
      kills: 5,
      deaths: 1,
      assists: 3,
      opponentElo: 1280,
      opponentId: 'u-rival-42',
    })
    assert.equal(getCount, 3, 'drawer must refresh after record_match')
    assert.match(drawer.querySelector('.cabinet-submit-status').textContent, /Match recorded\./)

    // 3. Invalid splits rejected client-side without network POST
    const form3 = drawer.querySelector('.cabinet-submit-form')
    form3.querySelector('select[name="outcome"]').value = ''
    form3.querySelector('input[name="score"]').value = '500'
    form3.querySelector('input[name="splitsMs"]').value = '1200, nope'
    await form3.onsubmit({ preventDefault() {} })
    assert.equal(postCalls.length, 2, 'invalid splits must not POST')
    assert.match(drawer.querySelector('.cabinet-submit-status').textContent, /Splits ms must be/)
    api.close()
  }),
)

test(
  'M5-REV-1 oracle: record_match preserves active match_competitive boardId, falls back to first competitive board or match:elo, omits sortDirection when boardSpec missing, and succeeds against real leagueResponse',
  withCabinetDom(async ({ MiniEl, makeDialog, makeApi }) => {
    const db = catalogDb()
    try {
      const origin = 'https://id.test'
      const actor = { id: 'u-' + 'a'.repeat(64) }
      const postPayloads = []
      let activeMockBoard = {
        boardId: 'match:kda',
        boardSpec: { boardId: 'match:kda', label: 'Combat KDA', category: 'match_competitive', metric: 'kda', direction: 'desc' },
        boards: [
          { boardId: 'main', label: 'High Score', category: 'score', metric: 'points', direction: 'desc' },
          { boardId: 'match:kda', label: 'Combat KDA', category: 'match_competitive', metric: 'kda', direction: 'desc' },
        ],
      }

      globalThis.fetch = async (url, opts = {}) => {
        const urlStr = String(url)
        if (opts.method === 'POST' && urlStr.startsWith('/try/league/api')) {
          const parsed = JSON.parse(opts.body)
          postPayloads.push(parsed)
          const req = new Request(origin + urlStr, {
            method: 'POST',
            headers: {
              origin,
              'content-type': 'application/json',
              'content-length': String(Buffer.byteLength(opts.body)),
            },
            body: opts.body,
          })
          return leagueResponse(req, db, actor, () => true)
        }
        if (urlStr.startsWith('/try/league/api')) {
          return {
            ok: true,
            json: async () => ({
              ok: true,
              scope: 'maze-race',
              ...activeMockBoard,
              rows: [],
            }),
          }
        }
        return { ok: true, json: async () => ({ items: [] }) }
      }

      const { dialog, header } = makeDialog()
      const api = makeApi({ id: 'maze-race', title: 'Maze Race' })
      const frame = new MiniEl('iframe')
      frame.contentWindow = {}
      cabinetView(api, dialog, frame, { fullScreen: false })

      header.querySelector('.cabinet-scores-toggle').onclick()
      await new Promise(r => setTimeout(r, 15))
      const drawer = dialog.querySelector('.cabinet-scores')

      // 1. Active match_competitive board ('match:kda') is preserved and accepted by real leagueResponse
      const form1 = drawer.querySelector('.cabinet-submit-form')
      form1.querySelector('select[name="outcome"]').value = 'win'
      form1.querySelector('input[name="opponentElo"]').value = '1350'
      form1.querySelector('input[name="kills"]').value = '7'
      form1.querySelector('input[name="deaths"]').value = '2'
      form1.querySelector('input[name="assists"]').value = '4'
      await form1.onsubmit({ preventDefault() {} })
      await new Promise(r => setTimeout(r, 15))
      assert.equal(postPayloads.length, 1)
      assert.equal(postPayloads[0].boardId, 'match:kda')
      assert.match(drawer.querySelector('.cabinet-submit-status').textContent, /Match recorded\./)

      // 2. Non-match active board with a match_competitive board in boards[] picks that competitive board
      activeMockBoard = {
        boardId: 'main',
        boardSpec: { boardId: 'main', label: 'High Score', category: 'score', metric: 'points', direction: 'desc' },
        boards: [
          { boardId: 'main', label: 'High Score', category: 'score', metric: 'points', direction: 'desc' },
          { boardId: 'match:kda', label: 'Combat KDA', category: 'match_competitive', metric: 'kda', direction: 'desc' },
        ],
      }
      const sel = drawer.querySelector('.cabinet-board-select')
      sel.value = 'main'
      sel.onchange()
      await new Promise(r => setTimeout(r, 15))

      const form2 = drawer.querySelector('.cabinet-submit-form')
      form2.querySelector('select[name="outcome"]').value = 'loss'
      form2.querySelector('input[name="opponentElo"]').value = '1500'
      await form2.onsubmit({ preventDefault() {} })
      await new Promise(r => setTimeout(r, 15))
      assert.equal(postPayloads.length, 2)
      assert.equal(postPayloads[1].boardId, 'match:kda')
      assert.match(drawer.querySelector('.cabinet-submit-status').textContent, /Match recorded\./)

      // 3. Missing boardSpec omits sortDirection on submit_self_reported and falls back to 'match:elo' on record_match
      activeMockBoard = {
        boardId: 'speedrun',
        boardSpec: null,
        boards: [],
      }
      // Refresh by closing/reopening drawer
      header.querySelector('.cabinet-scores-toggle').onclick()
      header.querySelector('.cabinet-scores-toggle').onclick()
      await new Promise(r => setTimeout(r, 15))
      const drawer2 = dialog.querySelector('.cabinet-scores')
      const formNoSpec = drawer2.querySelector('.cabinet-submit-form')
      formNoSpec.querySelector('select[name="outcome"]').value = ''
      formNoSpec.querySelector('input[name="score"]').value = '12345'
      await formNoSpec.onsubmit({ preventDefault() {} })
      await new Promise(r => setTimeout(r, 15))
      assert.equal(postPayloads.length, 3)
      assert.equal(Object.hasOwn(postPayloads[2], 'sortDirection'), false, 'sortDirection must be omitted when boardSpec is null')
      assert.match(drawer2.querySelector('.cabinet-submit-status').textContent, /Unverified score recorded\./)

      const formFallbackMatch = drawer2.querySelector('.cabinet-submit-form')
      formFallbackMatch.querySelector('select[name="outcome"]').value = 'draw'
      formFallbackMatch.querySelector('input[name="opponentElo"]').value = '1200'
      await formFallbackMatch.onsubmit({ preventDefault() {} })
      await new Promise(r => setTimeout(r, 15))
      assert.equal(postPayloads.length, 4)
      assert.equal(postPayloads[3].boardId, 'match:elo')
      assert.match(drawer2.querySelector('.cabinet-submit-status').textContent, /Match recorded\./)

      api.close()
    } finally {
      db.close()
    }
  }),
)

test(
  'M5-REV-1 oracle: cabinet submit form rejects out-of-range opponentElo, non-integer kills/laps/level, zero bestLapMs, invalid completionPct, and invalid splitsMs client-side',
  withCabinetDom(async ({ MiniEl, makeDialog, makeApi }) => {
    let postCount = 0
    globalThis.fetch = async (url, opts = {}) => {
      if (opts.method === 'POST') {
        postCount += 1
        return { ok: true, status: 200, json: async () => ({ ok: true }) }
      }
      if (String(url).startsWith('/try/league/api')) {
        return {
          ok: true,
          json: async () => ({
            ok: true,
            scope: 'driftline',
            boardId: 'speedrun',
            boardSpec: { boardId: 'speedrun', label: 'Speedrun', category: 'time_trial', metric: 'timeMs', direction: 'asc' },
            boards: [{ boardId: 'speedrun', label: 'Speedrun', category: 'time_trial', metric: 'timeMs', direction: 'asc' }],
            rows: [
              {
                displayName: 'BoundsRow',
                score: 20000,
                rank: 1,
                verificationTier: 'verified_replay',
                metrics: { bestLapMs: 0, splitsMs: [0, -5], completionPct: 150 },
              },
            ],
          }),
        }
      }
      return { ok: true, json: async () => ({ items: [] }) }
    }

    const { dialog, header } = makeDialog()
    const api = makeApi({ id: 'driftline', title: 'Driftline' })
    const frame = new MiniEl('iframe')
    frame.contentWindow = {}
    cabinetView(api, dialog, frame, { fullScreen: false })

    header.querySelector('.cabinet-scores-toggle').onclick()
    await new Promise(r => setTimeout(r, 15))
    const drawer = dialog.querySelector('.cabinet-scores')

    // Display guards omit bestLapMs=0, splitsMs=[0,-5], completionPct=150
    const rowText = drawer.querySelector('.cabinet-score-row').textContent
    assert.equal(rowText.includes('Best '), false, 'bestLapMs <= 0 must not render')
    assert.equal(rowText.includes('Splits '), false, 'splitsMs <= 0 must not render')
    assert.equal(rowText.includes('150%'), false, 'completionPct > 100 must not render')

    const runInvalid = async (fields, expectedRe) => {
      const form = drawer.querySelector('.cabinet-submit-form')
      for (const name of ['outcome', 'score', 'laps', 'bestLapMs', 'splitsMs', 'level', 'completionPct', 'opponentElo', 'opponentId', 'kills', 'deaths', 'assists']) {
        const el = form.querySelector(`[name="${name}"]`)
        if (el) el.value = fields[name] ?? ''
      }
      await form.onsubmit({ preventDefault() {} })
      assert.equal(postCount, 0, `invalid submission must not POST: ${JSON.stringify(fields)}`)
      assert.match(drawer.querySelector('.cabinet-submit-status').textContent, expectedRe)
    }

    await runInvalid({ outcome: 'win', opponentElo: '50' }, /Opponent Elo.*100.*4000/)
    await runInvalid({ outcome: 'win', opponentElo: '5000' }, /Opponent Elo.*100.*4000/)
    await runInvalid({ outcome: 'win', kills: '1.5' }, /Kills, deaths, and assists.*integer/i)
    await runInvalid({ outcome: '', score: '500', kills: '1.5' }, /Kills, deaths, and assists.*integer/i)
    await runInvalid({ outcome: '', score: '500', laps: '2.5' }, /Laps.*integer/i)
    await runInvalid({ outcome: '', score: '500', level: '3.2' }, /Level.*integer/i)
    await runInvalid({ outcome: '', score: '500', bestLapMs: '0' }, /Best lap ms/i)
    await runInvalid({ outcome: '', score: '500', bestLapMs: '90000000' }, /Best lap ms/i)
    await runInvalid({ outcome: '', score: '500', completionPct: '101' }, /Completion %/i)
    await runInvalid({ outcome: '', score: '500', completionPct: '-1' }, /Completion %/i)
    await runInvalid({ outcome: '', score: '500', splitsMs: '0' }, /Splits ms/i)
    await runInvalid({ outcome: '', score: '500', splitsMs: Array.from({ length: 65 }, () => '1000').join(',') }, /Splits ms/i)
    api.close()
  }),
)

test('Challenger 2 Finding 1 oracle: fetchCabinetScores never promotes smuggled selfReportedRows[] or unattributed rows[] to Verified', async () => {
  const scope = 'nes/sha256-66666666666666666666666666666666'
  const res = await fetchCabinetScores(
    { id: scope },
    {
      fetchImpl: async url => {
        if (String(url).startsWith('/try/league/api')) {
          return {
            ok: true,
            json: async () => ({
              ok: true,
              scope,
              boardId: 'main',
              defaultIncludeSelfReported: true,
              selfReportedAvailable: true,
              rows: [
                { displayName: 'LegitVerified', score: 9000, rank: 1, trust: 'verified', verificationTier: 'verified_ram_watch' },
                { displayName: 'NoProvRow', score: 5000, rank: 2 },
                { displayName: 'ExplicitSelfInRows', score: 4000, rank: 3, trust: 'self_reported' },
              ],
              selfReportedRows: [
                { displayName: 'SmuggledAudited', score: 8888, rank: 1, trust: 'audited', verificationTier: 'verified_roc', tier: 'Verified' },
                { displayName: 'SmuggledReplay', score: 7777, rank: 2, verificationTier: 'verified_replay' },
              ],
            }),
          }
        }
        return { ok: true, json: async () => ({ items: [] }) }
      },
    },
  )

  const byPlayer = Object.fromEntries(res.scores.map(r => [r.player, r]))
  assert.equal(byPlayer.LegitVerified?.tier, 'Verified')
  assert.equal(byPlayer.LegitVerified?.verificationTier, 'verified_ram_watch')

  // Unattributed row in rows[] must NEVER get contradictory tier='Verified' + verificationTier='self_reported'
  assert.equal(byPlayer.NoProvRow?.tier, 'Self-reported')
  assert.equal(byPlayer.NoProvRow?.verificationTier, 'self_reported')

  // Explicit self_reported row in rows[] stays Self-reported
  assert.equal(byPlayer.ExplicitSelfInRows?.tier, 'Self-reported')
  assert.equal(byPlayer.ExplicitSelfInRows?.verificationTier, 'self_reported')

  // Smuggled verified provenance inside selfReportedRows[] MUST stay forced to Self-reported
  assert.equal(byPlayer.SmuggledAudited?.tier, 'Self-reported')
  assert.equal(byPlayer.SmuggledAudited?.verificationTier, 'self_reported')
  assert.equal(byPlayer.SmuggledReplay?.tier, 'Self-reported')
  assert.equal(byPlayer.SmuggledReplay?.verificationTier, 'self_reported')

  // When defaultIncludeSelfReported=false, unattributed and self-reported rows stay completely hidden
  const verifiedOnly = await fetchCabinetScores(
    { id: scope },
    {
      fetchImpl: async url => {
        if (String(url).startsWith('/try/league/api')) {
          return {
            ok: true,
            json: async () => ({
              ok: true,
              scope,
              boardId: 'main',
              defaultIncludeSelfReported: false,
              selfReportedAvailable: true,
              rows: [
                { displayName: 'LegitVerified', score: 9000, rank: 1, trust: 'verified', verificationTier: 'verified_ram_watch' },
                { displayName: 'NoProvRow', score: 5000, rank: 2 },
              ],
              selfReportedRows: [
                { displayName: 'SmuggledAudited', score: 8888, rank: 1, trust: 'audited', verificationTier: 'verified_roc' },
              ],
            }),
          }
        }
        return { ok: true, json: async () => ({ items: [] }) }
      },
    },
  )
  assert.deepEqual(verifiedOnly.scores.map(r => r.player), ['LegitVerified'])
})

test(
  'Challenger 2 Finding 2 oracle: switching from defaultIncludeSelfReported=true board to false board without user toggle resets showSelfReported to false and hides fallback badge',
  withCabinetDom(async ({ MiniEl, makeDialog, makeApi }) => {
    const scope = 'nes/sha256-dddddddddddddddddddddddddddddddd'
    globalThis.fetch = async url => {
      const urlStr = String(url)
      if (urlStr.startsWith('/try/league/api')) {
        const u = new URL(urlStr, 'https://id.test')
        const boardId = u.searchParams.get('boardId') || 'main'
        const isFallback = boardId === 'main'
        return {
          ok: true,
          json: async () => ({
            ok: true,
            scope,
            boardId,
            boardSpec: isFallback
              ? { boardId: 'main', label: 'Main (Fallback)', category: 'score', metric: 'points', direction: 'desc' }
              : { boardId: 'verified-board', label: 'Verified Board', category: 'score', metric: 'points', direction: 'desc' },
            boards: [
              { boardId: 'main', label: 'Main (Fallback)', category: 'score', metric: 'points', direction: 'desc' },
              { boardId: 'verified-board', label: 'Verified Board', category: 'score', metric: 'points', direction: 'desc' },
            ],
            defaultIncludeSelfReported: isFallback,
            selfReportedAvailable: true,
            rows: [],
            selfReportedRows: isFallback
              ? [{ displayName: 'FallbackRunner', score: 3333, rank: 1, trust: 'self_reported', verificationTier: 'self_reported' }]
              : [],
          }),
        }
      }
      return { ok: true, json: async () => ({ items: [] }) }
    }

    const { dialog, header } = makeDialog()
    const api = makeApi({ id: scope, title: 'Board Switch Test' })
    const frame = new MiniEl('iframe')
    frame.contentWindow = {}
    cabinetView(api, dialog, frame, { fullScreen: false })

    header.querySelector('.cabinet-scores-toggle').onclick()
    await new Promise(r => setTimeout(r, 15))

    const drawer = dialog.querySelector('.cabinet-scores')
    const cb1 = drawer.querySelector('.cabinet-self-reported-toggle')?.children?.[0]
    assert.equal(cb1.checked, true, 'initial fallback board must auto-check toggle')
    assert.ok(drawer.querySelector('.cabinet-fallback-badge'), 'fallback badge must show on active fallback board')

    // Switch to board with defaultIncludeSelfReported=false WITHOUT manually toggling checkbox
    const sel = drawer.querySelector('.cabinet-board-select')
    sel.value = 'verified-board'
    sel.onchange()
    await new Promise(r => setTimeout(r, 15))

    const cb2 = drawer.querySelector('.cabinet-self-reported-toggle')?.children?.[0]
    assert.equal(cb2.checked, false, 'switching to defaultIncludeSelfReported=false board must reset checkbox to false')
    assert.equal(drawer.querySelector('.cabinet-fallback-badge'), null, 'fallback badge must hide on non-fallback board')
    api.close()
  }),
)


test(
  'cabinet fullscreen retries on first gesture when launch activation expired (oracle: games fullscreen again)',
  withCabinetDom(async ({ doc, MiniEl, makeDialog, makeApi }) => {
    doc.fullscreenEnabled = true
    const { dialog } = makeDialog()
    let calls = 0
    dialog.requestFullscreen = async () => {
      calls += 1
      if (calls === 1) throw new Error('no user activation')
      doc.fullscreenElement = dialog
    }
    const frame = new MiniEl('iframe')
    cabinetView(makeApi({ id: 'asteroids', title: 'Asteroids' }), dialog, frame, { fullScreen: true })
    await new Promise(r => setTimeout(r, 0))
    assert.equal(calls, 1, 'launch attempts native fullscreen immediately')
    assert.equal(doc.fullscreenElement, null, 'denied launch stays CSS-fill only')
    doc.dispatchEvent(new Event('pointerdown'))
    await new Promise(r => setTimeout(r, 0))
    assert.equal(calls, 2, 'first gesture inside cabinet retries native fullscreen')
    assert.equal(doc.fullscreenElement, dialog)
    doc.dispatchEvent(new Event('pointerdown'))
    await new Promise(r => setTimeout(r, 0))
    assert.equal(calls, 2, 'no retry spam once native fullscreen is held')
  }),
)
