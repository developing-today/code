// A link gives two proven sign-ins direct access to one another. Never
// follow a second hop or transfer ownership of records between namespaces.
export class LinkedIDs {
  constructor(storage) {
    this.sql = (query,...args)=>storage.sql.exec(query,...args).toArray();
    this.atomic = fn=>storage.transactionSync(fn);
    this.sql("CREATE TABLE IF NOT EXISTS id_links (owner TEXT, peer TEXT, PRIMARY KEY (owner,peer))");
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
  unlink(root,peer) {
    return this.unlinkWithSessions(root,peer).ok;
  }
  unlinkWithSessions(root,peer) {
    return this.atomic(()=>{
      if (!this.list(root).includes(peer)) return {ok:false,revoked:[]};
      this.sql("DELETE FROM id_links WHERE (owner=? AND peer=?) OR (owner=? AND peer=?)",root,peer,peer,root);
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
