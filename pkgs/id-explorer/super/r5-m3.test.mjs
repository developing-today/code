import assert from 'node:assert/strict'
import fs from 'node:fs'
import path from 'node:path'
import test from 'node:test'
import {fileURLToPath} from 'node:url'
import {cabinetBack, cabinetURL, fetchCabinetScores, isReplayCapable} from './cabinet.mjs'
import {createSuperBackHandler} from './main.mjs'
import {createRunSyncClient, isPoolExcludedId, normalizeRunConsent, readRunConsent} from '../player/replay-viewer.mjs'
import {createAppServices} from '../player/club/app-services.mjs'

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
  assert.equal(mergedBoard.viewerRank.totalPlayers, 9420)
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
  assert.match(cabinet, /!e\.origin\|\|e\.origin==='null'\|\|e\.origin!==globalThis\.location\?\.origin/)
  assert.match(cabinet, /e\.source!==frame\.contentWindow/)
  assert.match(cabinet, /scoresBtn\.className='cabinet-scores-toggle'/)
  assert.match(cabinet, /const hideScores=activeGame\?\.id==='irc'/)
  assert.match(cabinet, /!loaded\.scores\.length&&!loaded\.viewerRank&&!failure/)
  assert.match(cabinet, /Load more/)
  assert.match(playerMjs, /isPoolExcludedId/)
  assert.match(playerMjs, /if \(p0 !== owner\) return false/)
  assert.match(playerMjs, /MAX_VERIFY_ATTEMPTS/)
  assert.match(playerMjs, /activeSyncRunId/)
  assert.match(scores, /isPoolExcludedId as isPoolApp/)
  assert.match(scores, /if \(sel\) sel\.disabled=finished/)
  assert.match(scores, /if \(!services\?\.online \|\| isPoolApp\(id\)\) return false/)
  assert.match(scores, /if \(isPoolApp\(id\)\) \{ resetOnline\(\); return; \}/)
  assert.doesNotMatch(scores, /book\.players\[idx\]\s*=/)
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
