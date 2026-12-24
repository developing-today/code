// A link gives two proven sign-ins direct access to one another. Never
// follow a second hop or transfer ownership of records between namespaces.
export const LINK_RELATIONS = Object.freeze([
  "same_person",
  "device",
  "alt",
  "backup",
  "supersedes",
  "superseded_by",
  "bot",
  "org",
  "related",
]);

const RELATION_SET = new Set(LINK_RELATIONS);
const GUEST_ID = "u-" + "0".repeat(64);
const UNSAFE_NOTE_RE = /[\p{Cc}\p{Cs}\p{Bidi_Control}\u200B\u2060\uFEFF\u2028\u2029]/u;

export const validPersonID = id =>
  typeof id === "string" && /^u-[0-9a-f]{64}$/.test(id) && id !== GUEST_ID;

export function normalizeLinkNote(note) {
  if (typeof note !== "string") return { ok: false, error: "Note must be text." };
  const value = note.normalize("NFC").trim();
  if (value.length > 240) return { ok: false, error: "Keep link notes to 240 characters or fewer." };
  if (UNSAFE_NOTE_RE.test(value)) return { ok: false, error: "Remove control or hidden direction characters from the note." };
  return { ok: true, value };
}

export function inverseLinkRelation(relation) {
  if (relation === "supersedes") return "superseded_by";
  if (relation === "superseded_by") return "supersedes";
  return relation;
}

