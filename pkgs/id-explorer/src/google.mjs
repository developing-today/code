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

function requireValid(value) {
  if (!value) throw new Error("Google sign-in could not be verified.");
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
    const response = await fetch(keyUrl,{redirect:"error",signal:AbortSignal.timeout(8000)});
    requireValid(response.ok);
    keys = (await response.json()).keys;
    requireValid(Array.isArray(keys) && keys.length > 0 && keys.length <= 64);
    const control = response.headers.get("cache-control") || "";
    const age = Math.max(0,Number(response.headers.get("age")));
    const max = Number(control.match(/(?:^|,)\s*max-age=(\d+)/i)?.[1] || 0);
    const ttl = Math.min(86400,max-age);
    cached = ttl > 0 && !/\b(?:no-store|no-cache)\b/i.test(control)
      ? {keys,expires:now+ttl*1000,refresh:now+60000} : null;
  }
  const matches = keys.filter(k=>k.kid === kid && k.kty === "RSA" && k.alg === "RS256" && k.use === "sig");
  requireValid(matches.length === 1);
  return crypto.subtle.importKey("jwk",matches[0],rsa,false,["verify"]);
}

export async function verifyGoogle(credential,clientId,nonce) {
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
  requireValid(c.aud === clientId && (c.azp === undefined || c.azp === clientId));
  requireValid(c.nonce === nonce && typeof c.sub === "string" && /^[!-~]{1,255}$/.test(c.sub));
  requireValid(Number.isSafeInteger(c.exp) && Number.isSafeInteger(c.iat) &&
    c.iat > 0 && c.iat <= now+60 && c.exp > now && c.exp > c.iat);
  requireValid(c.nbf === undefined || (Number.isSafeInteger(c.nbf) && c.nbf <= now));
  return c.sub;
}
