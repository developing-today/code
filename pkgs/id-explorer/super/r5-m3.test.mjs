import assert from 'node:assert/strict'
import fs from 'node:fs'
import path from 'node:path'
import test from 'node:test'
import {fileURLToPath} from 'node:url'
import {cabinetBack, cabinetURL, cabinetView, fetchCabinetScores, isReplayCapable} from './cabinet.mjs'
import {createSuperBackHandler} from './main.mjs'
import {createRunSyncClient, isPoolExcludedId, normalizeRunConsent, readRunConsent} from '../player/replay-viewer.mjs'
import {createAppServices} from '../player/club/app-services.mjs'
import {mountScorebook} from '../player/club/scores.mjs'

const here = path.dirname(fileURLToPath(import.meta.url))
const read = rel => fs.readFileSync(path.join(here, rel), 'utf8')

test('R5-M3 • createSuperBackHandler unwinds layers in exact priority order and respects locked gates', () => {
  const events = []
  let layoutOpen = true
  let composeHidden = false
  let replaySheet = {
    querySelector: () => ({click: () => { events.push('close-replay'); replaySheet = null }}),
  }
  let drawer = {
    remove: () => { events.push('remove-drawer'); drawer = null },
  }
  let dialogOpen = true
  let exitHidden = false
  let roomClosed = false
  let identityLocked = false

  const doc = {
    getElementById: id => (id === 'layout-editor' ? {open: layoutOpen, close: () => { events.push('close-layout'); layoutOpen = false }} : null),
  }
  const dialog = {
    get open() { return dialogOpen },
    querySelector: sel => {
      if (sel === '.cabinet-replay-sheet') return replaySheet
      if (sel === '.cabinet-scores') return drawer
      if (sel === 'header .cabinet-scores-toggle[aria-expanded="true"]') return {click: () => { events.push('close-drawer'); drawer = null }}
      return null
    },
  }
  const compose = {get hidden() { return composeHidden }}
  const exitBtn = {get hidden() { return exitHidden }}

  const handleBack = createSuperBackHandler({
    documentRef: doc,
    dialog,
    compose,
    exitBtn,
    closeDialog: () => { events.push('close-dialog'); dialogOpen = false },
    dismissCompose: () => { events.push('dismiss-compose'); composeHidden = true },
    isRoomClosed: () => roomClosed,
    isIdentityLocked: () => identityLocked,
  })

  // 1. Layout editor first
  assert.equal(handleBack(), true)
  // 2. Compose second
  assert.equal(handleBack(), true)
  // 3. Inline replay sheet third
  assert.equal(handleBack(), true)
  // 4. Cabinet scores drawer fourth
  assert.equal(handleBack(), true)
  // 5. Locked dialog consumes Back without closing
  exitHidden = true
  assert.equal(handleBack(), true)
  assert.equal(dialogOpen, true)
  exitHidden = false
  identityLocked = true
  assert.equal(handleBack(), true)
  assert.equal(dialogOpen, true)
  identityLocked = false
  roomClosed = true
  assert.equal(handleBack(), true)
  assert.equal(dialogOpen, true)
  // 6. Unlocked dialog closes
  roomClosed = false
  assert.equal(handleBack(), true)
  assert.equal(dialogOpen, false)
  // 7. Root hotel returns false
  assert.equal(handleBack(), false)

  assert.deepEqual(events, [
    'close-layout',
    'dismiss-compose',
    'close-replay',
    'close-drawer',
    'close-dialog',
  ])
})

test('R5-M3 • createSuperBackHandler ignores closed dialog, ignores ••• menu, and swallows throwing closeDialog', () => {
  let menuClicked = false
  let drawerRemoved = false
  const closedDialogHandler = createSuperBackHandler({
    dialog: {
      open: false,
      querySelector: sel => {
        if (sel === '.cabinet-scores') return {remove: () => { drawerRemoved = true }}
        if (sel === 'header button[aria-expanded="true"]') return {click: () => { menuClicked = true }}
        return null
      },
    },
    closeDialog: () => { throw Error('boom') },
  })
  assert.equal(closedDialogHandler(), false)
  assert.equal(menuClicked, false)
  assert.equal(drawerRemoved, false)

  // Open dialog with expanded ••• menu (not .cabinet-scores-toggle) removes drawer without clicking •••
  const openMenuHandler = createSuperBackHandler({
    dialog: {
      open: true,
      querySelector: sel => {
        if (sel === '.cabinet-scores') return {remove: () => { drawerRemoved = true }}
        if (sel === 'header button[aria-expanded="true"]') return {click: () => { menuClicked = true }}
        if (sel === 'header .cabinet-scores-toggle[aria-expanded="true"]') return null
        return null
      },
    },
  })
  assert.equal(openMenuHandler(), true)
  assert.equal(menuClicked, false)
  assert.equal(drawerRemoved, true)

  // Throwing closeDialog is swallowed and still returns true
  const throwingHandler = createSuperBackHandler({
    dialog: {open: true, querySelector: () => null},
    closeDialog: () => { throw Error('already closed') },
  })
  assert.equal(throwingHandler(), true)
})

test('R5-M3 • cabinetURL appends return=super for all same-origin /try/ apps and preserves cabinet=1 rule', () => {
  const origin = 'https://id.test'
  const game = cabinetURL({id: 'asteroids', launch: '/try/player/?app=asteroids'}, origin)
  assert.equal(game.searchParams.get('return'), 'super')
  assert.equal(game.searchParams.get('cabinet'), '1')

  const irc = cabinetURL({id: 'irc', launch: '/try/player/?app=irc'}, origin)
  assert.equal(irc.searchParams.get('return'), 'super')
  assert.equal(irc.searchParams.get('cabinet'), null)

  assert.equal(cabinetURL({id: 'evil', launch: 'https://evil.example/try/player/'}, origin), null)
})

