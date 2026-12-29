import assert from 'node:assert/strict'
import fs from 'node:fs'
import path from 'node:path'
import test from 'node:test'
import {fileURLToPath} from 'node:url'
import {cabinetBack, cabinetURL, cabinetView, fetchCabinetScores, isReplayCapable} from './cabinet.mjs'
import {createSuperBackHandler} from './main.mjs'
import {createRunSyncClient, isPoolExcludedId, localGraphFields, localReplayBundle, normalizeRunConsent, readRunConsent, resolveGraphRead} from '../player/replay-viewer.mjs'
import {digest} from '../graph/pack.mjs'
import * as liveSession from '../../id/examples/roc-web-wasm/web/live-session.mjs'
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

test('R5-M3 • fetchCabinetScores defaults to verified_tier (Option 4 hidden), supports explicit trust=all + aroundViewer=1, returns viewerRank #9,420 and excludes Pool', async () => {
  const owner = 'u-' + 'a'.repeat(64)
  // Default call hides self_reported/offline (Option 4 default-hidden)
  const defRes = await fetchCabinetScores({id: 'comet-rally'}, {
    owner,
    fetchImpl: async (url, opts) => {
      const u = new URL(url, 'https://id.test')
      if (u.pathname === '/try/league/api') {
        assert.equal(u.searchParams.get('trust'), 'verified_tier')
        assert.equal(u.searchParams.get('aroundViewer'), '1')
        assert.equal(u.searchParams.get('includeOffline'), null)
        assert.equal(u.searchParams.get('includeSelfReported'), null)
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
  assert.equal(defRes.scores.length, 1)
  assert.equal(defRes.scores[0].player, 'Ace')
  assert.equal(defRes.viewerRank, null)
  assert.equal(defRes.viewerWindow.length, 0)

  // Explicit opt-in (trust=all + includeOffline=true) surfaces all tiers and viewerRank #9,420
  const urls = []
  const res = await fetchCabinetScores({id: 'comet-rally'}, {
    owner,
    trust: 'all',
    includeOffline: true,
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
    trust: 'all',
    includeOffline: true,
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

test('R5-M3 • replay-viewer syncs eligible runs by default, preserves opt-outs, and excludes Pool', async () => {
  assert.deepEqual(normalizeRunConsent({privateArchive: true}), {privateArchive: true, publicGraph: true})
  assert.deepEqual(normalizeRunConsent({privateArchive: true, publicGraph: true}), {privateArchive: true, publicGraph: true})
  assert.deepEqual(normalizeRunConsent({privateArchive: true, publicGraph: false}), {privateArchive: true, publicGraph: false})
  assert.deepEqual(normalizeRunConsent({privateArchive: true, publicGraph: true}, {publicEligible: false}), {privateArchive: true, publicGraph: false})
  assert.deepEqual(normalizeRunConsent({privateArchive: false, publicGraph: true}), {privateArchive: false, publicGraph: false})

  const emptyStorage = {getItem: () => null, setItem() {}}
  assert.deepEqual(readRunConsent({storage: emptyStorage, defaultPrivate: true}), {privateArchive: true, publicGraph: true})
  assert.deepEqual(readRunConsent({storage: emptyStorage, defaultPrivate: true, defaultPublic: false}), {privateArchive: true, publicGraph: false})

  // Existing enabled consent stays enabled; explicit opt-out stays private.
  const savedStorage = {getItem: () => JSON.stringify({privateArchive: true, publicGraph: true}), setItem() {}}
  assert.deepEqual(readRunConsent({storage: savedStorage, defaultPrivate: false, publicEligible: true}), {privateArchive: true, publicGraph: true})
  const legacyStorage = {getItem: () => JSON.stringify({privateArchive: true, publicGraph: false}), setItem() {}}
  assert.deepEqual(readRunConsent({storage: legacyStorage, publicEligible: true}), {privateArchive: true, publicGraph: false})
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

test('R5-M3 • static invariants: zero target=_blank, zero manual publish buttons, SW v42, auto-sync defaults, mobile polish', () => {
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
  assert.match(playerMjs, /record\.verifyAfter/)
  assert.match(playerMjs, /activeSyncRunId/)
  assert.match(playerMjs, /pendingLocalWrites/)
  assert.match(playerMjs, /await awaitLocalWrite\(/)
  assert.match(playerMjs, /cloneBundleRecord\(runId, bundle\)/)
  assert.match(playerMjs, /hydrateVerifyState\(runId, record\)/)
  assert.match(playerMjs, /!storedBefore\?\.verified && !storedBefore\?\.verifyDone/)
  assert.match(playerMjs, /!r\.verified && !r\.verifyDone/)
  assert.match(playerMjs, /checkRunScore\(runId, full, inlineVerify/)
  assert.match(playerMjs, /data\.syncState === "synced"/)
  assert.match(scores, /isPoolExcludedId as isPoolApp/)
  assert.match(scores, /if \(sel\) sel\.disabled=finished/)
  assert.match(scores, /if \(!services\?\.online \|\| isPoolApp\(id\)\) return false/)
  assert.match(scores, /if \(isPoolApp\(id\)\) \{ resetOnline\(\); return; \}/)
  assert.match(scores, /total \? " of "\+total\.toLocaleString\(\) : ""/)
  assert.doesNotMatch(scores, /book\.players\[idx\]\s*=/)
  assert.match(main, /const others=\(links\.length\?links:ids\)\.filter\(/)
  assert.match(profile, /res\.status===401 \|\| res\.status===403/)
  const generation = /const cacheName='id-super-shell-(\d+)'/.exec(sw)
  assert.ok(generation && Number(generation[1]) >= 50, 'Shell includes the chat dock layout fix')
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
  const leaguePayload = {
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
  }
  const fetchImpl = async url => {
    const u = new URL(url, 'https://id.test')
    if (u.pathname === '/try/league/api') {
      return {ok: true, json: async () => leaguePayload}
    }
    return {ok: true, json: async () => ({items: []})}
  }
  // Default (verified_tier) filters out self_reported/step_assisted/offline/unknown rows
  const verifiedOnly = await fetchCabinetScores({id: 'comet-rally'}, {limit: 25, fetchImpl})
  assert.deepEqual(verifiedOnly.scores.map(r => [r.player, r.tier, r.rank]), [['Alice', 'Verified', 1]])

  // Explicit trust=all + includeOffline=true surfaces and dedupes all buckets
  const res = await fetchCabinetScores({id: 'comet-rally'}, {
    limit: 25,
    trust: 'all',
    includeOffline: true,
    fetchImpl,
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

    // Result timing oracle: local records appear before the network.
    // A later sync refreshes the still-open drawer once, even without a reload.
    {
      const {dialog, header} = makeDialog()
      const api = makeApi({id:'asteroids',title:'Asteroids'})
      const frame = new MiniEl('iframe')
      const win = frame.contentWindow = new EventTarget()
      const recent = {appId:'asteroids',owner:'local',local:true,frameCount:5,
        runId:'device-001',startedAt:20,endedAt:50,score:83,replayable:true,offline:true}
      win.idCabinetHistory = {recent: async () => [recent]}
      let release, requests=0
      const waiting = new Promise(resolve => { release=resolve })
      globalThis.fetch = async url => {
        if(!url.startsWith('/try/league/api'))return {ok:true,json:async()=>({items:[]})}
        const n=++requests
        if(n===1)await waiting
        return {ok:true,json:async()=>({rows:n===1?[]:[
          {displayName:'Night',score:95,rank:1,runId:'remote-001',trust:'verified'}
        ]})}
      }
      cabinetView(api,dialog,frame,{fullScreen:false})
      frame.dispatchEvent(new Event('load'))
      win.dispatchEvent(new Event('id-cabinet-finished'))
      header.querySelector('.cabinet-scores-toggle').onclick()
      await new Promise(resolve => setTimeout(resolve,0))
      const drawer=dialog.querySelector('.cabinet-scores')
      assert.match(drawer.allText(),/Best 83/)
      const localReplay=drawer.querySelector('.cabinet-score-row')
      assert.equal(localReplay.tagName,'BUTTON')
      assert.match(localReplay.textContent,/Offline \*.* · Watch$/)
      assert.doesNotMatch(drawer.allText(),/No scores yet|0 public/)
      release()
      await new Promise(resolve => setTimeout(resolve,0))
      assert.doesNotMatch(drawer.allText(),/No scores yet/)
      const sync=()=>win.dispatchEvent(Object.assign(new Event('id-sync-state'),{detail:{state:'synced'}}))
      sync()
      sync()
      await new Promise(resolve => setTimeout(resolve,0))
      assert.equal(requests,2)
      assert.match(drawer.allText(),/Night · 95 · Verified · Roc · Watch/)
      api.close()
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
      // Option 4 default-hidden: self_reported rows are hidden until opt-in checkbox is enabled
      assert.equal(drawer.allText().includes('OverlapBob'), false)
      const cb = drawer.querySelector('.cabinet-self-reported-toggle')?.children?.[0]
      assert.ok(cb, 'Expected self-reported opt-in checkbox in cabinet drawer')
      seenOffsets.length = 0
      cb.checked = true
      cb.onchange()
      await new Promise(r => setTimeout(r, 15))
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
    // Option 4 default-hidden: self-reported rows are hidden before opt-in checkbox is enabled
    const defaultText = host.allText()
    assert.equal(defaultText.includes('SelfOne'), false)
    assert.equal(defaultText.includes('Neighbor'), false)
    const cb = host.querySelectorAll(el => el.tagName === 'INPUT' && el.type === 'checkbox')[0]
    assert.ok(cb, 'Expected self-reported opt-in checkbox in scorebook')
    cb.checked = true
    cb.onchange()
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

// The VM blocks below omit the player's imports. Use the real run journal
// for both persistence paths so a missing or stubbed import fails this test.
function namedGraphRun(runId) {
  const name = 'u-' + 'a'.repeat(64) + '/art/hat'
  const ref = digest(new TextEncoder().encode('hat'))
  let data = null
  const guest = {
    reset() { data = null },
    update() {},
    sendHostEvent(event) { data = event.value.data },
    wants: () => ({requests: data === null ? [{id: 'art', cap: 'graph.get', args: {name}}] : []}),
    snapshot: () => JSON.stringify({data}),
    records: () => ({data}),
  }
  const session = new liveSession.RunSession({
    runId, appId: 'comet-rally', guest, clock: () => 1000,
    consent: {privateArchive: true, publicGraph: true},
  })
  session.start()
  const [call] = session.issueEffects(r => r.cap === 'graph.get')
  const value = {name, ref, version: '1.0', via: 'newest', size: 3, encoding: 'utf8', data: 'hat'}
  const binding = {target: ref, version: value.version, via: value.via, seq: 37}
  resolveGraphRead(session, call, value, binding, liveSession)
  return {session, binding}
}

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
    'bindSessionFilters(document.body,',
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
      localGraphFields,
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
      localGraphFields,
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

  // 2. A transport attempt limit was never an acknowledgement. Preserve its count and retry.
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
    assert.equal(h.stored.verifyDone, undefined)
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
  // 5. Replacing the live session while a write is queued cannot replace
  // the binding paired with the already captured frames.
  {
    const {session, binding} = namedGraphRun('run-live-graph')
    const h = makeHarness({runId: session.runId})
    h.ctx.runSession = session
    const writing = h.ctx.persistLocalRun(false)
    h.ctx.runSession = namedGraphRun('run-replacement').session
    await writing
    assert.deepEqual(h.stored.graphBindings[0].binding, binding)
    assert.deepEqual(localReplayBundle(h.stored, liveSession), session.exportBundle())
  }
})

test('R5-M3 i5 • persistLocalRun skips putRun when getRun rejects on ended runs', async () => {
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

  const makeHarness = ({initialRecord, lifecycle = 'ended', runId = 'run-i5-geterr'}) => {
    let stored = initialRecord ? structuredClone(initialRecord) : null
    let putCalls = 0
    const runStore = {
      getRun: async () => { throw new Error('IDB transient read error') },
      putRun: async rec => {
        putCalls++
        stored = structuredClone(rec)
      },
    }
    const ctx = {
      localGraphFields,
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
      replayPanel: null,
      immersive: false,
      syncedRunIds: new Set(),
      verifiedRunIds: new Set(),
      verifyDoneRunIds: new Set(),
      verifyBackoff: new Map(),
      pendingLocalWrites: new Map(),
      window: {dispatchEvent() {}},
      localGraphFields,
      Event,
      Promise,
      Symbol,
      Map,
      Set,
      Math,
      Number,
      Date,
    }
    vm.createContext(ctx)
    vm.runInContext(trackSrc + '\n' + hydrateSrc + '\n' + persistSrc, ctx)
    return {
      ctx,
      get stored() { return stored },
      get putCalls() { return putCalls },
    }
  }

  // Empty in-memory Sets + getRun rejection on ended run => must skip putRun and preserve IDB flags.
  {
    const initial = {
      runId: 'run-i5-empty',
      appId: 'asteroids',
      synced: true,
      verified: true,
      verifyDone: true,
      verifyAttempts: 2,
    }
    const h = makeHarness({initialRecord: initial, runId: 'run-i5-empty'})
    await h.ctx.persistLocalRun(true)
    assert.equal(h.putCalls, 0)
    assert.deepEqual(h.stored, initial)
  }

  // Partial in-memory Sets + getRun rejection on ended run => must skip putRun and preserve IDB flags.
  {
    const initial = {
      runId: 'run-i5-partial',
      appId: 'asteroids',
      synced: true,
      verified: false,
      verifyDone: true,
      verifyAttempts: 3,
    }
    const h = makeHarness({initialRecord: initial, runId: 'run-i5-partial'})
    h.ctx.syncedRunIds.add('run-i5-partial')
    h.ctx.verifyBackoff.set('run-i5-partial', {attempts: 1, nextAt: Date.now() + 60_000})
    await h.ctx.persistLocalRun(false)
    assert.equal(h.putCalls, 0)
    assert.deepEqual(h.stored, initial)
  }

  // Non-ended active run + getRun rejection => still persists fresh playing state.
  {
    const h = makeHarness({initialRecord: null, lifecycle: 'playing', runId: 'run-i5-active'})
    await h.ctx.persistLocalRun(false)
    assert.equal(h.putCalls, 1)
    assert.equal(h.stored.synced, false)
    assert.equal(h.stored.verified, false)
  }
})

test('R5-M3 i5 • archiveDetachedSession preserves synced/verified/verifyDone/verifyAttempts and guards getRun rejection', async () => {
  const vm = await import('node:vm')
  const playerSrc = read('../player/player.mjs')

  const extractBlock = (src, startMarker, endMarker) => {
    const start = src.indexOf(startMarker)
    assert.notEqual(start, -1, 'missing marker: ' + startMarker)
    const end = src.indexOf(endMarker, start)
    assert.notEqual(end, -1, 'missing end marker: ' + endMarker)
    return src.slice(start, end)
  }

  const trackSrc = extractBlock(playerSrc, 'function trackLocalWrite(runId, writeFn) {', 'async function awaitLocalWrite(runId) {')
  const awaitSrc = extractBlock(playerSrc, 'async function awaitLocalWrite(runId) {', 'function cloneBundleRecord(')
  const cloneSrc = extractBlock(playerSrc, 'function cloneBundleRecord(runId, bundle) {', 'function hydrateVerifyState(')
  const hydrateSrc = extractBlock(playerSrc, 'function hydrateVerifyState(runId, record) {', 'function recordVerifyFailure(')
  const recordFailSrc = extractBlock(playerSrc, 'function recordVerifyFailure(runId, prevAttempts = 0) {', 'function canRetryVerify(')
  const canRetrySrc = extractBlock(playerSrc, 'function canRetryVerify(runId, record) {', 'function flushRunToServer(')
  const archiveSrc = extractBlock(playerSrc, 'function archiveDetachedSession(prevSession, reason) {', 'async function finishAndArchiveRun(')

  const makeHarness = ({
    runId = 'run-arch-1',
    initialRecord = null,
    frames = [{seq: 1}],
    runAckedSeq = 1,
    runStartedRemote = true,
    throwOnGetRun = false,
    verifyResult = {ok: false},
    populatedSets = false,
  } = {}) => {
    let stored = initialRecord ? structuredClone(initialRecord) : null
    const putHistory = []
    let flushCalls = 0
    let verifyCalls = 0
    let startCalls = 0
    const runStore = {
      getRun: async id => {
        if (throwOnGetRun) throw new Error('IDB read failed')
        return stored && stored.runId === id ? structuredClone(stored) : null
      },
      putRun: async rec => {
        putHistory.push({synced: rec.synced, verified: rec.verified, verifyDone: rec.verifyDone, verifyAttempts: rec.verifyAttempts})
        stored = structuredClone(rec)
      },
      stats: async () => ({unsyncedCount: stored?.synced ? 0 : 1, unsyncedBytes: 0}),
    }
    const runSync = {
      startRun: async () => { startCalls++; return {ok: true} },
      flushFrames: async () => { flushCalls++; return {ok: true} },
      verifyRun: async () => { verifyCalls++; return verifyResult },
    }
    const syncedRunIds = new Set()
    const verifiedRunIds = new Set()
    const verifyDoneRunIds = new Set()
    const verifyBackoff = new Map()
    if (populatedSets) {
      syncedRunIds.add(runId)
      verifiedRunIds.add(runId)
      verifyDoneRunIds.add(runId)
      verifyBackoff.set(runId, {attempts: 2, nextAt: Date.now() + 60_000})
    }
    const ctx = {
      localGraphFields,
      runStore,
      runSync,
      runSyncPromise: Promise.resolve(),
      activeSyncRunId: null,
      runAckedSeq,
      runStartedRemote,
      pair: null,
      player: 'p1',
      replayPanel: null,
      syncedRunIds,
      verifiedRunIds,
      verifyDoneRunIds,
      verifyBackoff,
      pendingLocalWrites: new Map(),
      navigator: {onLine: true},
      isPoolApp: () => false,
      isRunHosted: () => true,
      verifiedRunSyncOwner: () => 'u-' + 'a'.repeat(64),
      activeRunConsent: () => ({privateArchive: true, publicGraph: true}),
      emitSyncState() {},
      localGraphFields,
      Promise,
      Symbol,
      Map,
      Set,
      Math,
      Number,
      Date,
      Array,
    }
    vm.createContext(ctx)
    vm.runInContext(
      [trackSrc, awaitSrc, cloneSrc, hydrateSrc, recordFailSrc, canRetrySrc, archiveSrc].join('\n'),
      ctx,
    )
    const prevSession = {
      lifecycle: 'ended',
      end() {},
      exportBundle: () => ({
        header: {runId, appId: 'comet-rally', startedAt: 1, consent: {privateArchive: true, publicGraph: true}},
        frames,
        summary: {lifecycle: 'ended', offline: false},
      }),
    }
    return {
      ctx,
      prevSession,
      putHistory,
      get stored() { return stored },
      get startCalls() { return startCalls },
      get flushCalls() { return flushCalls },
      get verifyCalls() { return verifyCalls },
      async wait() {
        await ctx.awaitLocalWrite(runId)
        await ctx.runSyncPromise
        await new Promise(r => setTimeout(r, 10))
      },
    }
  }

  // Case A: empty in-memory Sets + !pending.length early return preserves all 4 IDB flags.
  {
    const h = makeHarness({
      runId: 'run-arch-a',
      initialRecord: {runId: 'run-arch-a', appId: 'comet-rally', synced: true, verified: true, verifyDone: true, verifyAttempts: 2},
      frames: [{seq: 1}],
      runAckedSeq: 1,
      populatedSets: false,
    })
    h.ctx.archiveDetachedSession(h.prevSession, 'checkpoint_load')
    await h.wait()
    assert.equal(h.flushCalls, 0)
    assert.equal(h.verifyCalls, 0)
    assert.equal(h.stored.synced, true)
    assert.equal(h.stored.verified, true)
    assert.equal(h.stored.verifyDone, true)
    assert.equal(h.stored.verifyAttempts, 2)
    assert.equal(h.putHistory[0].synced, true)
    assert.equal(h.putHistory[0].verified, true)
    assert.equal(h.putHistory[0].verifyDone, true)
    assert.equal(h.putHistory[0].verifyAttempts, 2)
  }

  // Case B: populated in-memory Sets + !pending.length preserves all flags even if initialRecord is null.
  {
    const h = makeHarness({
      runId: 'run-arch-b',
      initialRecord: null,
      frames: [{seq: 1}],
      runAckedSeq: 1,
      populatedSets: true,
    })
    h.ctx.archiveDetachedSession(h.prevSession, 'save_import')
    await h.wait()
    assert.equal(h.verifyCalls, 0)
    assert.equal(h.stored.synced, true)
    assert.equal(h.stored.verified, true)
    assert.equal(h.stored.verifyDone, true)
    assert.equal(h.stored.verifyAttempts, 2)
  }

  // Case C: getRun rejection on ended detached run skips putRun and never clobbers flags.
  {
    const initial = {runId: 'run-arch-c', appId: 'comet-rally', synced: true, verified: true, verifyDone: true, verifyAttempts: 1}
    const h = makeHarness({
      runId: 'run-arch-c',
      initialRecord: initial,
      frames: [{seq: 1}],
      runAckedSeq: 1,
      throwOnGetRun: true,
    })
    h.ctx.archiveDetachedSession(h.prevSession, 'cloud_restore')
    await h.wait()
    assert.equal(h.putHistory.length, 0)
    assert.deepEqual(h.stored, initial)
  }

  // Case D: pending.length > 0 on already-verified/done run does NOT re-verify and preserves flags.
  {
    const h = makeHarness({
      runId: 'run-arch-d',
      initialRecord: {runId: 'run-arch-d', appId: 'comet-rally', synced: true, verified: true, verifyDone: true, verifyAttempts: 1},
      frames: [{seq: 1}, {seq: 2}],
      runAckedSeq: 1,
      populatedSets: false,
    })
    h.ctx.archiveDetachedSession(h.prevSession, 'progress_restore')
    await h.wait()
    assert.equal(h.flushCalls, 1)
    assert.equal(h.verifyCalls, 0)
    assert.equal(h.stored.synced, true)
    assert.equal(h.stored.verified, true)
    assert.equal(h.stored.verifyDone, true)
    assert.equal(h.stored.verifyAttempts, 1)
  }

  // Case E: pending.length > 0 on unverified run preserves prior verifyAttempts when verify fails.
  {
    const h = makeHarness({
      runId: 'run-arch-e',
      initialRecord: {runId: 'run-arch-e', appId: 'comet-rally', synced: false, verified: false, verifyAttempts: 1},
      frames: [{seq: 1}, {seq: 2}],
      runAckedSeq: 1,
      verifyResult: {ok: false},
    })
    h.ctx.archiveDetachedSession(h.prevSession, 'notebook_replace')
    await h.wait()
    assert.equal(h.flushCalls, 1)
    assert.equal(h.verifyCalls, 1)
    assert.equal(h.stored.synced, true)
    assert.equal(h.stored.verified, false)
    assert.equal(h.stored.verifyAttempts, 2)
  }
  // Case F: sync sees just the guest transcript. The metadata update
  // following the upload must preserve the detached session's private row.
  {
    const {session, binding} = namedGraphRun('run-detached-graph')
    session.end()
    const h = makeHarness({runId: session.runId, runAckedSeq: 0, runStartedRemote: false})
    const sent = []
    h.ctx.runSync.startRun = async header => { sent.push(structuredClone(header)); return {ok: true} }
    h.ctx.runSync.flushFrames = async (id, frames) => { sent.push(id, structuredClone(frames)); return {ok: true} }
    h.ctx.archiveDetachedSession(session, 'save_import')
    await h.wait()
    assert.deepEqual(sent, [session.header, session.runId, session.frames])
    assert.equal(h.stored.synced, true)
    assert.deepEqual(h.stored.graphBindings[0].binding, binding)
    assert.deepEqual(localReplayBundle(h.stored, liveSession), session.exportBundle())
  }
})

test('R5-M3 i6 • super/hotel.css overrides community/appearance.css light themes without clobbering super/fixtures.css', async () => {
  const {themes} = await import('../community/appearance.mjs')
  const hotelCss = read('./hotel.css')
  const fixturesCss = read('./fixtures.css')
  const appearanceCss = read('../community/appearance.css')

  const relLum = hex => {
    const clean = hex.replace('#', '').slice(0, 6)
    const ch = [0, 2, 4].map(i => parseInt(clean.slice(i, i + 2), 16) / 255)
      .map(c => (c <= 0.03928 ? c / 12.92 : ((c + 0.055) / 1.055) ** 2.4))
    return 0.2126 * ch[0] + 0.7152 * ch[1] + 0.0722 * ch[2]
  }
  const contrast = (fg, bg) => {
    const [hi, lo] = [relLum(fg), relLum(bg)].sort((a, b) => b - a)
    return (hi + 0.05) / (lo + 0.05)
  }

  // Confirm all 4 light Launchpad themes genuinely collapse under appearance.css alone.
  const lightThemes = themes.filter(t => t.light)
  assert.deepEqual(lightThemes.map(t => t.id).sort(), ['ink', 'meadow', 'paper', 'sky'])
  for (const t of lightThemes) {
    assert.ok(contrast(t.colors.text, '#201933') < 4.5, `${t.id} text unexpectedly passed on #201933`)
    assert.ok(contrast(t.colors.link, '#221c3b') < 4.5, `${t.id} link unexpectedly passed on #221c3b`)
  }

  // Confirm Super's pinned dark-surface inks clear WCAG AA (4.5:1) and AAA (7:1) on every dark surface.
  for (const bg of ['#18132c', '#201933', '#221c3b']) {
    assert.ok(contrast('#fff3d8', bg) >= 7, `#fff3d8 on ${bg} must be >= 7:1`)
    assert.ok(contrast('#7bf6d1', bg) >= 7, `#7bf6d1 on ${bg} must be >= 7:1`)
    assert.ok(contrast('#ffba68', bg) >= 7, `#ffba68 on ${bg} must be >= 7:1`)
  }
  assert.ok(contrast('#18132c', '#7bf6d1') >= 7, '#18132c on #7bf6d1 must be >= 7:1')

  // Verify exact appearance.css selectors are strictly out-specified in hotel.css (CSS Selectors L4).
  const spec = sel => {
    const add = (a, b) => [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
    const maxOf = list => list.reduce((best, cur) => (
      cur[0] !== best[0] ? (cur[0] > best[0] ? cur : best)
        : cur[1] !== best[1] ? (cur[1] > best[1] ? cur : best)
          : (cur[2] > best[2] ? cur : best)
    ), [0, 0, 0])
    const splitArgs = inner => {
      const out = []
      let depth = 0, start = 0
      for (let i = 0; i < inner.length; i++) {
        if (inner[i] === '(') depth++
        else if (inner[i] === ')') depth--
        else if (inner[i] === ',' && depth === 0) {
          out.push(inner.slice(start, i))
          start = i + 1
        }
      }
      out.push(inner.slice(start))
      return out
    }
    let total = [0, 0, 0]
    let s = ''
    for (let i = 0; i < sel.length; i++) {
      const fn = sel.slice(i).match(/^:(is|not|where|has)\(/)
      if (fn) {
        let j = i + fn[0].length, depth = 1
        while (j < sel.length && depth > 0) {
          if (sel[j] === '(') depth++
          else if (sel[j] === ')') depth--
          j++
        }
        if (fn[1] !== 'where') {
          total = add(total, maxOf(splitArgs(sel.slice(i + fn[0].length, j - 1)).map(spec)))
        }
        s += ' '
        i = j - 1
        continue
      }
      s += sel[i]
    }
    total[0] += (s.match(/#[a-zA-Z0-9_-]+/g) || []).length
    total[1] += (s.match(/\[[^\]]+\]/g) || []).length
    total[1] += (s.match(/\.[a-zA-Z0-9_-]+/g) || []).length
    total[1] += (s.match(/:[a-zA-Z-]+/g) || []).length
    const stripped = s
      .replace(/#[a-zA-Z0-9_-]+/g, ' ')
      .replace(/\[[^\]]+\]/g, ' ')
      .replace(/\.[a-zA-Z0-9_-]+/g, ' ')
      .replace(/:[a-zA-Z-]+/g, ' ')
    total[2] += (stripped.match(/\b[a-z][a-z0-9-]*\b/gi) || []).length
    return total
  }
  const beats = (a, b) => a[0] !== b[0] ? a[0] > b[0] : a[1] !== b[1] ? a[1] > b[1] : a[2] > b[2]

  assert.match(appearanceCss, /html\[data-id-theme\]\s+body\s*\{[^}]*color:\s*var\(--id-text\)/)
  assert.match(appearanceCss, /html\[data-id-theme\]\s+a:not\(\.button,\s*\.logo,\s*\.brand,\s*\.primary,\s*\.home,\s*\.skip-link\)\s*\{[^}]*color:\s*var\(--id-link\)/)
  assert.match(appearanceCss, /html\[data-id-theme\]\s+:focus-visible\s*\{[^}]*outline:\s*2px solid var\(--id-warm\)/)

  assert.ok(beats(spec('html[data-id-theme][data-id-theme]'), spec('html[data-id-theme]')))
  assert.ok(beats(spec('html[data-id-theme] body[data-shell-mode="super"]'), spec('html[data-id-theme] body')))
  assert.ok(beats(spec('html[data-id-theme][data-id-theme] body'), spec('html[data-id-theme] body')))
  assert.ok(beats(
    spec('html[data-id-theme] body[data-shell-mode="super"] a:not(.button, .logo, .brand, .primary, .home, .active):where(:not(#id-appearance *))'),
    spec('html[data-id-theme] a:not(.button, .logo, .brand, .primary, .home, .skip-link)'),
  ))
  assert.ok(beats(
    spec('html[data-id-theme][data-id-theme] body a:not(.button, .logo, .brand, .primary, .home, .active):where(:not(#id-appearance *))'),
    spec('html[data-id-theme] a:not(.button, .logo, .brand, .primary, .home, .skip-link)'),
  ))
  assert.ok(beats(
    spec('html[data-id-theme][data-id-theme] body a.active'),
    spec('html[data-id-theme] a:not(.button, .logo, .brand, .primary, .home, .skip-link)'),
  ))
  assert.ok(beats(
    spec('html[data-id-theme] body[data-shell-mode="super"] :is(button, input, select, textarea, a, summary, canvas, [tabindex]):focus-visible'),
    spec('html[data-id-theme] :focus-visible'),
  ))
  assert.ok(beats(spec('#world:focus-visible'), spec('html[data-id-theme] :focus-visible')))

  // Verify dark-surface base rules, low-specificity textarea inheritance, active links, and focus outlines.
  assert.match(hotelCss, /html\[data-id-theme\]\[data-id-theme\]\s*\{[^}]*color-scheme:\s*dark;[^}]*background-color:\s*#18132c;[^}]*color:\s*#fff3d8;/s)
  assert.match(hotelCss, /html\[data-id-theme\] body\[data-shell-mode="super"\],\s*html\[data-id-theme\]\[data-id-theme\] body\s*\{[^}]*--ink:\s*#18132c;[^}]*background-color:\s*#18132c;[^}]*color:\s*#fff3d8;/s)
  assert.match(hotelCss, /^button,\s*input,\s*select,\s*textarea,\s*a\s*\{[^}]*font:\s*inherit;[^}]*color:\s*inherit;/m)
  assert.match(hotelCss, /:where\(button:active, \.active, \.control-prefs > div button:last-child, \.cabinet-scores button\[aria-pressed="true"\]\)\s*\{[^}]*color:\s*#18132c;/s)
  assert.match(hotelCss.replace(/\s+/g, ' '), /html\[data-id-theme\] body\[data-shell-mode="super"\] a:not\(\.button, \.logo, \.brand, \.primary, \.home, \.active\):where\(:not\(#id-appearance \*\)\),\s*html\[data-id-theme\]\[data-id-theme\] body a:not\(\.button, \.logo, \.brand, \.primary, \.home, \.active\):where\(:not\(#id-appearance \*\)\)\s*\{[^}]*color:\s*var\(--mint\);/s)
  assert.match(hotelCss, /:is\(a\.cabinet-watch-runs, a\.cabinet-drawer-runs\)\s*\{[^}]*color:\s*var\(--hot\);/s)
  assert.match(hotelCss, /body a\.active\s*\{[^}]*color:\s*#18132c;/s)
  assert.match(hotelCss, /:is\(button, input, select, textarea, a, summary, canvas, \[tabindex\]\):focus-visible\s*\{[^}]*outline:\s*3px solid var\(--hot\);/s)
  assert.match(hotelCss, /(?:^|[,\s])#world:focus-visible\s*(?:,[^{}]*)?\{[^}]*outline:\s*3px solid var\(--hot\);/s)
  assert.match(hotelCss, /#world:focus:not\(:focus-visible\)\s*\{[^}]*outline:\s*0;/s)
  const hotelCssNoComments = hotelCss.replace(/\/\*[\s\S]*?\*\//g, '')
  for (const [, selList, body] of hotelCssNoComments.matchAll(/([^{}]+)\{([^}]*)\}/g)) {
    const selectors = selList.split(',').map((s) => s.trim())
    const targetsUnconditionalWorld = selectors.some(
      (s) => /(?:^|\s)#world(?::focus)?$/.test(s) && !s.includes(':focus-visible'),
    )
    if (targetsUnconditionalWorld) {
      assert.doesNotMatch(
        body,
        /(?:^|;)\s*outline(?:-width|-style)?\s*:\s*(?:0(?:px)?|none)\b/i,
        `hotel.css must not unconditionally disable #world outline overriding :focus-visible: ${selList.trim()}`,
      )
    }
  }

  // Guard against blanket html[data-id-theme] color rules that out-specify super/fixtures.css light-background buttons.
  const themeColorBlocks = [...hotelCss.matchAll(/([^{}]*html\[data-id-theme\][^{}]*)\{([^}]*)\}/g)]
    .filter(([, , body]) => /(?:^|;)\s*color\s*:/.test(body))
  for (const [, selList] of themeColorBlocks) {
    assert.doesNotMatch(
      selList,
      /:where\([^)]*\b(?:button|input|select|textarea)\b(?![^,)]*(?::active|\[aria-pressed="true"\]|:last-child))/,
      `hotel.css must not blanket-override control color at high specificity: ${selList.trim()}`,
    )
    assert.doesNotMatch(
      selList,
      /(?:^|,|\s)(?:button|input|select|textarea)(?=\s*(?:,|$))/,
      `hotel.css must not blanket-override bare control color under html[data-id-theme]: ${selList.trim()}`,
    )
  }
  assert.match(hotelCss, /body\s*\{[^}]*color:\s*#fff3d8;/s)

  // Confirm fixtures.css light-background buttons retain dark ink with high contrast.
  const fixturePairs = [
    [/\.rally button\[data-play\]\s*\{[^}]*background:\s*(#[0-9a-f]+);[^}]*color:\s*(#[0-9a-f]+);/s, 'rally play'],
    [/\.lantern-game \.pair button\s*\{[^}]*color:\s*(#[0-9a-f]+);[^}]*background:\s*var\(--jade\);/s, 'lantern pair', '#63f5d3'],
    [/\.br-tools button\[aria-pressed="true"\],\s*\.br-tools \[data-hit\]\s*\{[^}]*background:\s*(#[0-9a-f]+);[^}]*color:\s*(#[0-9a-f]+);/s, 'backroom tools'],
    [/\.br-board button\s*\{[^}]*color:\s*(#[0-9a-f]+);[^}]*background:\s*(#[0-9a-f]+);/s, 'chess board'],
    [/\.br-keys button,\s*\.br-desk \.br-mouse\s*\{[^}]*background:\s*(#[0-9a-f]+);[^}]*color:\s*(#[0-9a-f]+);/s, 'desk keys'],
  ]
  for (const [re, label, explicitBg] of fixturePairs) {
    const m = fixturesCss.match(re)
    assert.ok(m, `missing fixtures.css rule for ${label}`)
    const [a, b] = [m[1], explicitBg || m[2]]
    assert.ok(contrast(a, b) >= 7, `${label} contrast must stay >= 7:1 (${a} vs ${b})`)
  }
})

test('R5-M6 i2 • player.mjs inlineVerify maps status properly, enforces Pool gate, skips redundant verifyRun on rate_limited/divergent, and keeps flushQueuedRuns rank label', async () => {
  const vm = await import('node:vm')
  const playerSrc = read('../player/player.mjs')
  const extract = (startMarker, endMarker) => {
    const start = playerSrc.indexOf(startMarker)
    assert.notEqual(start, -1, 'missing marker: ' + startMarker)
    const end = playerSrc.indexOf(endMarker, start)
    assert.notEqual(end, -1, 'missing end marker: ' + endMarker)
    return playerSrc.slice(start, end)
  }
  const src = [
    extract('function trackLocalWrite(runId, writeFn) {', 'async function awaitLocalWrite(runId) {'),
    extract('async function awaitLocalWrite(runId) {', 'function cloneBundleRecord('),
    extract('function cloneBundleRecord(runId, bundle) {', 'function hydrateVerifyState('),
    extract('function hydrateVerifyState(runId, record) {', 'function recordVerifyFailure('),
    extract('function recordVerifyFailure(runId, prevAttempts = 0) {', 'function canRetryVerify('),
    extract('function canRetryVerify(runId, record) {', 'function flushRunToServer('),
    extract('function flushRunToServer({ keepalive = false } = {}) {', 'let queueFlushing = false;'),
    'let queueFlushing = false;',
    extract('function flushQueuedRuns() {', 'function startFreshRunSession('),
    extract('function archiveDetachedSession(prevSession, reason) {', 'async function finishAndArchiveRun('),
  ].join('\n')

  const owner = 'u-' + 'b'.repeat(64)
  const makeCtx = ({ runId, appId = 'asteroids', pool = false, inlineRes, verifyRes = { ok: false }, initialRecord = null, seedQueue = false }) => {
    const records = new Map()
    if (initialRecord) records.set(runId, structuredClone(initialRecord))
    let verifyCalls = 0
    const syncEvents = []
    const bundle = {
      header: {
        runId,
        appId,
        startedAt: 1000,
        participants: [{ seat: 1, playerId: owner }],
        consent: { privateArchive: true, publicGraph: !pool },
      },
      frames: [{ seq: 1 }, { seq: 2 }],
      summary: { offline: false, lifecycle: 'ended' },
    }
    const runStore = {
      getRun: async (id) => (records.has(id) ? structuredClone(records.get(id)) : null),
      putRun: async (rec) => { records.set(rec.runId, structuredClone(rec)) },
      listRuns: async () => (seedQueue ? [...records.values()].map((r) => structuredClone(r)) : []),
      stats: async () => {
        const unsyncedCount = [...records.values()].filter((r) => !r.synced).length
        return { unsyncedCount, unsyncedBytes: 0 }
      },
    }
    const runSync = {
      startRun: async () => ({ ok: true }),
      flushFrames: async () => ({ ok: true, data: inlineRes }),
      uploadBundle: async () => ({ ok: true, data: inlineRes }),
      verifyRun: async () => { verifyCalls++; return verifyRes },
    }
    const ctx = {
      localGraphFields,
      runStore,
      runSync,
      runSyncPromise: Promise.resolve(),
      runSession: { lifecycle: 'ended', exportBundle: () => bundle },
      activeSyncRunId: null,
      runAckedSeq: 0,
      runStartedRemote: false,
      pair: null,
      player: 1,
      replayPanel: null,
      syncedRunIds: new Set(),
      verifiedRunIds: new Set(),
      verifyDoneRunIds: new Set(),
      verifyBackoff: new Map(),
      pendingLocalWrites: new Map(),
      navigator: { onLine: true },
      isPoolApp: (id) => pool || id === 'backroom-pool',
      isRunHosted: () => true,
      verifiedRunSyncOwner: () => owner,
      activeRunConsent: () => ({ privateArchive: true, publicGraph: !pool }),
      emitSyncState: (state, detail) => syncEvents.push({ state, ...detail }),
      localGraphFields,
      Promise, Symbol, Map, Set, Math, Number, Date, Array,
    }
    vm.createContext(ctx)
    vm.runInContext(src, ctx)
    return {
      ctx, bundle, records, syncEvents,
      get verifyCalls() { return verifyCalls },
    }
  }

  // 1. flushRunToServer: verified inline /frames with status:'ended' writes 'verified' (not 'ended') + rank label
  {
    const h = makeCtx({
      runId: 'run-m6-1',
      inlineRes: { ok: true, ended: true, status: 'ended', verified: true, rank: 42, totalPlayers: 9420 },
    })
    await h.ctx.flushRunToServer()
    const rec = h.records.get('run-m6-1')
    assert.equal(rec.verified, true)
    assert.equal(rec.verifyDone, true)
    assert.equal(rec.verificationStatus, 'verified')
    assert.equal(h.verifyCalls, 0)
    assert.equal(h.syncEvents.at(-1).label, 'Synced · #42 of 9,420')
  }

  // 2. flushRunToServer: Pool hard-veto blocks all inlineVerify fields
  {
    const h = makeCtx({
      runId: 'run-m6-pool',
      appId: 'backroom-pool',
      pool: true,
      inlineRes: { ok: true, ended: true, status: 'ended', verified: true, verificationStatus: 'verified', rank: 1, totalPlayers: 1 },
    })
    await h.ctx.flushRunToServer()
    const rec = h.records.get('run-m6-pool')
    assert.equal(rec.verified, undefined)
    assert.equal(rec.verifyDone, undefined)
    assert.equal(rec.verificationStatus, undefined)
    assert.equal(h.verifyCalls, 0)
    assert.equal(h.syncEvents.at(-1).label, 'Synced to Cloudflare')
  }

  // 3. flushRunToServer: rate_limited skips verifyRun, keeps verifyDone unset & attempts=0, schedules backoff
  {
    const h = makeCtx({
      runId: 'run-m6-rl',
      inlineRes: { ok: true, ended: true, status: 'ended', verified: false, verificationStatus: 'rate_limited' },
    })
    await h.ctx.flushRunToServer()
    const rec = h.records.get('run-m6-rl')
    assert.equal(h.verifyCalls, 0)
    assert.equal(rec.verificationStatus, 'rate_limited')
    assert.equal(rec.verified, undefined)
    assert.equal(rec.verifyDone, undefined)
    assert.equal(rec.verifyAttempts, 0)
    assert.ok(h.ctx.verifyBackoff.get('run-m6-rl').nextAt > Date.now())
    assert.equal(h.syncEvents.at(-1).state, 'queued')
    assert.equal(h.syncEvents.at(-1).label, 'Uploaded · rank check retrying')
  }

  // 4. flushRunToServer: divergent skips verifyRun and marks verifyDone=true
  {
    const h = makeCtx({
      runId: 'run-m6-div',
      inlineRes: { ok: true, ended: true, status: 'ended', verified: false, verificationStatus: 'divergent' },
    })
    await h.ctx.flushRunToServer()
    const rec = h.records.get('run-m6-div')
    assert.equal(h.verifyCalls, 0)
    assert.equal(rec.verificationStatus, 'divergent')
    assert.equal(rec.verified, undefined)
    assert.equal(rec.verifyDone, true)
  }

  // 5. flushQueuedRuns: verified inline /frames preserves 'verified' and rank label
  {
    const init = {
      runId: 'run-m6-q1',
      appId: 'asteroids',
      synced: false,
      header: { runId: 'run-m6-q1', appId: 'asteroids', startedAt: 1000, participants: [{ seat: 1, playerId: owner }], consent: { privateArchive: true, publicGraph: true } },
      frames: [{ seq: 1 }],
      summary: { offline: false, lifecycle: 'ended' },
    }
    const h = makeCtx({
      runId: 'run-m6-q1',
      initialRecord: init,
      seedQueue: true,
      inlineRes: { ok: true, ended: true, status: 'ended', verified: true, rank: 7, totalPlayers: 100 },
    })
    await h.ctx.flushQueuedRuns()
    const rec = h.records.get('run-m6-q1')
    assert.equal(h.verifyCalls, 0)
    assert.equal(rec.verificationStatus, 'verified')
    assert.equal(h.syncEvents.at(-1).label, 'Synced · #7 of 100')
  }

  // 6. flushQueuedRuns: rate_limited skips verifyRun & keeps retryable
  {
    const init = {
      runId: 'run-m6-qrl',
      appId: 'asteroids',
      synced: false,
      verifyAttempts: 0,
      header: { runId: 'run-m6-qrl', appId: 'asteroids', startedAt: 1000, participants: [{ seat: 1, playerId: owner }], consent: { privateArchive: true, publicGraph: true } },
      frames: [{ seq: 1 }],
      summary: { offline: false, lifecycle: 'ended' },
    }
    const h = makeCtx({
      runId: 'run-m6-qrl',
      initialRecord: init,
      seedQueue: true,
      inlineRes: { ok: true, ended: true, status: 'ended', verified: false, verificationStatus: 'rate_limited' },
    })
    await h.ctx.flushQueuedRuns()
    const rec = h.records.get('run-m6-qrl')
    assert.equal(h.verifyCalls, 0)
    assert.equal(rec.verificationStatus, 'rate_limited')
    assert.equal(rec.verifyDone, undefined)
    assert.equal(rec.verifyAttempts, 0)
    assert.equal(h.syncEvents.at(-1).label, 'Uploaded · rank check retrying')
  }

  // 7. flushQueuedRuns: divergent skips verifyRun and marks verifyDone=true
  {
    const init = {
      runId: 'run-m6-qdiv',
      appId: 'asteroids',
      synced: false,
      header: { runId: 'run-m6-qdiv', appId: 'asteroids', startedAt: 1000, participants: [{ seat: 1, playerId: owner }], consent: { privateArchive: true, publicGraph: true } },
      frames: [{ seq: 1 }],
      summary: { offline: false, lifecycle: 'ended' },
    }
    const h = makeCtx({
      runId: 'run-m6-qdiv',
      initialRecord: init,
      seedQueue: true,
      inlineRes: { ok: true, ended: true, status: 'ended', verified: false, verificationStatus: 'divergent' },
    })
    await h.ctx.flushQueuedRuns()
    const rec = h.records.get('run-m6-qdiv')
    assert.equal(h.verifyCalls, 0)
    assert.equal(rec.verificationStatus, 'divergent')
    assert.equal(rec.verified, false)
    assert.equal(rec.verifyDone, true)
  }

  // 8. archiveDetachedSession: verified status, Pool gate, and rate_limited short-circuit
  {
    const hOk = makeCtx({
      runId: 'run-m6-a1',
      inlineRes: { ok: true, ended: true, status: 'ended', verified: true, rank: 3, totalPlayers: 50 },
    })
    hOk.ctx.archiveDetachedSession({ lifecycle: 'ended', exportBundle: () => hOk.bundle }, 'done')
    await hOk.ctx.runSyncPromise
    assert.equal(hOk.verifyCalls, 0)
    assert.equal(hOk.records.get('run-m6-a1').verificationStatus, 'verified')
    assert.equal(hOk.syncEvents.at(-1).label, 'Synced · #3 of 50')

    const hPool = makeCtx({
      runId: 'run-m6-ap',
      appId: 'backroom-pool',
      pool: true,
      inlineRes: { ok: true, ended: true, status: 'ended', verified: true, verificationStatus: 'verified' },
    })
    hPool.ctx.archiveDetachedSession({ lifecycle: 'ended', exportBundle: () => hPool.bundle }, 'done')
    await hPool.ctx.runSyncPromise
    assert.equal(hPool.verifyCalls, 0)
    assert.equal(hPool.records.get('run-m6-ap').verificationStatus, undefined)

    const hRl = makeCtx({
      runId: 'run-m6-arl',
      inlineRes: { ok: true, ended: true, status: 'ended', verified: false, verificationStatus: 'rate_limited' },
    })
    hRl.ctx.archiveDetachedSession({ lifecycle: 'ended', exportBundle: () => hRl.bundle }, 'done')
    await hRl.ctx.runSyncPromise
    assert.equal(hRl.verifyCalls, 0)
    assert.equal(hRl.records.get('run-m6-arl').verificationStatus, 'rate_limited')
    assert.equal(hRl.records.get('run-m6-arl').verifyDone, undefined)
    assert.equal(hRl.records.get('run-m6-arl').verifyAttempts, 0)
  }
})
