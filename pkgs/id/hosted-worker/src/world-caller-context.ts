// Signed Worker-to-world-service identity building block (#21827).
// Not wired to any route: callers MUST authenticate and check the active
// central binding/account before minting. No request input belongs here.
import type { FrontDoorCaller } from "./front-door-auth.ts";
import { parseBindingId, parseJurisdiction } from "./routing.ts";
import { bytesToBase64Url } from "../../../hosted-primitives/src/encoding.ts";

/** Internal header the hosted Rust world-session service verifies. */
export const WORLD_CALLER_CONTEXT_HEADER = "x-id-world-caller-context";

export interface WorldCallerContextConfig {
  /** Random operator-provisioned shared secret, never a caller credential. */
  secret: Uint8Array;
  issuer: string;
  audience: string;
}

/** Mint a 30-second compact JWS. Does not authorize a world capability. */
export async function mintWorldCallerContext(
  caller: FrontDoorCaller,
  config: WorldCallerContextConfig,
  nowSeconds: number,
): Promise<string> {
  if (!(config.secret instanceof Uint8Array) || config.secret.byteLength < 32) {
    throw new Error("world caller context requires a dedicated secret of at least 32 bytes");
  }
  if (
    typeof config.issuer !== "string" ||
    config.issuer.trim() === "" ||
    typeof config.audience !== "string" ||
    config.audience.trim() === ""
  ) {
    throw new Error("world caller context requires issuer and audience");
  }
  if (!Number.isSafeInteger(nowSeconds) || nowSeconds < 0 || !Number.isSafeInteger(nowSeconds + 30)) {
    throw new Error("world caller context requires a safe nonnegative integer clock");
  }
  const bindingId = parseBindingId(caller.bindingId);
  const jurisdiction = parseJurisdiction(caller.jurisdiction);
  const encoder = new TextEncoder();
  const encode = (value: unknown) => bytesToBase64Url(encoder.encode(JSON.stringify(value)));
  const header = encode({ alg: "HS256", typ: "id-world-caller+jwt" });
  const payload = encode({
    iss: config.issuer,
    aud: config.audience,
    sub: bindingId,
    jurisdiction,
    iat: nowSeconds,
    exp: nowSeconds + 30,
  });
  // Copy key material before the first await; caller mutation cannot change
  // which key signs these claims. Never export or attach the secret.
  const key = await crypto.subtle.importKey(
    "raw",
    new Uint8Array(config.secret),
    { name: "HMAC", hash: "SHA-256" },
    false,
    ["sign"],
  );
  const signingInput = `${header}.${payload}`;
  const signature = await crypto.subtle.sign("HMAC", key, encoder.encode(signingInput));
  return `${signingInput}.${bytesToBase64Url(new Uint8Array(signature))}`;
}
