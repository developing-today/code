import { NamespaceAuthority } from "./namespace-registry.mjs";
import { LinkedIDs, LINK_RELATIONS, inverseLinkRelation, normalizeLinkNote, validPersonID } from "./linked-ids.mjs";
import { androidPresenters, GoogleSignInError, validClientId, verifyGoogleClaims } from "./google.mjs";
import { BoundedBodyError, readBoundedJson } from "./bounded-body.mjs";
import {
  generateRegistrationOptions, verifyRegistrationResponse,
  generateAuthenticationOptions, verifyAuthenticationResponse,
} from "@simplewebauthn/server";

export const SUPER_ADMIN_OWNER_EMAIL = "drewrypope@gmail.com";
const name = "__Host-launchpad";
const lifetime = 7 * 86400;
const hex = bytes => Array.from(new Uint8Array(bytes), b=>b.toString(16).padStart(2,"0")).join("");
const random = () => hex(crypto.getRandomValues(new Uint8Array(32)));
const bytes = s=>new TextEncoder().encode(s);
const digest = async s=>hex(await crypto.subtle.digest("SHA-256",bytes(s)));
const unhex = s=>Uint8Array.from(s.match(/../g), x=>parseInt(x,16));
const cookie = (value,age)=>name+"="+value+"; Path=/; Secure; HttpOnly; SameSite=Strict; Max-Age="+age;
const headers = {"cache-control":"no-store","x-content-type-options":"nosniff"};
const reply = (data,status=200,extra={})=>Response.json(data,{status,headers:{...headers,...extra}});
const guest = {id:"u-"+"0".repeat(64),admin:false,guest:true};
const LINK_RELATION_SET = new Set(LINK_RELATIONS);
const SAME_MACHINE_TTL = 120000;
const FRESH_SESSION_MS = 600_000;
const UNSAFE_LABEL_RE = /[\p{Cc}\p{Cs}\p{Bidi_Control}\u200B\u2060\uFEFF\u2028\u2029]/u;
const validPort = p => Number.isInteger(p) && p >= 1024 && p <= 65535;
function normalizeSourceLabel(value) {
  if (typeof value !== "string") return { ok: false, error: "Source label must be text." };
  const clean = value.normalize("NFC").trim();
  if (clean.length > 60) return { ok: false, error: "Keep the source label to 60 characters or fewer." };
  if (UNSAFE_LABEL_RE.test(clean)) return { ok: false, error: "Remove control characters from the source label." };
  return { ok: true, value: clean };
}
async function matchBadge(ticket) {
  const h = await digest("id-link-match:" + ticket);
  return String(parseInt(h.slice(0, 8), 16) % 100).padStart(2, "0");
}

async function verifyDevice(response,challenge) {
  if (typeof response.id !== "string" || !/^[a-f0-9]{64}$/.test(response.id) ||
      typeof response.signature !== "string" || !/^[a-f0-9]{128}$/.test(response.signature)) throw new Error();
  const key = await crypto.subtle.importKey("raw",unhex(response.id),"Ed25519",false,["verify"]);
  if (!await crypto.subtle.verify("Ed25519",key,unhex(response.signature),bytes(challenge))) throw new Error();
}

