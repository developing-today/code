// Oracle: id_link_meta enforces LINK_RELATIONS and NFC 240-char note rules,
// id_supersedes maintains an acyclic DAG scoped to directly linked IDs,
// describeLinks enforces 2-hop privacy and optional profile enrichment, and
// unlink cleans up metadata and supersedes edges.
import { test } from "node:test";
import assert from "node:assert/strict";
import { LinkedIDs, LINK_RELATIONS, normalizeLinkNote, validPersonID } from "../src/linked-ids.mjs";
import { catalogDb } from "./catalog-db.mjs";

const idOf = ch => "u-" + ch.repeat(64);
const A = idOf("a");
const B = idOf("b");
const C = idOf("c");
const D = idOf("d");
const GUEST = idOf("0");

test("LINK_RELATIONS, validPersonID, and normalizeLinkNote enforce invariants", () => {
  assert.deepEqual(
    LINK_RELATIONS,
    ["same_person", "device", "alt", "backup", "supersedes", "superseded_by", "bot", "org", "related"],
  );
  assert.equal(Object.isFrozen(LINK_RELATIONS), true);
  assert.equal(validPersonID(A), true);
  assert.equal(validPersonID(GUEST), false);
  assert.equal(validPersonID("u-short"), false);
  assert.equal(validPersonID("bad"), false);

  assert.deepEqual(normalizeLinkNote("  cafe\u0301  "), { ok: true, value: "café" });
  assert.equal(normalizeLinkNote("x".repeat(240)).ok, true);
  assert.equal(normalizeLinkNote("x".repeat(241)).ok, false);
  assert.equal(normalizeLinkNote("line1\nline2").ok, false);
  assert.equal(normalizeLinkNote("a\u202eb").ok, false);
  for (const ch of ["\u200B", "\u2060", "\uFEFF", "\u2028", "\u2029"]) {
    assert.equal(normalizeLinkNote("a" + ch + "b").ok, false);
  }
  assert.equal(normalizeLinkNote(42).ok, false);
});

test("id_link_meta CRUD, validation, created_at preservation, and unlink cleanup", t => {
  const storage = catalogDb();
  t.after(storage.close);
  storage.sql.exec("CREATE TABLE IF NOT EXISTS web_sessions (hash TEXT PRIMARY KEY, publisher TEXT, expires INTEGER)");
  const links = new LinkedIDs(storage);
  assert.equal(links.setLinkMeta(A, B, { relation: "device", note: "Phone" }).status, 409);

  assert.equal(links.join(A, B), true);
  assert.equal(links.setLinkMeta(A, B, { relation: "bogus", note: "x" }).status, 400);
  assert.equal(links.setLinkMeta(A, B, { relation: "device", note: "x".repeat(241) }).status, 400);
  assert.equal(links.setLinkMeta(A, B, { relation: "device", note: "bad\u202enote" }).status, 400);

  const created = links.setLinkMeta(A, B, { relation: "device", note: "  Pixel 9  " }, 1000);
  assert.equal(created.ok, true);
  assert.equal(created.relation, "device");
  assert.equal(created.note, "Pixel 9");
  assert.equal(created.createdAt, 1000);
  assert.equal(created.updatedAt, 1000);

  const updated = links.setLinkMeta(A, B, { relation: "backup", note: "Cold backup" }, 2000);
  assert.equal(updated.ok, true);
  assert.equal(updated.createdAt, 1000);
  assert.equal(updated.updatedAt, 2000);
  assert.equal(updated.relation, "backup");

  assert.equal(links.describeLinks(A)[0].relation, "backup");
  assert.equal(links.describeLinks(A)[0].note, "Cold backup");
  assert.equal(links.unlinkWithSessions(A, B).ok, true);
  assert.equal(storage.sql.exec("SELECT count(*) AS n FROM id_link_meta").toArray()[0].n, 0);
});