test('R5-M3 • cabinetBack defers history.back() when document is hidden until visible', () => {
  const host = new EventTarget()
  const doc = new EventTarget()
  doc.hidden = true
  host.document = doc
  const original = {room: 'hotel'}
  let backCalls = 0
  let closed = 0
  let release
  host.history = {
    state: original,
    pushState(s) { this.state = s },
    back() {
      backCalls++
      this.state = original
      host.dispatchEvent(new Event('popstate'))
    },
  }
  const api = {onClose(fn) { release = fn }, close() { closed++; release() }}
  cabinetBack(api, host)

  // Closing while hidden defers history.back()
  api.close()
  assert.equal(closed, 1)
  assert.equal(backCalls, 0)
  // Still hidden -> still deferred
  doc.dispatchEvent(new Event('visibilitychange'))
  assert.equal(backCalls, 0)
  // Visible -> pops exactly once
  doc.hidden = false
  doc.dispatchEvent(new Event('visibilitychange'))
  assert.equal(backCalls, 1)
  assert.equal(host.history.state, original)
  // Further visibility changes are no-ops
  doc.dispatchEvent(new Event('visibilitychange'))
  assert.equal(backCalls, 1)
})

test('R5-M3 • cabinetBack hidden close A -> open B -> visible -> close B leaves zero ghost history entry', () => {
  const host = new EventTarget()
  const doc = new EventTarget()
  doc.hidden = true
  host.document = doc
  const stack = [{room: 'hotel'}]
  let backCalls = 0
  host.history = {
    get state() { return stack.at(-1) },
    pushState(s) { stack.push(s) },
    replaceState(s) { stack[stack.length - 1] = s },
    back() {
      backCalls++
      if (stack.length > 1) stack.pop()
      host.dispatchEvent(new Event('popstate'))
    },
  }
  const makeApi = () => {
    let release = () => {}
    return {onClose(fn) { release = fn }, close() { release() }}
  }

  // Open A (stack depth 2) and close while hidden
  const apiA = makeApi()
  cabinetBack(apiA, host)
  assert.equal(stack.length, 2)
  apiA.close()
  assert.equal(backCalls, 0)

  // Open B while still hidden -> replaces A's entry instead of pushing a ghost entry
  const apiB = makeApi()
  cabinetBack(apiB, host)
  assert.equal(stack.length, 2)

  // Become visible -> B stays open and history does not pop
  doc.hidden = false
  doc.dispatchEvent(new Event('visibilitychange'))
  assert.equal(backCalls, 0)
  assert.equal(stack.length, 2)

  // Close B -> pops directly back to root hotel (no ghost entry!)
  apiB.close()
  assert.equal(backCalls, 1)
  assert.equal(stack.length, 1)
  assert.deepEqual(stack[0], {room: 'hotel'})
})

test('R5-M3 • fetchCabinetScores queries trust=all, aroundViewer=1, returns viewerRank #9,420 and excludes Pool', async () => {
  const owner = 'u-' + 'a'.repeat(64)
  const urls = []
  const res = await fetchCabinetScores({id: 'comet-rally'}, {
    owner,
    fetchImpl: async (url, opts) => {
      urls.push({url, opts})
      const u = new URL(url, 'https://id.test')
      if (u.pathname === '/try/league/api') {
        assert.equal(u.searchParams.get('trust'), 'all')
        assert.equal(u.searchParams.get('aroundViewer'), '1')
        assert.equal(u.searchParams.get('includeOffline'), '1')
        assert.equal(opts.credentials, 'same-origin')
        return {
          ok: true,
          json: async () => ({
            scope: 'comet-rally',
            totalPlayers: 10000,
            viewerRank: {rank: 9420, totalPlayers: 10000, score: 12, trust: 'self_reported'},
            viewerWindow: [{displayName: 'You', score: 12, rank: 9420, trust: 'self_reported'}],
            rows: [{displayName: 'Ace', score: 500, rank: 1, trust: 'verified'}],
          }),
        }
      }
      return {ok: true, json: async () => ({items: []})}
    },
  })
  assert.equal(res.totalPlayers, 10000)
  assert.equal(res.viewerRank.rank, 9420)
  assert.equal(res.viewerRank.totalPlayers, 10000)
  assert.equal(res.viewerWindow[0].rank, 9420)

  // Real src/league.mjs merged trust=all fixture: zero tier spoofing, zero duplicates, limit= sent, totalPlayers=0 guarded
  const mergedBoard = await fetchCabinetScores({id: 'comet-rally'}, {
    owner,
    limit: 25,
    fetchImpl: async url => {
      const u = new URL(url, 'https://id.test')
      if (u.pathname === '/try/league/api') {
        assert.equal(u.searchParams.get('limit'), '25')
        return {
          ok: true,
          json: async () => ({
            scope: 'comet-rally',
            totalPlayers: 0,
            offset: 0,
            rows: [
              {runId: 'run-v1-0001', displayName: 'Ace', score: 500, rank: 1, trust: 'verified'},
              {runId: 'run-s1-0002', displayName: 'Bob', score: 400, rank: 1, trust: 'self_reported'},
              {runId: 'run-a1-0003', displayName: 'Cal', score: 300, rank: 1, trust: 'step_assisted'},
              {runId: 'run-o1-0004', displayName: 'Dan', score: 200, rank: 1, trust: 'offline'},
            ],
            selfReportedRows: [{runId: 'run-s1-0002', displayName: 'Bob', score: 400, rank: 1, trust: 'self_reported'}],
            stepAssistedRows: [{runId: 'run-a1-0003', displayName: 'Cal', score: 300, rank: 1, trust: 'step_assisted'}],
            offlineRows: [{runId: 'run-o1-0004', displayName: 'Dan', score: 200, rank: 1, trust: 'offline'}],
            viewerRank: {rank: 9420, totalPlayers: 0, score: 12, trust: 'self_reported'},
            viewerWindow: [
              {displayName: 'Twin', score: 12, rank: 9420, trust: 'self_reported'},
              {displayName: 'Twin', score: 12, rank: 9420, trust: 'self_reported'},
            ],
          }),
        }
      }
      return {ok: true, json: async () => ({items: []})}
    },
  })
  assert.deepEqual(mergedBoard.scores.map(r => [r.id, r.tier]), [
    ['run-v1-0001', 'Verified'],
    ['run-s1-0002', 'Self-reported'],
    ['run-a1-0003', 'Step-assisted'],
    ['run-o1-0004', 'Offline'],
  ])
  assert.equal(mergedBoard.rawCount, 4)
  assert.equal(mergedBoard.totalPlayers, null)
  assert.equal(mergedBoard.viewerRank.totalPlayers, null)
  assert.equal(mergedBoard.viewerWindow.length, 1)

  // Pool is hard-excluded across canonical + obfuscated bypass vectors
  const poolVectors = [
    'pool',
    'backroom-pool',
    'super-backroom-pool',
    'super--pool',
    'superbackroompool',
    'backroompool',
    'superpool',
    'pooltable',
    'p\u200bool',
    'pool\u00ad',
    'backroom%2dpool',
    'p%6f%6fl',
    'ｐｏｏｌ',
    'po\u0301ol',
    'backroom\u2013pool',
    'backroom\u2212pool',
    'pool%E0%A4%A',
    'super-pool\ud800',
  ]
  for (const poolId of poolVectors) {
    assert.equal(isPoolExcludedId(poolId), true, 'isPoolExcludedId must exclude ' + JSON.stringify(poolId))
    assert.equal(isReplayCapable({id: poolId, hasReplayOverlay: true, verified: true}), false, 'isReplayCapable must exclude ' + JSON.stringify(poolId))
    let called = false
    const poolRes = await fetchCabinetScores({id: poolId}, {
      owner,
      fetchImpl: async () => { called = true; throw Error('must not fetch pool') },
    })
    assert.equal(called, false, 'fetchCabinetScores must not fetch ' + JSON.stringify(poolId))
    assert.deepEqual(poolRes.scores, [])
  }
  assert.equal(isPoolExcludedId('comet-rally'), false)
  assert.equal(isPoolExcludedId('asteroids'), false)
})