export class PublisherAccounts {
  constructor(storage,googleClientId,androidClientId,onRevoke=null) {
    this.androidClientId = androidClientId; // Validated against the signed azp in verifyGoogle.
    this.clientId = validClientId(googleClientId) ? googleClientId : null;
    this.onRevoke = typeof onRevoke === "function" ? onRevoke : null;
    this.links = new LinkedIDs(storage);
    this.namespaces = new NamespaceAuthority(storage);
    this.sql = (query,...params)=>storage.sql.exec(query,...params).toArray();
    this.sql("CREATE TABLE IF NOT EXISTS login_nonce (ticket TEXT PRIMARY KEY, challenge TEXT, flow TEXT, expires INTEGER)");
    this.sql("CREATE TABLE IF NOT EXISTS passkeys (credential TEXT PRIMARY KEY, publisher TEXT UNIQUE, pub BLOB, counter INTEGER)");
    this.sql("CREATE TABLE IF NOT EXISTS web_sessions (hash TEXT PRIMARY KEY, publisher TEXT, expires INTEGER)");
    this.sql("CREATE TABLE IF NOT EXISTS android_grants (ticket TEXT PRIMARY KEY, code TEXT, expires INTEGER, owner TEXT, session TEXT)");
    this.sql(`CREATE TABLE IF NOT EXISTS android_id_links (
      ticket TEXT PRIMARY KEY, code TEXT, expires INTEGER, app_hash TEXT, app_id TEXT,
      device TEXT, browser_hash TEXT, browser_id TEXT, challenge TEXT)`);
    const linkCols = new Set(this.sql("PRAGMA table_info(android_id_links)").map(r => r.name));
    const additiveCols = [
      ["mode", "TEXT NOT NULL DEFAULT 'code'"],
      ["source_label", "TEXT NOT NULL DEFAULT ''"],
      ["callback_port", "INTEGER"],
      ["state", "TEXT NOT NULL DEFAULT 'pending'"],
      ["approved_at", "INTEGER"],
      ["relation", "TEXT"],
      ["note", "TEXT"],
    ];
    for (const [col, def] of additiveCols) {
      if (!linkCols.has(col)) {
        this.sql(`ALTER TABLE android_id_links ADD COLUMN ${col} ${def}`);
      }
    }
    this.sql("CREATE TABLE IF NOT EXISTS auth_buckets (bucket TEXT PRIMARY KEY, count INTEGER NOT NULL, expires INTEGER NOT NULL)");
    this.sql("CREATE TABLE IF NOT EXISTS google_emails (publisher TEXT PRIMARY KEY, email TEXT NOT NULL, verified INTEGER NOT NULL DEFAULT 1, updated_at INTEGER NOT NULL)");
    for (const table of ["login_nonce","web_sessions","android_grants","android_id_links","auth_buckets"]) {
      this.sql("CREATE INDEX IF NOT EXISTS "+table+"_expiry ON "+table+"(expires)");
    }
  }
  isSuperRootAdmin(publisher, extraEmails = "") {
    if (!validPersonID(publisher) || publisher === guest.id) return false;
    const allowed = new Set([SUPER_ADMIN_OWNER_EMAIL.toLowerCase()]);
    if (typeof extraEmails === "string" && extraEmails.trim()) {
      for (const e of extraEmails.split(",")) {
        const clean = e.trim().toLowerCase();
        if (clean) allowed.add(clean);
      }
    }
    const candidates = new Set([publisher]);
    try {
      const peers = this.links.list(publisher);
      const callerMetas = new Map(
        this.sql("SELECT peer, relation FROM id_link_meta WHERE owner=?", publisher)
          .map(r => [r.peer, r.relation])
      );
      for (const peer of peers) {
        if (!validPersonID(peer)) continue;
        const callerRel = callerMetas.get(peer) ?? "same_person";
        const peerRel = this.sql(
          "SELECT relation FROM id_link_meta WHERE owner=? AND peer=?",
          peer, publisher,
        )[0]?.relation ?? "same_person";
        if (callerRel === "same_person" && peerRel === "same_person") candidates.add(peer);
      }
    } catch {}
    for (const id of candidates) {
      const row = this.sql("SELECT email, verified FROM google_emails WHERE publisher=?", id)[0];
      if (row && row.verified === 1 && allowed.has(String(row.email).trim().toLowerCase())) {
        return true;
      }
    }
    return false;
  }
  profileSummary(id) {
    let alias = "", avatar = "";
    if (this.sql("SELECT 1 FROM sqlite_master WHERE type='table' AND name='display_profiles'").length) {
      alias = this.sql("SELECT alias FROM display_profiles WHERE id=?", id)[0]?.alias || "";
    }
    if (this.sql("SELECT 1 FROM sqlite_master WHERE type='table' AND name='profile_cards'").length) {
      avatar = this.sql("SELECT avatar FROM profile_cards WHERE id=?", id)[0]?.avatar || "";
    }
    return { alias, avatar };
  }
  isSessionFresh(sessionHash, owner, now = Date.now()) {
    const row = this.sql("SELECT expires FROM web_sessions WHERE hash=? AND publisher=? AND expires>?", sessionHash, owner, now)[0];
    if (!row) return false;
    return row.expires - lifetime * 1000 >= now - FRESH_SESSION_MS;
  }
  capSessions(publisher, max = 16) {
    const rows = this.sql("SELECT hash FROM web_sessions WHERE publisher=? ORDER BY expires DESC", publisher);
    for (const stale of rows.slice(max - 1)) {
      this.sql("DELETE FROM web_sessions WHERE hash=?", stale.hash);
    }
  }
  async session(request) {
    const token = request.headers.get("cookie")?.match(/(?:^|;\s*)__Host-launchpad=([a-f0-9]{64})(?:;|$)/)?.[1];
    return token ? digest(token) : "";
  }
  async #liveSession(hash) {
    if (!hash) return null;
    const load = () => this.sql(`SELECT s.publisher AS root, coalesce(l.peer,s.publisher) AS id, s.expires,
      EXISTS(SELECT 1 FROM primary_namespaces WHERE actor=s.publisher) AS has_root,
      l.peer IS NULL OR EXISTS(SELECT 1 FROM primary_namespaces WHERE actor=l.peer) AS has_peer
      FROM web_sessions s LEFT JOIN active_ids a ON a.hash=s.hash
      LEFT JOIN id_links l ON l.owner=s.publisher AND l.peer=a.chosen
      WHERE s.hash=? AND s.expires>?`,hash,Date.now())[0];
    const row = load();
    if (!row || (row.has_root && row.has_peer)) return row;
    // Pre-registry sessions may still be active, including switched IDs.
    // Enroll only the authenticated principals, without publishing either.
    if (!row.has_root) await this.namespaces.primary(row.root);
    if (!row.has_peer) await this.namespaces.primary(row.id);
    const current = load();
    return current?.root === row.root && current.id === row.id ? current : null;
  }
  async actor(request) {
    const row = await this.#liveSession(await this.session(request));
    return row ? {id:row.id,root:row.root,switched:row.id!==row.root,admin:false,guest:false} : guest;
  }
  async sessionInfo(request) {
    const hash = await this.session(request);
    const row = await this.#liveSession(hash);
    return row ? {id:row.id,root:row.root,sessionHash:hash,expires:row.expires} : null;
  }
  async handle(request, admit = null, bucket = "", loginAllowed = null) {
    const {origin,hostname:rpID} = new URL(request.url);
    if (request.method !== "POST" || request.headers.get("origin") !== origin ||
        request.headers.get("content-type")?.split(";")[0] !== "application/json") return reply({error:"Same-origin POST required"},403);
    let body;
    try {
      body = await readBoundedJson(request, 32768);
    } catch (err) {
      if (err instanceof BoundedBodyError && err.status === 413) {
        return reply({error:"Invalid sign-in request size"},413);
      }
      return reply({error:"Sign-in could not be verified. Please start again."},401);
    }
    if (!body || typeof body !== "object" || Array.isArray(body)) {
      return reply({error:"Invalid sign-in request"},400);
    }
    try {
      const {op,ticket,response,step,owner,peer,approval} = body;
      // Optional private-host guard. The host binds the network source.
      // Recheck after asynchronous verification before issuing either session.
      const allowed = (id = null) => loginAllowed === null || loginAllowed(id) === true;
      const denied = () => reply({error:"Sign-in is unavailable."},403);
      if (["register","login","key","google","finish","android-start","android-finish"].includes(op) && !allowed())
        return denied();
      const session = await this.session(request);
      const now = Date.now();
      this.sql("DELETE FROM login_nonce WHERE expires<=?",now);
      this.sql("DELETE FROM web_sessions WHERE expires<=?",now);
      this.sql("DELETE FROM android_grants WHERE expires<=?",now);
      this.sql("DELETE FROM android_id_links WHERE expires<=?",now);
      this.sql("DELETE FROM auth_buckets WHERE expires<=?",now);
      this.links.cleanup();
      const consumeBucket = () => {
        if (typeof admit === "function" && !admit(24)) return false;
        if (!bucket) return true;
        const row = this.sql("SELECT count FROM auth_buckets WHERE bucket=?", bucket)[0];
        const next = (row?.count ?? 0) + 1;
        if (next > 8) return false;
        this.sql(
          "INSERT INTO auth_buckets(bucket,count,expires) VALUES(?,?,?) ON CONFLICT(bucket) DO UPDATE SET count=excluded.count",
          bucket, next, now + 180000,
        );
        return true;
      };
      const who = this.links.identity(session);
      // Background device sign-in must never replace an active account.
      if (body.automatic===true && who && (op==="key" || op==="finish"))
        return reply({error:"An ID is already signed in."},409);
      const changed = ()=>reply({error:"Sign in again with your original ID to continue."},409);
      const original = ()=>who && who.root===who.id && who.root===owner;
      const take = (key,kind)=>typeof key==="string" && this.sql(
        "DELETE FROM login_nonce WHERE ticket=? AND expires>? AND flow=? RETURNING challenge",
        key,now,kind+":"+session
      )[0]?.challenge;
      const issue = (kind,value,ttl=180000)=>{
        const key=random();
        this.sql("INSERT INTO login_nonce VALUES(?,?,?,?)",key,value,kind+":"+session,Date.now()+ttl);
        return key;
      };
      if (op==="methods") return reply({google:!!this.clientId});
      // Android obtains a separate session. Only a random request identifier
      // travels in the browser URL. The device keeps a 256-bit verifier in
      // memory. The browser requires a direct login and explicit code entry.
      // Keep a signed-in app usable while changing accounts. Its verifier
      // is valid only in that session and under the ID that began the switch.
      // A guest continues to use the original ticket format for old APKs.
      const grantKey = verifier=>digest(who ? verifier+"\n"+session+"\n"+who.id : verifier);
      if (op==="android-start") {
        if (owner!==who?.id) return changed();
        if (!consumeBucket() || this.sql("SELECT count(*) AS n FROM android_grants")[0].n>=128)
          return reply({code:"pairing_rate_limited",retryAfterSeconds:180,
            error:"Too many active Launchpad requests. Wait a few minutes before trying again."},429,
            {"retry-after":"180"});
        const verifier = random();
        const requestId = await grantKey(verifier);
        const code = String(crypto.getRandomValues(new Uint32Array(1))[0]%1000000).padStart(6,"0");
        this.sql("INSERT INTO android_grants VALUES(?,?,?,NULL,NULL)",requestId,code,now+180000);
        return reply({ticket:requestId,verifier,code});
      }
      if (op==="android-approve") {
        if (!original() || typeof ticket!=="string" || !/^[a-f0-9]{64}$/.test(ticket) ||
            typeof response?.code!=="string" || !/^[0-9]{6}$/.test(response.code)) return changed();
        // A wrong guess burns this request. Replaying approval cannot
        // replace the selected account once the device has been approved.
        const row=this.sql("SELECT code FROM android_grants WHERE ticket=? AND owner IS NULL",ticket)[0];
        if (!row) {
          return reply({code:"pairing_code_expired",
            error:"This code expired. Return to the Launchpad app and request a new one."},401);
        }
        if (row.code!==response.code) {
          this.sql("DELETE FROM android_grants WHERE ticket=? AND owner IS NULL",ticket);
          return reply({code:"pairing_code_wrong",
            error:"That code is incorrect. Return to the Launchpad app and request a new one."},401);
        }
        this.sql("UPDATE android_grants SET owner=?, session=?, code=NULL WHERE ticket=?",owner,session,ticket);
        return reply({approved:true});
      }
      if (op==="android-finish") {
        if (typeof response?.verifier!=="string" || !/^[a-f0-9]{64}$/.test(response.verifier)) return changed();
        const token=random();
        const [key,hash]=await Promise.all([grantKey(response.verifier),digest(token)]);
        if (who && this.links.identity(session)?.id!==who.id) return changed();
        const row=this.sql("SELECT * FROM android_grants WHERE ticket=? AND expires>?",key,Date.now())[0];
        if (!row) return reply({error:"This request expired. Start again in the app."},401);
        if (!row.owner) return reply({pending:true},202);
        this.sql("DELETE FROM android_grants WHERE ticket=?",key);
        const active=this.links.identity(row.session);
        if (active?.root!==row.owner || active.id!==row.owner) return changed();
        await this.namespaces.primary(row.owner);
        const current = this.links.identity(row.session);
        if (current?.root !== row.owner || current.id !== row.owner ||
            (who && this.links.identity(session)?.id !== who.id)) return changed();
        if (!allowed(row.owner)) return denied();
        this.capSessions(row.owner);
        this.sql("INSERT INTO web_sessions VALUES(?,?,?)",hash,row.owner,Date.now()+lifetime*1000);
        return reply({id:row.owner},200,{"set-cookie":cookie(token,lifetime)});
      }
      // Linking never mints a login cookie. Only the request ID crosses
      // the browser intent. The browser reviews both IDs, proves its own
      // again and returns control to the app for a separate device proof.
      if (op==="android-link-start") {
        if (!original() || typeof peer!=="string" || !/^u-[0-9a-f]{64}$/.test(peer) || peer===guest.id)
          return changed();
        if (!consumeBucket() || this.sql("SELECT count(*) AS n FROM android_id_links")[0].n>=128)
          return reply({code:"pairing_rate_limited",retryAfterSeconds:180,
            error:"Too many active Launchpad requests. Wait a few minutes before trying again."},429,
            {"retry-after":"180"});
        const verifier=random(), requestId=await digest(verifier);
        const code=String(crypto.getRandomValues(new Uint32Array(1))[0]%1000000).padStart(6,"0");
        this.sql("INSERT INTO android_id_links(ticket,code,expires,app_hash,app_id,device) VALUES(?,?,?,?,?,?)",
          requestId,code,now+180000,session,owner,peer);
        return reply({ticket:requestId,verifier,code});
      }
      if (op==="android-purpose" || op==="android-link-review" || op==="android-link-approve") {
        if (!original() || typeof ticket!=="string" || !/^[0-9a-f]{64}$/.test(ticket)) return changed();
        const row=this.sql("SELECT * FROM android_id_links WHERE ticket=?",ticket)[0];
        if (op==="android-purpose") return reply({link:!!row, mode:row?.mode ?? null});
        const expired=()=>reply({code:"pairing_code_expired",
          error:"This code expired. Return to the Launchpad app and request a new one."},401);
        if (!row) return expired();
        if (op==="android-link-review") {
          if (row.mode && row.mode!=="code") {
            return reply({code:"pairing_code_expired",
              error:"This link request uses same-machine approval."},409);
          }
          if (!row.code || typeof response?.code!=="string" || !/^[0-9]{6}$/.test(response.code)) return expired();
          if (row.code!==response.code) {
            this.sql("DELETE FROM android_id_links WHERE ticket=?",ticket);
            return reply({code:"pairing_code_wrong",
              error:"That code is incorrect. Return to the Launchpad app and request a new one."},401);
          }
          // If the app is already signed in with a browser ID, that
          // same account must prove itself in the external browser.
          if (owner===row.device || (row.app_id!==row.device && row.app_id!==owner))
            return reply({error:"Use the other account you want to link. Check the active ID on Android."},409);
          this.sql("UPDATE android_id_links SET code=NULL, browser_hash=?, browser_id=? WHERE ticket=?",
            session,owner,ticket);
          return reply({device:row.device});
        }
        if (row.mode && row.mode!=="code") {
          return reply({error:"This link request uses same-machine approval."},409);
        }
        if (row.browser_hash!==session || row.browser_id!==owner || row.challenge ||
            take(approval,"verified")!==owner) return changed();
        const challenge="Link this ID for mutual access with "+owner+"\n"+origin+"\n"+random();
        this.sql("UPDATE android_id_links SET challenge=? WHERE ticket=?",challenge,ticket);
        return reply({approved:true});
      }
      if (op==="link-request-same-machine") {
        if (!original()) return changed();
        const device = peer === undefined ? owner : peer;
        if (!validPersonID(device)) return changed();
        let sourceLabel = "";
        if (body.sourceLabel !== undefined) {
          const checked = normalizeSourceLabel(body.sourceLabel);
          if (!checked.ok) return reply({ error: checked.error }, 400);
          sourceLabel = checked.value;
        }
        let callbackPort = null;
        if (body.callbackPort !== undefined && body.callbackPort !== null) {
          if (!validPort(body.callbackPort)) {
            return reply({ error: "Callback port must be an integer between 1024 and 65535." }, 400);
          }
          callbackPort = body.callbackPort;
        }
        if (!consumeBucket() || this.sql("SELECT count(*) AS n FROM android_id_links")[0].n>=128)
          return reply({code:"pairing_rate_limited",retryAfterSeconds:180,
            error:"Too many active Launchpad requests. Wait a few minutes before trying again."},429,
            {"retry-after":"180"});
        const verifier = random(), requestId = await digest(verifier);
        const expiresAt = now + SAME_MACHINE_TTL;
        this.sql(
          `INSERT INTO android_id_links(ticket,code,expires,app_hash,app_id,device,mode,source_label,callback_port,state)
           VALUES(?,NULL,?,?,?,?,'same_machine',?,?,'pending')`,
          requestId, expiresAt, session, owner, device, sourceLabel, callbackPort,
        );
        return reply({ ok: true, ticket: requestId, verifier, expiresAt, mode: "same_machine" });
      }
      if (op==="link-pending-preview") {
        if (!who || who.id !== who.root) return changed();
        if (typeof ticket !== "string" || !/^[0-9a-f]{64}$/.test(ticket)) {
          return reply({ error: "Invalid link request." }, 400);
        }
        const row = this.sql(
          `SELECT * FROM android_id_links
           WHERE ticket=? AND mode='same_machine' AND state='pending' AND expires>?`,
          ticket, Date.now(),
        )[0];
        if (!row || who.id === row.device || (row.app_id !== row.device && row.app_id !== who.id)) {
          return reply({ code: "link_request_unavailable", error: "This link request expired or cannot be approved by this account." }, 409);
        }
        const previewFlow = "same-approve:" + ticket + ":" + session;
        this.sql("DELETE FROM login_nonce WHERE flow=?", previewFlow);
        if (this.sql("SELECT count(*) AS n FROM login_nonce")[0].n >= 512) {
          return reply({ error: "Approval service is busy. Try again shortly." }, 429);
        }
        const ttl = Math.max(1000, Math.min(row.expires, Date.now() + SAME_MACHINE_TTL) - Date.now());
        const approvalNonce = issue("same-approve:" + ticket, who.id, ttl);
        const [badge] = await Promise.all([matchBadge(ticket)]);
        const src = this.profileSummary(row.device);
        const tgt = this.profileSummary(who.id);
        return reply({
          ok: true,
          sourceId: row.device,
          sourceAlias: src.alias,
          sourceAvatar: src.avatar,
          targetId: who.id,
          targetAlias: tgt.alias,
          sourceLabel: row.source_label || "",
          expiresAt: row.expires,
          approvalNonce,
          matchBadge: badge,
        });
      }
      if (op==="link-approve-same-machine") {
        if (request.headers.get("sec-fetch-site") !== "same-origin") {
          return reply({ error: "Same-origin approval required." }, 403);
        }
        if (body.confirm !== true) {
          return reply({ error: "Explicit confirmation is required." }, 400);
        }
        if (!original()) return changed();
        if (typeof ticket !== "string" || !/^[0-9a-f]{64}$/.test(ticket) || typeof body.approvalNonce !== "string") {
          return reply({ error: "Invalid approval request." }, 400);
        }
        // Validate relation & note before burning any nonces.
        let relation = null;
        if (body.relation !== undefined && body.relation !== null && body.relation !== "") {
          if (typeof body.relation !== "string" || !LINK_RELATION_SET.has(body.relation)) {
            return reply({ error: "Choose a valid link relationship." }, 400);
          }
          relation = body.relation;
        }
        let linkNote = null;
        if (body.note !== undefined && body.note !== null) {
          const checked = normalizeLinkNote(body.note);
          if (!checked.ok) return reply({ error: checked.error }, 400);
          linkNote = checked.value;
        }
        const checkNow = Date.now();
        const existing = this.sql(
          `SELECT * FROM android_id_links
           WHERE ticket=? AND mode='same_machine' AND state='pending' AND expires>?
             AND device<>? AND (app_id=device OR app_id=?)`,
          ticket, checkNow, owner, owner,
        )[0];
        if (!existing) {
          return reply({ code: "link_request_unavailable", error: "This link request expired or was already handled." }, 409);
        }
        const nonceFlow = "same-approve:" + ticket + ":" + session;
        const nonceValid = this.sql(
          "SELECT challenge FROM login_nonce WHERE ticket=? AND expires>? AND flow=?",
          body.approvalNonce, checkNow, nonceFlow,
        )[0]?.challenge === owner;
        if (!nonceValid) {
          return reply({ error: "Approval session expired. Reopen the prompt and try again." }, 409);
        }
        const fresh = this.isSessionFresh(session, owner, checkNow);
        if (!fresh) {
          const verified = typeof approval === "string" && take(approval, "verified") === owner;
          if (!verified) {
            return reply({ code: "step_up_required", error: "Verify your account before approving this link." }, 409);
          }
        }
        if (take(body.approvalNonce, "same-approve:" + ticket) !== owner) {
          return reply({ error: "Approval session expired. Reopen the prompt and try again." }, 409);
        }
        const challenge = "Link this ID for mutual access with " + owner + "\n" + origin + "\n" + random();
        const updated = this.sql(
          `UPDATE android_id_links
           SET browser_hash=?, browser_id=?, challenge=?, state='approved', approved_at=?, relation=?, note=?
           WHERE ticket=? AND mode='same_machine' AND state='pending' AND expires>?
             AND device<>? AND (app_id=device OR app_id=?)
           RETURNING *`,
          session, owner, challenge, checkNow, relation, linkNote,
          ticket, checkNow, owner, owner,
        )[0];
        if (!updated) {
          return reply({ error: "This link request was already handled." }, 409);
        }
        let redirectUrl;
        if (updated.callback_port !== null && updated.callback_port !== undefined && validPort(updated.callback_port)) {
          redirectUrl = "http://127.0.0.1:" + updated.callback_port + "/callback?ticket=" + ticket + "&approved=1";
        }
        return reply({
          ok: true,
          approved: true,
          ticket,
          ...(redirectUrl ? { redirectUrl } : {}),
        });
      }
      if (op==="android-link-poll" || op==="android-link-connect") {
        if (!original() || typeof response?.verifier!=="string" || !/^[0-9a-f]{64}$/.test(response.verifier))
          return changed();
        const key=await digest(response.verifier);
        const row=this.sql("SELECT * FROM android_id_links WHERE ticket=? AND expires>?",key,Date.now())[0];
        if (!row || row.app_hash!==session || row.app_id!==owner)
          return reply({error:"This link request expired. Start again in the app."},401);
        if (!row.challenge) return reply({pending:true},202);
        const direct=(hash,id)=>{
          const active=this.links.identity(hash);
          return active?.root===id && active.id===id;
        };
        if (!direct(session,owner) || !direct(row.browser_hash,row.browser_id)) return changed();
        if (op==="android-link-poll") {
          return reply({
            peer:row.browser_id,
            challenge:row.challenge,
            ...(row.mode==="same_machine"
              ? { mode:"same_machine", state:row.state, ...(row.relation ? { relation:row.relation } : {}) }
              : {}),
          });
        }
        if (peer!==row.browser_id) return changed();
        const hasSignature = typeof response.signature === "string" && response.signature.length > 0;
        if (response?.signature !== undefined && !hasSignature) {
          return reply({ error: "Invalid device signature." }, 400);
        }
        if (hasSignature) {
          if (response.id!==row.device.slice(2)) return changed();
          await verifyDevice(response,row.challenge);
        } else {
          // Session-key completion is allowed ONLY for same_machine self-device requests
          // with a fresh session or step-up proof. Never mints a login cookie.
          if (row.mode !== "same_machine" || row.app_id !== row.device) return changed();
          const checkNow = Date.now();
          if (!this.isSessionFresh(session, owner, checkNow) && take(approval, "verified") !== owner) {
            return reply({ code: "step_up_required", error: "Verify your account before completing this link." }, 409);
          }
        }
        await this.namespaces.primary(row.device);
        // Revalidate after WebCrypto and consume once, even for racing
        // confirmations. Both existing sessions retain their active IDs.
        if (!direct(session,owner) || !direct(row.browser_hash,row.browser_id) ||
            !this.sql("DELETE FROM android_id_links WHERE ticket=? AND expires>? RETURNING ticket",key,Date.now()).length)
          return changed();
        if (!this.links.join(row.device,peer)) return reply({error:"Each ID can link to eight other IDs."},409);
        if (row.mode==="same_machine" && (row.relation || row.note)) {
          const rel = row.relation && LINK_RELATION_SET.has(row.relation) ? row.relation : "same_person";
          const noteText = typeof row.note === "string" ? row.note : "";
          const doneAt = Date.now();
          this.links.setLinkMeta(peer, row.device, { relation: rel, note: noteText }, doneAt);
          this.links.setLinkMeta(row.device, peer, { relation: inverseLinkRelation(rel), note: noteText }, doneAt);
        }
        return reply({id:owner});
      }
      if (op==="ids") {
        if (!who || who.id!==owner) return changed();
        const peers = this.links.list(who.root);
        return reply({
          ...who,
          ok: true,
          active: who.id,
          readOnly: who.id !== who.root,
          peers,
          ids: [who.root, ...peers],
          links: this.links.describeLinks(who.root),
        });
      }
      if (op==="link-meta") {
        if (!original() || typeof peer!=="string") return changed();
        const result = this.links.setLinkMeta(owner, peer, { relation: body.relation, note: body.note ?? "" }, now);
        if (!result.ok) return reply({ error: result.error }, result.status);
        return reply(result);
      }
      if (op==="link-supersede") {
        if (!original()) return changed();
        const result = this.links.setSupersedes(
          owner,
          body.olderId,
          body.newerId,
          { note: body.note ?? "", remove: body.remove === true },
          now,
        );
        if (!result.ok) return reply({ error: result.error }, result.status);
        return reply(result);
      }
      if (op==="switch") {
        if (!who || who.id!==owner || typeof peer!=="string" || !this.links.choose(session,who.root,peer))
          return changed();
        if (this.onRevoke && who.id !== peer) {
          try { this.onRevoke(who.id, [session]); } catch { /* Best-effort stream revocation. */ }
        }
        return reply({id:peer});
      }
      if (op==="unlink") {
        if (!original() || typeof peer!=="string") return changed();
        const result = this.links.unlinkWithSessions(owner,peer);
        if (!result.ok) return changed();
        if (this.onRevoke && result.revoked.length) {
          const byActor = new Map();
          for (const row of result.revoked) {
            if (!byActor.has(row.actor)) byActor.set(row.actor, []);
            byActor.get(row.actor).push(row.hash);
          }
          for (const [actorId, hashes] of byActor) {
            try { this.onRevoke(actorId, hashes); } catch { /* Best-effort stream revocation. */ }
          }
        }
        return reply({id:owner});
      }
      if (op==="connect") {
        if (!original() || typeof peer!=="string" || take(approval,"review")!==peer) return changed();
        if (!this.links.join(owner,peer)) return reply({error:"Each ID can link to eight other IDs."},409);
        return reply({id:owner});
      }
      if (op === "logout") {
        const hash = await this.session(request);
        this.sql("DELETE FROM web_sessions WHERE hash=?",hash);
        if (this.onRevoke && hash && who?.id) {
          try { this.onRevoke(who.id, [hash]); } catch { /* Best-effort stream revocation. */ }
        }
        return reply({ok:true},200,{"set-cookie":cookie("",0)});
      }
      if (["register","login","key","google"].includes(op)) {
        if (op==="google" && !this.clientId) return reply({error:"Google sign-in is unavailable."},403);
        if (step!==undefined && (!original() || !["verify","second"].includes(step) ||
            (step==="verify" && op==="register") ||
            (step==="second" && take(approval,"verified")!==owner))) return changed();
        if (!consumeBucket() || this.sql("SELECT count(*) AS n FROM login_nonce")[0].n >= 512)
          return reply({error:"Sign-in is busy. Try again in a few minutes."},429);
        let options;
        if (op === "register") options = await generateRegistrationOptions({
          rpName:"ID Launchpad",rpID,userName:"Publisher "+random().slice(0,10),
          authenticatorSelection:{residentKey:"required",userVerification:"required"},
          attestationType:"none",
        });
        if (op === "login") options = await generateAuthenticationOptions({rpID,userVerification:"required"});
        if (op==="google") {
          const androidReady = androidPresenters(this.androidClientId).length > 0;
          // Legacy Android HttpURLConnection automatically offers returning
          // accounts and ignores androidReady. Suppress that optional prompt.
          if (!androidReady && /^Dalvik[/]/.test(request.headers.get("user-agent") || ""))
            return reply({error:"Use browser pairing for Google sign-in."},403);
          options = {clientId:this.clientId,nonce:random(),androidReady};
        }
        if (op==="key") {
          const purpose = step==="second" ? "Link this ID for mutual access with "+owner :
            step==="verify" ? "Confirm ID linking for "+owner : "ID Launchpad sign-in";
          options = {challenge:purpose+"\n"+origin+"\n"+random()};
        }
        const ticket = random();
        this.sql("INSERT INTO login_nonce VALUES(?,?,?,?)",ticket,options.challenge ?? options.nonce,step ? JSON.stringify({step,session,owner,op}) : op,now+180000);
        return reply({ticket,options});
      }
      if (op !== "finish" || typeof ticket !== "string" || typeof response?.id !== "string")
        return reply({error:"Invalid sign-in request"},400);
      const pending = this.sql("DELETE FROM login_nonce WHERE ticket=? AND expires>? RETURNING *",ticket,now)[0];
      if (!pending) return reply({error:"Please restart sign-in."},401);
      const context = pending.flow.startsWith("{") ? JSON.parse(pending.flow) : null;
      if (context && (context.session!==session || !who || who.id!==who.root || context.owner!==who.root))
        return changed();
      const flow = context?.op ?? pending.flow;
      const expected = {response,expectedOrigin:origin,expectedRPID:rpID,
        expectedChallenge:pending.challenge,requireUserVerification:true};
      let publisher, verifiedEmail;
      if (flow === "register") {
        const result = await verifyRegistrationResponse(expected);
        if (!result.verified) throw new Error();
        const c = result.registrationInfo.credential;
        publisher = await this.namespaces.register("u-"+random(), actor => {
          return this.sql("INSERT INTO passkeys VALUES(?,?,?,?) RETURNING publisher",
            c.id, actor, c.publicKey.slice().buffer, c.counter)[0].publisher;
        });
      } else if (flow === "login") {
        const row = this.sql("SELECT * FROM passkeys WHERE credential=?",response.id)[0];
        if (!row) throw new Error();
        const result = await verifyAuthenticationResponse({...expected,credential:{
          id:row.credential,publicKey:new Uint8Array(row.pub),counter:row.counter,
        }});
        if (!result.verified) throw new Error();
        const updated = this.sql("UPDATE passkeys SET counter=? WHERE credential=? AND counter=? RETURNING publisher",
          result.authenticationInfo.newCounter,row.credential,row.counter);
        publisher = updated[0].publisher;
      } else if (flow === "google" && this.clientId) {
        let claims;
        try {
          claims = await verifyGoogleClaims(response.id,this.clientId,pending.challenge,this.androidClientId);
        } catch (error) {
          // Malformed JSON/base64 and WebCrypto errors can contain input data.
          const failure = error instanceof GoogleSignInError ? error : new GoogleSignInError();
          return reply({error:failure.message,code:failure.code},failure.status);
        }
        const subject = await digest("google:"+claims.sub);
        publisher = this.sql("SELECT publisher FROM google_signins WHERE subject=?",subject)[0]?.publisher ??
          await this.namespaces.register("u-"+random(), actor => this.links.google(subject, () => actor));
        verifiedEmail = claims.email;
      } else if (flow === "key") {
        await verifyDevice(response,pending.challenge);
        publisher = "u-"+response.id;
      }
      if (!publisher || publisher === guest.id) throw new Error();
      if (!allowed(publisher)) return denied();
      // Authentication succeeded. Materialize exactly one private primary
      // before a session or a link approval can expose this account.
      await this.namespaces.primary(publisher);
      if (!allowed(publisher)) return denied();
      if (verifiedEmail) {
        this.sql(
          "INSERT OR REPLACE INTO google_emails(publisher,email,verified,updated_at) VALUES(?,?,1,?)",
          publisher, verifiedEmail, Date.now(),
        );
      }
      if (context) {
        const active = this.links.identity(session);
        if (!active || active.id!==context.owner || active.root!==context.owner) return changed();
        if (context.step==="verify") {
          if (publisher!==active.root) return reply({error:"Verify the ID you signed in with first."},409);
          return reply({approval:issue("verified",active.root)});
        }
        if (context.step!=="second" || publisher===active.root)
          return reply({error:"Choose a different ID for the second sign-in."},409);
        return reply({peer:publisher,approval:issue("review",publisher)});
      }
      const token = random();
      const hash = await digest(token);
      const previous = await this.session(request);
      if (!allowed(publisher)) return denied();
      this.sql("DELETE FROM web_sessions WHERE hash=?",previous);
      this.capSessions(publisher);
      this.sql("INSERT INTO web_sessions VALUES(?,?,?)",hash,publisher,Date.now()+lifetime*1000);
      return reply({id:publisher},200,{"set-cookie":cookie(token,lifetime)});
    } catch {
      return reply({error:"Sign-in could not be verified. Please start again."},401);
    }
  }
}
