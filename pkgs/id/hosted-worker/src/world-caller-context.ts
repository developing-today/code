// Signed Worker-to-world-service identity building block (#21827).
// Not wired to any route: callers MUST authenticate and check the active
// central binding/account before minting. No request input belongs here.
import type { FrontDoorCaller } from "./front-door-auth.ts";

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
  throw new Error("world caller context issuance unavailable");
}