test('R5-M3 • replay-viewer consent defaults publicGraph=true for eligible apps and false for Pool/opt-out', async () => {
  assert.deepEqual(normalizeRunConsent({privateArchive: true}), {privateArchive: true, publicGraph: true})
  assert.deepEqual(normalizeRunConsent({privateArchive: true, publicGraph: true}), {privateArchive: true, publicGraph: true})
  assert.deepEqual(normalizeRunConsent({privateArchive: true, publicGraph: false}), {privateArchive: true, publicGraph: false})
  assert.deepEqual(normalizeRunConsent({privateArchive: true, publicGraph: true}, {publicEligible: false}), {privateArchive: true, publicGraph: false})
  assert.deepEqual(normalizeRunConsent({privateArchive: false, publicGraph: true}), {privateArchive: false, publicGraph: false})

  const emptyStorage = {getItem: () => null, setItem() {}}
  assert.deepEqual(readRunConsent({storage: emptyStorage, defaultPrivate: true}), {privateArchive: true, publicGraph: true})
  assert.deepEqual(readRunConsent({storage: emptyStorage, defaultPrivate: true, defaultPublic: false}), {privateArchive: true, publicGraph: false})

  // defaultPrivate: false with publicEligible: true preserves saved publicGraph: true
  const savedStorage = {getItem: () => JSON.stringify({privateArchive: true, publicGraph: true}), setItem() {}}
  assert.deepEqual(readRunConsent({storage: savedStorage, defaultPrivate: false, publicEligible: true}), {privateArchive: true, publicGraph: true})
  // undefined storage shim behaves identically to null
  const undefStorage = {getItem: () => undefined, setItem() {}}
  assert.deepEqual(readRunConsent({storage: undefStorage, defaultPrivate: true, publicEligible: true}), {privateArchive: true, publicGraph: true})

  const sent = []
  const client = createRunSyncClient({
    origin: 'https://id.test',
    fetchFn: async (url, init) => {
      sent.push({url, body: JSON.parse(init.body)})
      return {ok: true, status: 200, json: async () => ({ok: true})}
    },
  })
  await client.startRun({runId: 'run12345', appId: 'asteroids', consent: {privateArchive: true, publicGraph: true}})
  await client.startRun({runId: 'run12346', appId: 'backroom-pool', consent: {privateArchive: true, publicGraph: true}})
  await client.startRun({runId: 'run12347', appId: 'asteroids', consent: {privateArchive: true, publicGraph: false}})

  assert.deepEqual(sent[0].body.consent, {privateArchive: true, publicGraph: true})
  assert.deepEqual(sent[1].body.consent, {privateArchive: true, publicGraph: false})
  assert.deepEqual(sent[2].body.consent, {privateArchive: true, publicGraph: false})
})