test("id_supersedes enforces DAG acyclicity, ownership, remove, and unlink cleanup", t => {
  const storage = catalogDb();
  t.after(storage.close);
  storage.sql.exec("CREATE TABLE IF NOT EXISTS web_sessions (hash TEXT PRIMARY KEY, publisher TEXT, expires INTEGER)");
  const links = new LinkedIDs(storage);
  links.join(A, B);
  links.join(B, C);
  links.join(A, C);

  // Self-loop and invalid IDs rejected with 400.
  assert.equal(links.setSupersedes(A, A, A).status, 400);
  assert.equal(links.setSupersedes(A, GUEST, A).status, 400);
  // Unlinked third party rejected with 409.
  assert.equal(links.setSupersedes(A, A, D).status, 409);

  // Valid chain: A -> B -> C (B supersedes A, C supersedes B).
  assert.equal(links.setSupersedes(A, A, B, { note: "upgraded" }, 100).ok, true);
  assert.equal(links.setSupersedes(B, B, C, { note: "moved again" }, 200).ok, true);

  // Direct cycle (B -> A) and transitive cycle (C -> A) rejected with 409.
  const direct = links.setSupersedes(A, B, A);
  assert.equal(direct.ok, false);
  assert.equal(direct.status, 409);
  assert.match(direct.error, /cycle/i);

  const transitive = links.setSupersedes(A, C, A);
  assert.equal(transitive.ok, false);
  assert.equal(transitive.status, 409);
  assert.match(transitive.error, /cycle/i);

  // Inspect edges via describeLinks.
  const descB = links.describeLinks(B);
  assert.deepEqual(descB.find(x => x.peer === A).supersededBy, [B]);
  assert.deepEqual(descB.find(x => x.peer === C).supersedes, [B]);

  // Explicit removal works.
  assert.equal(links.setSupersedes(B, B, C, { remove: true }).ok, true);
  assert.deepEqual(links.describeLinks(B).find(x => x.peer === C).supersedes, []);

  // Unlink cleans up id_supersedes rows touching (A, B).
  assert.equal(links.unlinkWithSessions(A, B).ok, true);
  assert.equal(storage.sql.exec("SELECT count(*) AS n FROM id_supersedes").toArray()[0].n, 0);
});

test("describeLinks enforces 2-hop privacy and optional profile enrichment without private_names", t => {
  const storage = catalogDb();
  t.after(storage.close);
  const links = new LinkedIDs(storage);
  // A -- B -- C (A does NOT link to C).
  links.join(A, B);
  links.join(B, C);
  links.setSupersedes(B, B, C);

  // Without profile tables, describeLinks still works cleanly.
  const bare = links.describeLinks(A);
  assert.equal(bare.length, 1);
  assert.equal(bare[0].peer, B);
  assert.deepEqual(bare[0].supersededBy, []);
  assert.deepEqual(bare[0].supersedes, []);
  assert.equal("alias" in bare[0], false);
  assert.equal("avatar" in bare[0], false);

  // With display_profiles, profile_cards, and private_names present, enrich only public fields.
  storage.sql.exec("CREATE TABLE display_profiles(id TEXT PRIMARY KEY, alias TEXT NOT NULL, hue INTEGER)");
  storage.sql.exec("CREATE TABLE profile_cards(id TEXT PRIMARY KEY, avatar TEXT NOT NULL, about TEXT NOT NULL)");
  storage.sql.exec("CREATE TABLE private_names(owner TEXT, subject TEXT, pet TEXT NOT NULL, PRIMARY KEY(owner,subject))");
  storage.sql.exec("INSERT INTO display_profiles VALUES(?,?,?)", B, "Beta", 140);
  storage.sql.exec("INSERT INTO profile_cards VALUES(?,?,?)", B, "star", "bio");
  storage.sql.exec("INSERT INTO private_names VALUES(?,?,?)", A, B, "SecretPet");

  const enriched = links.describeLinks(A)[0];
  assert.equal(enriched.alias, "Beta");
  assert.equal(enriched.hue, 140);
  assert.equal(enriched.avatar, "star");
  assert.equal("pet" in enriched, false);
  assert.deepEqual(enriched.supersededBy, []);
});

test("unlinkWithSessions prunes orphaned peer-to-peer supersedes edges while preserving directly linked edges", t => {
  const storage = catalogDb();
  t.after(storage.close);
  storage.sql.exec("CREATE TABLE IF NOT EXISTS web_sessions (hash TEXT PRIMARY KEY, publisher TEXT, expires INTEGER)");
  const links = new LinkedIDs(storage);
  // A links B, C, and D. B and C are NOT directly linked. B and D ARE directly linked.
  links.join(A, B);
  links.join(A, C);
  links.join(A, D);
  links.join(B, D);
  // A creates B -> C (unlinked endpoints), B -> D (directly linked endpoints), and A -> D (unrelated to B).
  assert.equal(links.setSupersedes(A, B, C).ok, true);
  assert.equal(links.setSupersedes(A, B, D).ok, true);
  assert.equal(links.setSupersedes(A, A, D).ok, true);

  assert.equal(links.unlinkWithSessions(A, B).ok, true);
  const remaining = storage.sql.exec("SELECT older_id, newer_id FROM id_supersedes ORDER BY older_id, newer_id").toArray();
  assert.deepEqual(remaining, [
    { older_id: A, newer_id: D },
    { older_id: B, newer_id: D },
  ]);
});
