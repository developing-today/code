import assert from 'node:assert/strict'
import test from 'node:test'
import {DatabaseSync} from 'node:sqlite'
import {countActorTarget, hasActorTargetIndex, indexActorTargets} from './feed-index.mjs'

function makeDb() {
  const db = new DatabaseSync(':memory:')
  db.exec(`
    CREATE TABLE events(seq INTEGER PRIMARY KEY, room TEXT, id TEXT, actor TEXT, created INTEGER);
    CREATE INDEX event_actor ON events(actor, seq);
    CREATE TABLE post_context(seq INTEGER PRIMARY KEY, target TEXT);
  `)
  const addEvent = db.prepare('INSERT INTO events(seq,room,id,actor,created) VALUES(?,?,?,?,?)')
  const addCtx = db.prepare('INSERT INTO post_context(seq,target) VALUES(?,?)')
  for (const [seq, actor, target] of [
    [1, 'u-alice', 'room-1'],
    [2, 'u-alice', 'room-1'],
    [3, 'u-bob', 'room-1'],
    [4, 'u-alice', 'room-2'],
    [5, 'u-alice', 'room-1'],
  ]) {
    addEvent.run(seq, 'lobby', `e-${seq}`, actor, seq * 100)
    addCtx.run(seq, target)
  }
  return db
}

test('hasActorTargetIndex detects projection presence before and after indexing', () => {
  const db = makeDb()
  assert.equal(hasActorTargetIndex(db), false)
  indexActorTargets(db)
  assert.equal(hasActorTargetIndex(db), true)
})

test('countActorTarget matches across indexed and unindexed paths and rejects stale rows', () => {
  const db = makeDb()
  assert.equal(countActorTarget(db, {actor: 'u-alice', target: 'room-1', through: 5}, false), 3)
  assert.equal(countActorTarget(db, {actor: 'u-alice', target: 'room-1', through: 2}, false), 2)

  indexActorTargets(db)
  // Inject a stale projection row pointing to u-bob's seq 3; recheck must exclude it.
  db.prepare('INSERT INTO super_actor_target(actor,target,seq) VALUES(?,?,?)').run('u-alice', 'room-1', 3)
  assert.equal(countActorTarget(db, {actor: 'u-alice', target: 'room-1', through: 5}, true), 3)
  assert.equal(countActorTarget(db, {actor: 'u-alice', target: 'room-1', through: 4}, true), 2)
})

test('countActorTarget rejects invalid actor, target, or through cursor', () => {
  const db = makeDb()
  indexActorTargets(db)
  assert.throws(() => countActorTarget(db, {actor: '', target: 'room-1', through: 5}), /Invalid actor-target cursor/)
  assert.throws(() => countActorTarget(db, {actor: 'u-alice', target: 'room-1', through: 0}), /Invalid actor-target cursor/)
})