test('R5-M3 • app-services verifiedStandings accepts trust=all, aroundViewer, pagination, and preserves viewerRank #9,420', async () => {
  const seen = []
  const services = createAppServices({
    id: 'asteroids',
    hosted: true,
    request: async url => {
      seen.push(url)
      if (url.includes('/try/league/api')) {
        return {
          ok: true,
          json: async () => ({
            format: 'id.leaderboard/v1',
            scope: 'asteroids',
            totalPlayers: 12340,
            offset: 100,
            hasMore: true,
            nextCursor: 'cursor-200',
            viewerRank: {rank: 9420, totalPlayers: 12340, score: 42, trust: 'self_reported'},
            viewerWindow: [{rank: 9420, score: 42, displayName: 'Player', trust: 'self_reported'}],
            rows: [
              ...Array.from({length: 120}, (_, i) => ({rank: i + 1, score: 1000 - i, trust: 'verified'})),
              {rank: 9420, score: 42, displayName: 'Player', trust: 'self_reported'},
              {rank: 9421, score: 30, displayName: 'Helper', trust: 'step_assisted'},
              {rank: 9422, score: 10, displayName: 'Offline', trust: 'offline'},
            ],
            selfReportedRows: [{rank: 9420, score: 42, displayName: 'Player', trust: 'self_reported'}],
            stepAssistedRows: [{rank: 9421, score: 30, displayName: 'Helper', trust: 'step_assisted'}],
            offlineRows: [{rank: 9422, score: 10, displayName: 'Offline', trust: 'offline'}],
          }),
        }
      }
      return {ok: false, status: 404, json: async () => ({})}
    },
  })
  const res = await services.verifiedStandings(false, {trust: 'all', aroundViewer: true, offset: 100, limit: 120})
  const leagueUrl = new URL(seen.find(u => u.includes('/try/league/api')), 'https://id.test')
  assert.equal(leagueUrl.searchParams.get('trust'), 'all')
  assert.equal(leagueUrl.searchParams.get('aroundViewer'), '1')
  assert.equal(leagueUrl.searchParams.get('offset'), '100')
  assert.equal(leagueUrl.searchParams.get('limit'), '120')
  assert.equal(leagueUrl.searchParams.get('includeOffline'), '1')
  assert.equal(res.totalPlayers, 12340)
  assert.equal(res.offset, 100)
  assert.equal(res.hasMore, true)
  assert.equal(res.nextCursor, 'cursor-200')
  assert.equal(res.viewerRank.rank, 9420)
  assert.equal(res.viewerWindow.length, 1)
  assert.equal(res.selfReportedRows.length, 1)
  // hidden counts ONLY claimed verified/audited rows, never self_reported/step_assisted/offline
  assert.equal(res.hidden, 120)
  assert.equal(res.rawCount, 123)
})

