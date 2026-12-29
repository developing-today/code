// Sign in with Google for the web origin, including Android browser tabs.
// https://developers.google.com/identity/gsi/web/guides/verify-google-id-token
// The only identity returned to the account layer is Google's immutable sub.
const keyUrl = "https://www.googleapis.com/oauth2/v3/certs";
const rsa = {name:"RSASSA-PKCS1-v1_5",hash:"SHA-256"};
const decoder = new TextDecoder("utf-8",{fatal:true});
let cached;

export function validClientId(id) {
  return typeof id === "string" && id.length <= 256 &&
    /^[0-9]+(?:-[a-zA-Z0-9_-]+)?\.apps\.googleusercontent\.com$/.test(id);
}

export function androidPresenters(value) {
  const ids = typeof value === "string" ? value.split(",").map(x=>x.trim()) : [];
  return ids.length <= 2 && ids.every(validClientId) ? ids : [];
}

// Public errors identify the recovery step without returning provider data.
const messages = {
  google_invalid:"We couldn’t verify Google’s response. Start a new sign-in.",
  google_keys:"Launchpad couldn’t load Google’s verification keys. Try again in a minute or use another sign-in method.",
  google_client:"This Google sign-in was issued for another app. Reopen Launchpad and try again.",
  google_nonce:"This Google response belongs to a different sign-in attempt. Start again in this tab.",
  google_time:"This Google response is outside its valid time. Start a new sign-in.",
};

export class GoogleSignInError extends Error {
  constructor(code = "google_invalid") {
    super(messages[code]);
    this.code = code;
    this.status = code === "google_keys" ? 503 : 401;
  }
}

function requireValid(value,code) {
  if (!value) throw new GoogleSignInError(code);
}

function decode(part) {
  requireValid(/^[A-Za-z0-9_-]+$/.test(part));
  const raw = atob(part.replace(/-/g,"+").replace(/_/g,"/"));
  return Uint8Array.from(raw,c=>c.charCodeAt(0));
}

async function signingKey(kid) {
  // Only cache plain key data. Worker requests cannot share an in-flight fetch.
  // Bound early refreshes on an unfamiliar kid, including during key rotation.
  const now = Date.now();
  let keys = cached?.expires > now ? cached.keys : null;
  if (!keys || (now >= cached.refresh && !keys.some(k=>k.kid === kid))) {
    // The deployed 2026-10-01 Worker rejects redirect:"error" at request
    // construction. Never follow redirects or consume a 3xx body as a key set.
    let response;
    try {
      response = await fetch(keyUrl,{redirect:"manual",signal:AbortSignal.timeout(8000)});
      requireValid(response.status === 200 && !response.redirected);
      keys = (await response.json()).keys;
      requireValid(Array.isArray(keys) && keys.length > 0 && keys.length <= 64 &&
        keys.every(k=>typeof k?.kid === "string"));
    } catch {
      throw new GoogleSignInError("google_keys");
    }
    const control = response.headers.get("cache-control") || "";
    const age = Math.max(0,Number(response.headers.get("age")));
    const max = Number(control.match(/(?:^|,)\s*max-age=(\d+)/i)?.[1] || 0);
    const ttl = Math.min(86400,max-age);
    cached = ttl > 0 && !/\b(?:no-store|no-cache)\b/i.test(control)
      ? {keys,expires:now+ttl*1000,refresh:now+60000} : null;
  }
  const matches = keys.filter(k=>k.kid === kid && k.kty === "RSA" && k.alg === "RS256" && k.use === "sig");
  requireValid(matches.length === 1);
  try {
    return await crypto.subtle.importKey("jwk",matches[0],rsa,false,["verify"]);
  } catch {
    throw new GoogleSignInError("google_keys");
  }
}

export async function verifyGoogleClaims(credential,clientId,nonce,androidClientId) {
  requireValid(validClientId(clientId) && typeof credential === "string" && credential.length <= 16384);
  requireValid(typeof nonce === "string" && /^[A-Za-z0-9_-]{16,256}$/.test(nonce));
  const parts = credential.split(".");
  requireValid(parts.length === 3);
  const [header,payload,signature] = parts;
  const {alg,kid,crit} = JSON.parse(decoder.decode(decode(header)));
  requireValid(alg === "RS256" && typeof kid === "string" && /^[A-Za-z0-9_-]{1,128}$/.test(kid) && crit === undefined);
  const bytes = decode(signature);
  const key = await signingKey(kid);
  requireValid(await crypto.subtle.verify(rsa,key,bytes,new TextEncoder().encode(header+"."+payload)));
  const c = JSON.parse(decoder.decode(decode(payload)));
  const now = Math.floor(Date.now()/1000);
  requireValid(c.iss === "https://accounts.google.com" || c.iss === "accounts.google.com");
  // OIDC allows the audience to be a list. Only this web client is trusted.
  const aud = Array.isArray(c.aud) ? c.aud : [c.aud];
  // Server configuration may list the two exact registered presenters.
  // Never derive an authorized party from a project prefix or app input.
  const allowed = androidPresenters(androidClientId);
  const presenter = c.azp === undefined || c.azp === clientId ||
    allowed.includes(c.azp);
  requireValid(aud.length === 1 && aud[0] === clientId && presenter,"google_client");
  requireValid(c.nonce === nonce,"google_nonce");
  requireValid(typeof c.sub === "string" && /^[!-~]{1,255}$/.test(c.sub));
  requireValid(Number.isSafeInteger(c.exp) && Number.isSafeInteger(c.iat) &&
    c.iat > 0 && c.iat <= now+60 && c.exp > now && c.exp > c.iat,"google_time");
  requireValid(c.nbf === undefined || (Number.isSafeInteger(c.nbf) && c.nbf <= now),"google_time");
  const email = c.email_verified === true && typeof c.email === "string" && c.email.length <= 320
    ? c.email.trim().toLowerCase() : null;
  return { sub: c.sub, email };
}

export async function verifyGoogle(credential,clientId,nonce,androidClientId) {
  return (await verifyGoogleClaims(credential,clientId,nonce,androidClientId)).sub;
}