export class LinkedIDs {
  constructor(storage) {
    this.sql = (query,...args)=>storage.sql.exec(query,...args).toArray();
    this.atomic = fn=>storage.transactionSync(fn);
    this.sql("CREATE TABLE IF NOT EXISTS id_links (owner TEXT, peer TEXT, PRIMARY KEY (owner,peer))");
    this.sql(`CREATE TABLE IF NOT EXISTS id_link_meta (
      owner TEXT NOT NULL,
      peer TEXT NOT NULL,
      relation TEXT NOT NULL DEFAULT 'same_person'
        CHECK (relation IN ('same_person','device','alt','backup','supersedes','superseded_by','bot','org','related')),
      note TEXT NOT NULL DEFAULT '',
      created_at INTEGER NOT NULL,
      updated_at INTEGER NOT NULL,
      PRIMARY KEY (owner, peer)
    )`);
    this.sql(`CREATE TABLE IF NOT EXISTS id_supersedes (
      older_id TEXT NOT NULL,
      newer_id TEXT NOT NULL,
      note TEXT NOT NULL DEFAULT '',
      created_at INTEGER NOT NULL,
      PRIMARY KEY (older_id, newer_id),
      CHECK (older_id <> newer_id)
    )`);
    this.sql("CREATE TABLE IF NOT EXISTS active_ids (hash TEXT PRIMARY KEY, chosen TEXT NOT NULL)");
    this.sql("CREATE TABLE IF NOT EXISTS google_signins (subject TEXT PRIMARY KEY, publisher TEXT UNIQUE NOT NULL)");
  }
  identity(hash) {
    if (!hash) return null;
    return this.sql(`SELECT s.publisher AS root, coalesce(l.peer,s.publisher) AS id
      FROM web_sessions s LEFT JOIN active_ids a ON a.hash=s.hash
      LEFT JOIN id_links l ON l.owner=s.publisher AND l.peer=a.chosen
      WHERE s.hash=? AND s.expires>?`,hash,Date.now())[0];
  }
  list(root) {
    return this.sql("SELECT peer FROM id_links WHERE owner=? ORDER BY peer",root).map(x=>x.peer);
  }
  join(root,peer) {
    return this.atomic(()=>{
      if (peer===root || this.list(root).length>=8 || this.list(peer).length>=8) return false;
      this.sql("INSERT OR IGNORE INTO id_links VALUES(?,?),(?,?)",root,peer,peer,root);
      return true;
    });
  }
  choose(hash,root,peer) {
    if (peer!==root && !this.list(root).includes(peer)) return false;
    this.sql("INSERT OR REPLACE INTO active_ids VALUES(?,?)",hash,peer);
    return true;
  }
  setLinkMeta(root, peer, { relation, note = "" } = {}, now = Date.now()) {
    if (!this.list(root).includes(peer)) {
      return { ok: false, status: 409, error: "Link these accounts before editing their relationship." };
    }
    const rel = relation === undefined ? "same_person" : relation;
    if (typeof rel !== "string" || !RELATION_SET.has(rel)) {
      return { ok: false, status: 400, error: "Choose a valid link relationship." };
    }
    const checked = normalizeLinkNote(note);
    if (!checked.ok) return { ok: false, status: 400, error: checked.error };
    this.sql(
      `INSERT INTO id_link_meta(owner, peer, relation, note, created_at, updated_at)
       VALUES(?, ?, ?, ?, ?, ?)
       ON CONFLICT(owner, peer) DO UPDATE SET
         relation = excluded.relation,
         note = excluded.note,
         updated_at = excluded.updated_at`,
      root, peer, rel, checked.value, now, now,
    );
    const row = this.sql(
      "SELECT relation, note, created_at, updated_at FROM id_link_meta WHERE owner=? AND peer=?",
      root, peer,
    )[0];
    return {
      ok: true,
      owner: root,
      peer,
      relation: row.relation,
      note: row.note,
      createdAt: row.created_at,
      updatedAt: row.updated_at,
    };
  }
  setSupersedes(root, olderId, newerId, { note = "", remove = false } = {}, now = Date.now()) {
    return this.atomic(() => {
      if (!validPersonID(olderId) || !validPersonID(newerId) || olderId === newerId) {
        return { ok: false, status: 400, error: "Choose two different valid IDs." };
      }
      const allowed = new Set([root, ...this.list(root)]);
      if (!allowed.has(olderId) || !allowed.has(newerId)) {
        return { ok: false, status: 409, error: "Both IDs must be your account or directly linked to it." };
      }
      if (remove) {
        this.sql("DELETE FROM id_supersedes WHERE older_id=? AND newer_id=?", olderId, newerId);
        return { ok: true, removed: true, olderId, newerId };
      }
      const checked = normalizeLinkNote(note);
      if (!checked.ok) return { ok: false, status: 400, error: checked.error };
      // Reject direct and transitive cycles by walking forward from newerId.
      const seen = new Set([newerId]);
      const stack = [newerId];
      while (stack.length) {
        const current = stack.pop();
        const nextRows = this.sql("SELECT newer_id FROM id_supersedes WHERE older_id=?", current);
        for (const r of nextRows) {
          if (r.newer_id === olderId) {
            return { ok: false, status: 409, error: "Cannot mark this account as superseding: it would create a cycle." };
          }
          if (!seen.has(r.newer_id)) {
            seen.add(r.newer_id);
            stack.push(r.newer_id);
          }
        }
      }
      this.sql(
        `INSERT INTO id_supersedes(older_id, newer_id, note, created_at)
         VALUES(?, ?, ?, ?)
         ON CONFLICT(older_id, newer_id) DO UPDATE SET note = excluded.note`,
        olderId, newerId, checked.value, now,
      );
      const row = this.sql(
        "SELECT note, created_at FROM id_supersedes WHERE older_id=? AND newer_id=?",
        olderId, newerId,
      )[0];
      return { ok: true, olderId, newerId, note: row.note, createdAt: row.created_at };
    });
  }
  describeLinks(root) {
    const peers = this.list(root);
    if (!peers.length) return [];
    const allowed = new Set([root, ...peers]);
    const allowedList = [...allowed];
    const where = allowedList.map(() => "?").join(",");
    const metaByPeer = new Map(
      this.sql(
        "SELECT peer, relation, note, created_at, updated_at FROM id_link_meta WHERE owner=?",
        root,
      ).map(r => [r.peer, r]),
    );
    // Enforce 2-hop privacy: only expose edges where BOTH endpoints are in {root, ...peers}.
    const edgeRows = this.sql(
      `SELECT older_id, newer_id FROM id_supersedes
       WHERE older_id IN (${where}) AND newer_id IN (${where})
       ORDER BY older_id, newer_id`,
      ...allowedList, ...allowedList,
    );
    const supersedesMap = new Map();
    const supersededByMap = new Map();
    for (const edge of edgeRows) {
      if (!allowed.has(edge.older_id) || !allowed.has(edge.newer_id)) continue;
      if (!supersedesMap.has(edge.newer_id)) supersedesMap.set(edge.newer_id, []);
      supersedesMap.get(edge.newer_id).push(edge.older_id);
      if (!supersededByMap.has(edge.older_id)) supersededByMap.set(edge.older_id, []);
      supersededByMap.get(edge.older_id).push(edge.newer_id);
    }
    const peerWhere = peers.map(() => "?").join(",");
    const hasProfiles = this.sql(
      "SELECT 1 FROM sqlite_master WHERE type='table' AND name='display_profiles'",
    ).length > 0;
    const hasCards = this.sql(
      "SELECT 1 FROM sqlite_master WHERE type='table' AND name='profile_cards'",
    ).length > 0;
    const profiles = hasProfiles
      ? new Map(this.sql(`SELECT id, alias, hue FROM display_profiles WHERE id IN (${peerWhere})`, ...peers).map(r => [r.id, r]))
      : new Map();
    const cards = hasCards
      ? new Map(this.sql(`SELECT id, avatar FROM profile_cards WHERE id IN (${peerWhere})`, ...peers).map(r => [r.id, r]))
      : new Map();
    return peers.map(peer => {
      const meta = metaByPeer.get(peer);
      const profile = profiles.get(peer);
      const card = cards.get(peer);
      const alias = profile?.alias || "";
      const hue = profile?.hue ?? null;
      const avatar = card?.avatar || "";
      return {
        peer,
        relation: meta?.relation ?? "same_person",
        note: meta?.note ?? "",
        createdAt: meta?.created_at ?? null,
        updatedAt: meta?.updated_at ?? null,
        supersedes: supersedesMap.get(peer) ?? [],
        supersededBy: supersededByMap.get(peer) ?? [],
        ...(alias ? { alias } : {}),
        ...(avatar ? { avatar } : {}),
        ...(hue !== null && hue !== undefined ? { hue } : {}),
      };
    });
  }
  unlink(root,peer) {
    return this.unlinkWithSessions(root,peer).ok;
  }
  unlinkWithSessions(root,peer) {
    return this.atomic(()=>{
      if (!this.list(root).includes(peer)) return {ok:false,revoked:[]};
      this.sql("DELETE FROM id_links WHERE (owner=? AND peer=?) OR (owner=? AND peer=?)",root,peer,peer,root);
      this.sql("DELETE FROM id_link_meta WHERE (owner=? AND peer=?) OR (owner=? AND peer=?)",root,peer,peer,root);
      this.sql("DELETE FROM id_supersedes WHERE (older_id=? AND newer_id=?) OR (older_id=? AND newer_id=?)",root,peer,peer,root);
      // Clean up orphaned peer-to-peer edges touching peer when endpoints are no longer directly linked.
      // Tradeoff: without a creator column on id_supersedes, this may also prune an unlinked edge created via a third shared hub.
      this.sql(
        `DELETE FROM id_supersedes
         WHERE (older_id=? OR newer_id=?)
           AND NOT EXISTS (
             SELECT 1 FROM id_links l
             WHERE l.owner=id_supersedes.older_id AND l.peer=id_supersedes.newer_id
           )`,
        peer, peer,
      );
      // Drop switched sessions on all devices, so stale tabs cannot write
      // under a different ID after a disconnect.
      const revoked=this.sql(`SELECT s.hash, a.chosen AS actor FROM web_sessions s
        JOIN active_ids a ON a.hash=s.hash
        WHERE (s.publisher=? AND a.chosen=?) OR (s.publisher=? AND a.chosen=?)`,root,peer,peer,root);
      this.sql(`DELETE FROM web_sessions WHERE hash IN (
        SELECT s.hash FROM web_sessions s JOIN active_ids a ON a.hash=s.hash
        WHERE (s.publisher=? AND a.chosen=?) OR (s.publisher=? AND a.chosen=?))`,root,peer,peer,root);
      this.cleanup();
      return {ok:true,revoked};
    });
  }
  cleanup() {
    this.sql("DELETE FROM active_ids WHERE hash NOT IN (SELECT hash FROM web_sessions)");
  }
  google(subject,makeID) {
    this.sql("INSERT OR IGNORE INTO google_signins VALUES(?,?)",subject,makeID());
    return this.sql("SELECT publisher FROM google_signins WHERE subject=?",subject)[0].publisher;
  }
}