test('R5-M3 • static invariants: zero target=_blank, zero manual publish buttons, SW v41, auto-sync defaults, mobile polish', () => {
  const cabinet = read('./cabinet.mjs')
  const main = read('./main.mjs')
  const sw = read('./sw.mjs')
  const hotel = read('./hotel.css')
  const rally = read('./rally.mjs')
  const history = read('./history.mjs')
  const scores = read('../player/club/scores.mjs')
  const profile = read('../player/club/profile.mjs')
  const playerMjs = read('../player/player.mjs')
  const playerHtml = read('../player/index.html')
  const replaysHtml = read('../player/replays/index.html')
  const replayCss = read('../player/replay.css')

  for (const [name, text] of [['cabinet.mjs', cabinet], ['scores.mjs', scores], ['profile.mjs', profile]]) {
    assert.doesNotMatch(text, /\.target\s*=\s*['"]_blank['"]|target=["']_blank["']/, name + ' must not use _blank')
  }
  assert.doesNotMatch(cabinet, /Review public score options/)
  assert.doesNotMatch(scores, /Publish P1 profile|Publish P1 best|Publish replay & check score|function publication\(/)
  assert.doesNotMatch(main, /if\(game\.id!=='irc'\)cabinetView/)
  assert.match(main, /cabinetView\(api,dialog,frame,preferences\)/)
  assert.match(main, /window\.idSuperHandleBack\s*=/)
  assert.match(cabinet, /const hideScores=activeGame\?\.id==='irc'\|\|isPoolExcludedId\(activeGame\?\.id\)/)
  assert.match(cabinet, /!e\.source\|\|!frame\.contentWindow\|\|e\.source!==frame\.contentWindow/)
  assert.match(cabinet, /parsed\.username\|\|parsed\.password/)
  assert.match(cabinet, /!loaded\.scores\.length&&!loaded\.viewerRank&&!failure/)
  assert.match(cabinet, /Load more/)
  assert.match(playerMjs, /isPoolExcludedId/)
  assert.match(playerMjs, /if \(p0 !== owner\) return false/)
  assert.match(playerMjs, /MAX_VERIFY_ATTEMPTS/)
  assert.match(playerMjs, /activeSyncRunId/)
  assert.match(playerMjs, /pendingLocalWrites/)
  assert.match(playerMjs, /await awaitLocalWrite\(/)
  assert.match(playerMjs, /cloneBundleRecord\(runId, bundle\)/)
  assert.match(playerMjs, /record\?\.verified === true \|\| record\?\.verifyDone === true/)
  assert.match(playerMjs, /!storedBefore\?\.verified && !storedBefore\?\.verifyDone/)
  assert.match(playerMjs, /!r\.verified && !r\.verifyDone/)
  assert.match(playerMjs, /!full\.verified && !full\.verifyDone/)
  assert.match(playerMjs, /typeof vr\.data\.verified === "boolean"/)
  assert.match(scores, /isPoolExcludedId as isPoolApp/)
  assert.match(scores, /if \(sel\) sel\.disabled=finished/)
  assert.match(scores, /if \(!services\?\.online \|\| isPoolApp\(id\)\) return false/)
  assert.match(scores, /if \(isPoolApp\(id\)\) \{ resetOnline\(\); return; \}/)
  assert.match(scores, /total \? " of "\+total\.toLocaleString\(\) : ""/)
  assert.doesNotMatch(scores, /book\.players\[idx\]\s*=/)
  assert.match(main, /const others=\(links\.length\?links:ids\)\.filter\(/)
  assert.match(profile, /res\.status===401 \|\| res\.status===403/)
  assert.match(sw, /id-super-shell-41/)
  assert.match(rally, /api\.local\(preference\(\),true\)!==false/)
  assert.match(history, /api\.local\('history-cloud-'\+id,true\) !== false/)
  assert.match(hotel, /#panel\.game-view\.framed:not\(\.tools-open\) > header > :is\(h2, img, a\)/)
  assert.match(hotel, /\.cabinet-score-tabs :is\(button, a\)/)
  assert.match(playerHtml, /viewport-fit=cover/)
  assert.match(replaysHtml, /viewport-fit=cover/)
  assert.match(replayCss, /\.overlay-controls :is\(button, select\)\s*\{[^}]*min-height:\s*44px/)
})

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
      this.onclick = null
      this.src = ''
      this.href = ''
    }
    get firstChild() { return this.children[0] ?? null }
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
    prepend(...nodes) {
      for (const n of nodes.reverse()) {
        if (!n) continue
        if (typeof n === 'string') {
          const t = {textContent: n, children: [], allText() { return n }, parentNode: this}
          this.children.unshift(t)
          continue
        }
        if (n.parentNode) n.remove()
        n.parentNode = this
        this.children.unshift(n)
      }
    }
    add(node) { this.append(node) }
    insertBefore(node, ref) {
      if (node.parentNode) node.remove()
      const idx = ref ? this.children.indexOf(ref) : -1
      node.parentNode = this
      if (idx === -1) this.children.push(node)
      else this.children.splice(idx, 0, node)
      return node
    }
    replaceChildren(...nodes) {
      for (const c of this.children) c.parentNode = null
      this.children = []
      this.append(...nodes)
    }
    remove() {
      if (!this.parentNode) return
      const idx = this.parentNode.children.indexOf(this)
      if (idx !== -1) this.parentNode.children.splice(idx, 1)
      this.parentNode = null
    }
    focus() {}
    scrollIntoView() {}
    querySelector(sel) {
      const match = el => {
        if (sel === 'header') return el.tagName === 'HEADER'
        if (sel === '#exit') return el.id === 'exit'
        if (sel.startsWith('.')) return el.className.split(/\s+/).includes(sel.slice(1))
        return false
      }
      for (const c of this.children) {
        if (match(c)) return c
        const deep = c.querySelector?.(sel)
        if (deep) return deep
      }
      return null
    }
    querySelectorAll(pred) {
      const out = []
      for (const c of this.children) {
        if (pred(c)) out.push(c)
        if (c.querySelectorAll) out.push(...c.querySelectorAll(pred))
      }
      return out
    }
    allText() {
      return [this.textContent, ...this.children.map(c => c.allText())].filter(Boolean).join(' | ')
    }
  }
  const doc = new EventTarget()
  doc.hidden = false
  doc.fullscreenEnabled = false
  doc.fullscreenElement = null
  doc.documentElement = new MiniEl('html')
  doc.body = new MiniEl('body')
  doc.activeElement = doc.body
  doc.createElement = tag => new MiniEl(tag)
  return {doc, MiniEl}
}

test('R5-M3 i3 • cabinet.mjs deduplicates real trust=all rows without runId and maps unknown trust to Self-reported', async () => {
  const res = await fetchCabinetScores({id: 'comet-rally'}, {
    limit: 25,
    fetchImpl: async url => {
      const u = new URL(url, 'https://id.test')
      if (u.pathname === '/try/league/api') {
        return {
          ok: true,
          json: async () => ({
            scope: 'comet-rally',
            totalPlayers: 0,
            offset: 0,
            rows: [
              {displayName: 'Alice', score: 100, rank: 1, trust: 'verified'},
              {displayName: 'Bob', score: 90, rank: 2, trust: 'self_reported'},
              {displayName: 'Carol', score: 80, rank: 3, trust: 'step_assisted'},
              {displayName: 'Dave', score: 70, rank: 4, trust: 'offline'},
              {displayName: 'Mallory', score: 60, rank: 5, trust: 'unverified_future'},
            ],
            // Bucket-local rank: 1 in secondary arrays must dedupe against combined ranks 2,3,4!
            selfReportedRows: [{displayName: 'Bob', score: 90, rank: 1, trust: 'self_reported'}],
            stepAssistedRows: [{displayName: 'Carol', score: 80, rank: 1, trust: 'step_assisted'}],
            offlineRows: [{displayName: 'Dave', score: 70, rank: 1, trust: 'offline'}],
            viewerRank: {rank: 9420, totalPlayers: 0, score: 12, trust: 'self_reported'},
            viewerWindow: [
              {displayName: 'Bob', score: 90, trust: 'self_reported'}, // no runId, missing rank
              {displayName: 'Eve', score: 12, rank: 9420, trust: 'self_reported'},
            ],
          }),
        }
      }
      return {ok: true, json: async () => ({items: []})}
    },
  })
  assert.deepEqual(
    res.scores.map(r => [r.player, r.tier, r.rank]),
    [
      ['Alice', 'Verified', 1],
      ['Bob', 'Self-reported', 2],
      ['Carol', 'Step-assisted', 3],
      ['Dave', 'Offline', 4],
      ['Mallory', 'Self-reported', 5],
    ],
  )
  assert.equal(res.viewerRank.totalPlayers, null)
  assert.equal(res.totalPlayers, null)
})

test('R5-M3 i3 • cabinetView hides Scores on Pool, dedupes viewerWindow without runId, preserves Load more on 500, rejects detached message source', async () => {
  const {doc, MiniEl} = makeMiniDom()
  const prevDoc = globalThis.document
  const prevLoc = globalThis.location
  const prevFetch = globalThis.fetch
  const prevAdd = globalThis.addEventListener
  const prevRem = globalThis.removeEventListener
  const prevHist = globalThis.history
  const host = new EventTarget()
  host.document = doc
  const stack = [{page: 'super'}]
  host.history = {
    get state() { return stack.at(-1) },
    pushState(s) { stack.push(s) },
    replaceState(s) { stack[stack.length - 1] = s },
    back() { if (stack.length > 1) stack.pop(); host.dispatchEvent(new Event('popstate')) },
  }
  const origWindow = globalThis.window
  globalThis.window = host
  globalThis.document = doc
  globalThis.location = {origin: 'https://id.test'}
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
    return {dialog, header, exit}
  }
  const makeApi = game => {
    const exits = []
    let closed = false
    return {
      currentGame: game,
      owner: () => 'guest',
      local: (_k, d) => d,
      onClose(fn) { exits.push(fn) },
      close() {
        if (closed) return
        closed = true
        while (exits.length) exits.pop()()
      },
    }
  }

  try {
    // 1. Backroom Pool hides Scores button entirely and never renders "No scores yet."
    {
      const {dialog, header} = makeDialog()
      const api = makeApi({id: 'backroom-pool', title: 'Pool', hasReplayOverlay: true})
      const frame = new MiniEl('iframe')
      frame.contentWindow = null
      cabinetView(api, dialog, frame, {fullScreen: false})
      const scoresBtn = header.querySelector('.cabinet-scores-toggle')
      assert.equal(scoresBtn, null)
      assert.equal(dialog.querySelector('.cabinet-scores'), null)
      api.close()
    }

    // 2. onCabinetMessage rejects source: null when frame.contentWindow === null
    {
      const {dialog} = makeDialog()
      const api = makeApi({id: 'comet-rally', title: 'Comet Rally'})
      let closeCount = 0
      api.onClose(() => { closeCount++ })
      const frame = new MiniEl('iframe')
      frame.contentWindow = null
      cabinetView(api, dialog, frame, {fullScreen: false})
      host.dispatchEvent(Object.assign(new Event('message'), {
        origin: 'https://id.test',
        source: null,
        data: {type: 'id-cabinet-close'},
      }))
      assert.equal(closeCount, 0)
      // Real matching source closes cleanly
      const fakeWin = {}
      frame.contentWindow = fakeWin
      host.dispatchEvent(Object.assign(new Event('message'), {
        origin: 'https://id.test',
        source: fakeWin,
        data: {type: 'id-cabinet-close'},
      }))
      assert.equal(closeCount, 1)
    }

    // 3. viewerWindow overlap dedupe without runId, totalPlayers: 0, and loadMore() HTTP 500 recovery
    {
      const {dialog, header} = makeDialog()
      const api = makeApi({id: 'comet-rally', title: 'Comet Rally', hasReplayOverlay: true})
      const frame = new MiniEl('iframe')
      frame.contentWindow = {}
      const seenOffsets = []
      let page2Status = 500
      globalThis.fetch = async url => {
        const u = new URL(url, 'https://id.test')
        if (u.pathname === '/try/league/api') {
          const off = Number(u.searchParams.get('offset') || 0)
          seenOffsets.push(off)
          if (off === 0) {
            return {
              ok: true,
              json: async () => ({
                scope: 'comet-rally',
                totalPlayers: 0,
                offset: 0,
                hasMore: true,
                rows: [
                  {displayName: 'OverlapBob', score: 55, rank: 2, trust: 'self_reported'},
                ],
                selfReportedRows: [
                  {displayName: 'OverlapBob', score: 55, rank: 1, trust: 'self_reported'},
                ],
                viewerRank: {rank: 9420, totalPlayers: 0, score: 12, trust: 'self_reported'},
                viewerWindow: [
                  {displayName: 'OverlapBob', score: 55, trust: 'self_reported'},
                ],
              }),
            }
          }
          if (page2Status === 500) return {ok: false, status: 500, json: async () => ({})}
          return {
            ok: true,
            json: async () => ({
              scope: 'comet-rally',
              totalPlayers: 0,
              offset: off,
              hasMore: false,
              rows: [{displayName: 'Page2Player', score: 10, rank: 3, trust: 'self_reported'}],
            }),
          }
        }
        return {ok: true, json: async () => ({items: []})}
      }
      cabinetView(api, dialog, frame, {fullScreen: false})
      const scoresBtn = header.querySelector('.cabinet-scores-toggle')
      assert.ok(scoresBtn)
      scoresBtn.onclick()
      await new Promise(r => setTimeout(r, 15))
      const drawer = dialog.querySelector('.cabinet-scores')
      assert.ok(drawer)
      const text1 = drawer.allText()
      // OverlapBob appears exactly once (not duplicated by selfReportedRows or viewerWindow)
      assert.equal(text1.split('OverlapBob').length - 1, 1)
      // totalPlayers: 0 must NOT render "of 0" or "of 9,420"
      assert.match(text1, /You: #9,420/)
      assert.doesNotMatch(text1, /of 0|of 9,420/)
      // Load more transient HTTP 500 preserves hasMore & offset
      const moreBtn1 = drawer.querySelector('.cabinet-load-more')
      assert.ok(moreBtn1)
      moreBtn1.onclick()
      await new Promise(r => setTimeout(r, 15))
      assert.match(drawer.allText(), /Could not load leaderboard/)
      const moreBtn2 = drawer.querySelector('.cabinet-load-more')
      assert.ok(moreBtn2, 'Load more button must stay visible after transient HTTP 500')
      // Retrying page 2 succeeds and requests the SAME offset (not skipped!)
      page2Status = 200
      moreBtn2.onclick()
      await new Promise(r => setTimeout(r, 15))
      assert.equal(seenOffsets[1], seenOffsets[2])
      assert.match(drawer.allText(), /Page2Player/)
      assert.equal(drawer.querySelector('.cabinet-load-more'), null)
      api.close()
    }
  } finally {
    globalThis.window = origWindow
    globalThis.document = prevDoc
    globalThis.location = prevLoc
    globalThis.fetch = prevFetch
    globalThis.addEventListener = prevAdd
    globalThis.removeEventListener = prevRem
    globalThis.history = prevHist
  }
})

test('R5-M3 i3 • cabinetBack handles async visible close A -> open B race and guards double api.close()', async () => {
  const host = new EventTarget()
  const doc = new EventTarget()
  doc.hidden = false
  host.document = doc
  const stack = [{page: 'super'}]
  let idx = 0
  let backCalls = 0
  const queued = []
  host.history = {
    get state() { return stack[idx] },
    pushState(s) {
      stack.splice(idx + 1)
      stack.push(s)
      idx = stack.length - 1
    },
    replaceState(s) { stack[idx] = s },
    back() {
      backCalls++
      queued.push(() => {
        if (idx > 0) idx--
        host.dispatchEvent(new Event('popstate'))
      })
    },
  }
  const makeApi = () => {
    let release = () => {}
    let closes = 0
    return {
      get closes() { return closes },
      onClose(fn) { release = fn },
      close() { closes++; release() },
    }
  }

  // Open A -> close A (async back queued) -> double-close A calls history.back() only once
  const apiA = makeApi()
  cabinetBack(apiA, host)
  assert.equal(stack.length, 2)
  const keyA = stack[1].superCabinet
  apiA.close()
  apiA.close()
  assert.equal(backCalls, 1)

  // Open B BEFORE A's queued popstate fires
  const apiB = makeApi()
  cabinetBack(apiB, host)
  const keyB = stack[idx].superCabinet
  assert.notEqual(keyB, keyA)
  assert.equal(stack.length, 2)
  assert.equal(stack.some(s => s.superCabinet === keyA), false)

  // Fire A's delayed popstate -> B MUST stay open with zero ghost keyA
  queued.shift()()
  assert.equal(apiB.closes, 0)
  assert.equal(stack.length, 2)
  assert.equal(idx, 1)
  assert.equal(stack[1].superCabinet, keyB)
  assert.equal(stack.some(s => s.superCabinet === keyA), false)

  // Close B -> pops cleanly back to root hotel
  apiB.close()
  assert.equal(backCalls, 2)
  queued.shift()()
  assert.equal(idx, 0)
  assert.deepEqual(stack[0], {page: 'super'})

  // Open C -> close C (async back queued) -> open D -> close D BEFORE C's pop fires -> C's pop lands cleanly at root
  const apiC = makeApi()
  cabinetBack(apiC, host)
  apiC.close()
  assert.equal(backCalls, 3)
  const apiD = makeApi()
  cabinetBack(apiD, host)
  apiD.close()
  assert.equal(backCalls, 3) // inherits C's in-flight back, does NOT pop past root
  queued.shift()()
  assert.equal(idx, 0)
  assert.deepEqual(stack[0], {page: 'super'})
})

test('R5-M3 i3 • scores.mjs dedupes viewerWindow without runId/rank and omits "of N" when totalPlayers=0', async () => {
  const {doc, MiniEl} = makeMiniDom()
  doc.getElementById = id => (id === 'status' ? {after() {}} : null)
  const prevDoc = globalThis.document
  const prevOption = globalThis.Option
  globalThis.document = doc
  globalThis.Option = class FakeOption extends MiniEl {
    constructor(text, value) {
      super('option')
      this.textContent = text
      this.value = value
    }
  }
  try {
    const host = new MiniEl('section')
    host.className = 'scores-host'
    host.closest = () => null
    host.querySelector = () => null
    const services = {
      online: true,
      discussions: () => [],
      async verifiedStandings() {
        return {
          supported: true,
          hidden: 0,
          rawCount: 1,
          offset: 0,
          hasMore: false,
          totalPlayers: 0,
          viewer: {id: 'u-' + 'b'.repeat(64)},
          viewerRank: {rank: 9420, totalPlayers: 0, score: 12, trust: 'self_reported'},
          rows: [],
          selfReportedRows: [{displayName: 'SelfOne', score: 55, rank: 2, trust: 'self_reported'}],
          stepAssistedRows: [],
          offlineRows: [],
          viewerWindow: [
            {displayName: 'SelfOne', score: 55, trust: 'self_reported'},
            {displayName: 'Neighbor', score: 11, rank: 9421, trust: 'self_reported'},
          ],
        }
      },
      replayURL: id => '/try/runs/' + encodeURIComponent(id),
    }
    const book = mountScorebook({
      id: 'pacifism',
      game: {name: 'Pacifism'},
      host,
      redraw() {},
      services,
      eligible: () => false,
      storage: () => ({getItem: () => null, setItem() {}}),
    })
    const opened = await book.openStandings()
    assert.equal(opened, true)
    await new Promise(r => setTimeout(r, 15))
    const text = host.allText()
    assert.equal(text.split('SelfOne').length - 1, 1, 'SelfOne must appear once (no viewerWindow duplicate)')
    assert.equal(text.split('Neighbor').length - 1, 1)
    assert.match(text, /Your rank: #9,420/)
    assert.doesNotMatch(text, /of 0|of 9,420/)
  } finally {
    globalThis.document = prevDoc
    if (prevOption === undefined) delete globalThis.Option
    else globalThis.Option = prevOption
  }
})

test('R5-M3 i3 • createSuperBackHandler swallows throwing closeBtn.click() and scoresBtn.click()', () => {
  const replayHandler = createSuperBackHandler({
    dialog: {
      open: true,
      querySelector: sel => {
        if (sel === '.cabinet-replay-sheet') return {querySelector: () => ({click: () => { throw Error('replay click boom') }})}
        return null
      },
    },
  })
  assert.equal(replayHandler(), true)

  const drawerHandler = createSuperBackHandler({
    dialog: {
      open: true,
      querySelector: sel => {
        if (sel === '.cabinet-scores') return {remove() {}}
        if (sel === 'header .cabinet-scores-toggle[aria-expanded="true"]') return {click: () => { throw Error('scores click boom') }}
        return null
      },
    },
  })
  assert.equal(drawerHandler(), true)
})

test('R5-M3 i4 • player.mjs guards visibilitychange/pagehide on ended sessions and persistLocalRun preserves synced/verified/verifyDone/verifyAttempts', async () => {
  const vm = await import('node:vm')
  const playerSrc = read('../player/player.mjs')

  const extractBlock = (src, startMarker, endMarker) => {
    const start = src.indexOf(startMarker)
    assert.notEqual(start, -1, 'missing marker: ' + startMarker)
    const end = src.indexOf(endMarker, start)
    assert.notEqual(end, -1, 'missing end marker: ' + endMarker)
    return src.slice(start, end)
  }

  const persistSrc = extractBlock(
    playerSrc,
    'async function persistLocalRun(finalized = false) {',
    '// A private backup key alone cannot authorize replay writes.',
  )
  const trackSrc = extractBlock(
    playerSrc,
    'function trackLocalWrite(runId, writeFn) {',
    'async function awaitLocalWrite(runId) {',
  )
  const hydrateSrc = extractBlock(
    playerSrc,
    'function hydrateVerifyState(runId, record) {',
    'function recordVerifyFailure(',
  )
  const listenersSrc = extractBlock(
    playerSrc,
    'document.addEventListener("visibilitychange",()=>{',
    'for (const tabBtn of document.querySelectorAll(',
  )

  const makeHarness = ({initialRecord = null, withGetRun = true, lifecycle = 'ended', runId = 'run-i4-1'} = {}) => {
    let stored = initialRecord ? structuredClone(initialRecord) : null
    let putCalls = 0
    let flushCalls = 0
    const docListeners = new Map()
    const winListeners = new Map()
    const runStore = {
      ...(withGetRun ? {getRun: async id => (stored && stored.runId === id ? structuredClone(stored) : null)} : {}),
      putRun: async rec => {
        putCalls++
        stored = structuredClone(rec)
      },
    }
    const ctx = {
      runStore,
      runSession: {
        lifecycle,
        exportBundle: () => ({
          header: {runId, appId: 'asteroids', startedAt: 1000, consent: {privateArchive: true, publicGraph: true}},
          frames: [{seq: 1}],
          summary: {offline: false, lifecycle},
        }),
      },
      pair: null,
      locked: false,
      app: {},
      activity: {flush() {}},
      replayPanel: null,
      immersive: false,
      playerAudio: null,
      table: null,
      clearTimers() {},
      syncClocks() {},
      flushRunToServer: () => { flushCalls++; return Promise.resolve() },
      syncedRunIds: new Set(),
      verifiedRunIds: new Set(),
      verifyDoneRunIds: new Set(),
      verifyBackoff: new Map(),
      pendingLocalWrites: new Map(),
      document: {
        hidden: true,
        body: {dataset: {state: 'ready'}},
        addEventListener(type, fn) { docListeners.set(type, fn) },
      },
      window: {
        addEventListener(type, fn) { winListeners.set(type, fn) },
        dispatchEvent() {},
      },
      Event,
      Promise,
      Map,
      Set,
      Math,
      Number,
      Date,
    }
    vm.createContext(ctx)
    vm.runInContext(trackSrc + '\n' + hydrateSrc + '\n' + persistSrc + '\n' + listenersSrc, ctx)
    return {
      ctx,
      docListeners,
      winListeners,
      get stored() { return stored },
      get putCalls() { return putCalls },
      get flushCalls() { return flushCalls },
    }
  }

  // 1. Ended session: visibilitychange & pagehide must NOT call putRun and must preserve flags.
  {
    const h = makeHarness({
      lifecycle: 'ended',
      initialRecord: {
        runId: 'run-i4-1',
        appId: 'asteroids',
        synced: true,
        verified: true,
        verifyDone: true,
        verifyAttempts: 0,
      },
    })
    h.docListeners.get('visibilitychange')()
    h.winListeners.get('pagehide')({persisted: true})
    await new Promise(r => setTimeout(r, 10))
    assert.equal(h.putCalls, 0)
    assert.equal(h.flushCalls, 2)
    assert.equal(h.stored.synced, true)
    assert.equal(h.stored.verified, true)
    assert.equal(h.stored.verifyDone, true)
    assert.equal(h.stored.verifyAttempts, 0)

    // Direct persistLocalRun call (e.g. post-end update or finishAndArchiveRun) also preserves IDB flags even with empty in-memory Sets.
    await h.ctx.persistLocalRun(false)
    assert.equal(h.putCalls, 1)
    assert.equal(h.stored.synced, true)
    assert.equal(h.stored.verified, true)
    assert.equal(h.stored.verifyDone, true)
    assert.equal(h.stored.verifyAttempts, 0)
  }

  // 2. Exhausted unverified ended run (verified: false, verifyDone: true, verifyAttempts: 3) stays preserved.
  {
    const h = makeHarness({
      lifecycle: 'ended',
      runId: 'run-i4-2',
      initialRecord: {
        runId: 'run-i4-2',
        appId: 'asteroids',
        synced: true,
        verified: false,
        verifyDone: true,
        verifyAttempts: 3,
      },
    })
    await h.ctx.persistLocalRun(false)
    assert.equal(h.stored.synced, true)
    assert.equal(h.stored.verified, false)
    assert.equal(h.stored.verifyDone, true)
    assert.equal(h.stored.verifyAttempts, 3)
  }

  // 3. Fallback without runStore.getRun preserves in-memory syncedRunIds/verifiedRunIds/verifyDoneRunIds/verifyBackoff.
  {
    const h = makeHarness({
      lifecycle: 'ended',
      runId: 'run-i4-3',
      withGetRun: false,
      initialRecord: null,
    })
    h.ctx.syncedRunIds.add('run-i4-3')
    h.ctx.verifiedRunIds.add('run-i4-3')
    h.ctx.verifyDoneRunIds.add('run-i4-3')
    h.ctx.verifyBackoff.set('run-i4-3', {attempts: 2, nextAt: Date.now() + 60_000})
    await h.ctx.persistLocalRun(false)
    assert.equal(h.stored.synced, true)
    assert.equal(h.stored.verified, true)
    assert.equal(h.stored.verifyDone, true)
    assert.equal(h.stored.verifyAttempts, 2)
  }

  // 4. Active (non-ended) session still persists on visibilitychange & pagehide.
  {
    const h = makeHarness({lifecycle: 'playing', runId: 'run-i4-4', initialRecord: null})
    h.docListeners.get('visibilitychange')()
    h.winListeners.get('pagehide')({persisted: true})
    await new Promise(r => setTimeout(r, 10))
    assert.equal(h.putCalls, 2)
    assert.equal(h.stored.synced, false)
    assert.equal(h.stored.verified, false)
  }
})

