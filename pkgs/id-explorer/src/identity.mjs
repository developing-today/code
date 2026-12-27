import {
  generateRegistrationOptions, verifyRegistrationResponse,
  generateAuthenticationOptions, verifyAuthenticationResponse,
} from "@simplewebauthn/server";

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

export class PublisherAccounts {
  constructor(storage) {
    this.sql = (query,...params)=>storage.sql.exec(query,...params).toArray();
    this.sql("CREATE TABLE IF NOT EXISTS login_nonce (ticket TEXT PRIMARY KEY, challenge TEXT, flow TEXT, expires INTEGER)");
    this.sql("CREATE TABLE IF NOT EXISTS passkeys (credential TEXT PRIMARY KEY, publisher TEXT UNIQUE, pub BLOB, counter INTEGER)");
    this.sql("CREATE TABLE IF NOT EXISTS web_sessions (hash TEXT PRIMARY KEY, publisher TEXT, expires INTEGER)");
    for (const table of ["login_nonce","web_sessions"]) {
      this.sql("CREATE INDEX IF NOT EXISTS "+table+"_expiry ON "+table+"(expires)");
    }
  }
  async session(request) {
    const token = request.headers.get("cookie")?.match(/(?:^|;\s*)__Host-launchpad=([a-f0-9]{64})(?:;|$)/)?.[1];
    return token ? digest(token) : "";
  }
  async actor(request) {
    const hash = await this.session(request);
    if (!hash) return guest;
    const row = this.sql("SELECT publisher FROM web_sessions WHERE hash=? AND expires>?",hash,Date.now())[0];
    return row ? {id:row.publisher,admin:false,guest:false} : guest;
  }
  async handle(request) {
    const {origin,hostname:rpID} = new URL(request.url);
    if (request.method !== "POST" || request.headers.get("origin") !== origin ||
        request.headers.get("content-type")?.split(";")[0] !== "application/json") return reply({error:"Same-origin POST required"},403);
    const size = Number(request.headers.get("content-length"));
    if (!(size > 0 && size <= 32768)) return reply({error:"Invalid sign-in request size"},413);
    try {
      const {op,ticket,response} = await request.json();
      const now = Date.now();
      this.sql("DELETE FROM login_nonce WHERE expires<=?",now);
      this.sql("DELETE FROM web_sessions WHERE expires<=?",now);
      if (op === "logout") {
        this.sql("DELETE FROM web_sessions WHERE hash=?",await this.session(request));
        return reply({ok:true},200,{"set-cookie":cookie("",0)});
      }
      if (["register","login","key"].includes(op)) {
        if (this.sql("SELECT count(*) AS n FROM login_nonce")[0].n >= 512)
          return reply({error:"Sign-in is busy. Try again in a few minutes."},429);
        let options;
        if (op === "register") options = await generateRegistrationOptions({
          rpName:"ID Launchpad",rpID,userName:"Publisher "+random().slice(0,10),
          authenticatorSelection:{residentKey:"required",userVerification:"required"},
          attestationType:"none",
        });
        if (op === "login") options = await generateAuthenticationOptions({rpID,userVerification:"required"});
        if (op === "key") options = {challenge:"ID Launchpad sign-in\n"+origin+"\n"+random()};
        const ticket = random();
        this.sql("INSERT INTO login_nonce VALUES(?,?,?,?)",ticket,options.challenge,op,now+180000);
        return reply({ticket,options});
      }
      if (op !== "finish" || typeof ticket !== "string" || typeof response?.id !== "string")
        return reply({error:"Invalid sign-in request"},400);
      const pending = this.sql("DELETE FROM login_nonce WHERE ticket=? AND expires>? RETURNING *",ticket,now)[0];
      if (!pending) return reply({error:"Please restart sign-in."},401);
      const expected = {response,expectedOrigin:origin,expectedRPID:rpID,
        expectedChallenge:pending.challenge,requireUserVerification:true};
      let publisher;
      if (pending.flow === "register") {
        const result = await verifyRegistrationResponse(expected);
        if (!result.verified) throw new Error();
        const c = result.registrationInfo.credential;
        publisher = "u-"+random();
        this.sql("INSERT INTO passkeys VALUES(?,?,?,?)",c.id,publisher,c.publicKey.slice().buffer,c.counter);
      } else if (pending.flow === "login") {
        const row = this.sql("SELECT * FROM passkeys WHERE credential=?",response.id)[0];
        if (!row) throw new Error();
        const result = await verifyAuthenticationResponse({...expected,credential:{
          id:row.credential,publicKey:new Uint8Array(row.pub),counter:row.counter,
        }});
        if (!result.verified) throw new Error();
        const updated = this.sql("UPDATE passkeys SET counter=? WHERE credential=? AND counter=? RETURNING publisher",
          result.authenticationInfo.newCounter,row.credential,row.counter);
        publisher = updated[0].publisher;
      } else if (pending.flow === "key") {
        if (!/^[a-f0-9]{64}$/.test(response.id) || typeof response.signature !== "string" ||
            !/^[a-f0-9]{128}$/.test(response.signature)) throw new Error();
        const key = await crypto.subtle.importKey("raw",unhex(response.id),"Ed25519",false,["verify"]);
        if (!await crypto.subtle.verify("Ed25519",key,unhex(response.signature),bytes(pending.challenge))) throw new Error();
        publisher = "u-"+response.id;
      }
      if (!publisher || publisher === guest.id) throw new Error();
      const token = random();
      const hash = await digest(token);
      const previous = await this.session(request);
      this.sql("DELETE FROM web_sessions WHERE hash=?",previous);
      this.sql("INSERT INTO web_sessions VALUES(?,?,?)",hash,publisher,Date.now()+lifetime*1000);
      return reply({id:publisher},200,{"set-cookie":cookie(token,lifetime)});
    } catch {
      return reply({error:"Sign-in could not be verified. Start again with your passkey or ID."},401);
    }
  }
}
