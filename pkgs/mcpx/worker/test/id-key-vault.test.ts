import { describe, expect, it, vi } from "vitest";
import {
  ID_KEY_PREFIX,
  ID_SESSION_PREFIX,
  IdKeyVaultError,
  getLaunchpadSessionCookie,
  getOrCreateClientIdentity,
  signLaunchpadChallenge,
  verifyEd25519Signature,
  type IdKeyVaultEnv,
} from "../src/id-key-vault";
import { MemoryKV } from "./memory-kv";

function makeKekB64(byte = 0x42): string {
  const bytes = new Uint8Array(32);
  bytes.fill(byte);
  return btoa(String.fromCharCode(...bytes));
}

describe("id-key-vault (WebCrypto Ed25519 + AES-256-GCM AAD)", () => {
  it("fails closed with 503 when OAUTH_KV or ID_KEY_VAULT_KEK is missing or invalid", async () => {
    const kv = new MemoryKV() as unknown as KVNamespace;
    await expect(getOrCreateClientIdentity("c1", {})).rejects.toMatchObject({
      code: "id_vault_unconfigured",
      status: 503,
    });
    await expect(getOrCreateClientIdentity("c1", { OAUTH_KV: kv, ID_KEY_VAULT_KEK: "not-32-bytes" })).rejects.toThrow(
      IdKeyVaultError,
    );
    await expect(
      getOrCreateClientIdentity("c1", { OAUTH_KV: kv, ID_KEY_VAULT_KEK: btoa("short") }),
    ).rejects.toMatchObject({
      code: "id_vault_unconfigured",
      status: 503,
    });
  });

  it("auto-provisions Ed25519 keypair, returns public metadata ONLY, and round-trips signing", async () => {
    const kv = new MemoryKV();
    const env: IdKeyVaultEnv = {
      OAUTH_KV: kv as unknown as KVNamespace,
      ID_KEY_VAULT_KEK: makeKekB64(0x11),
      LAUNCHPAD_ORIGIN: "https://id-launchpad.developing-today.workers.dev",
    };

    const id1 = await getOrCreateClientIdentity("client-alpha", env);
    expect(id1.public_id).toMatch(/^u-[0-9a-f]{64}$/u);
    expect(id1.public_hex).toMatch(/^[0-9a-f]{64}$/u);
    expect(id1.public_id).toBe(`u-${id1.public_hex}`);
    expect(id1.key_version).toBe(1);
    expect(id1.launchpad_origin).toBe("https://id-launchpad.developing-today.workers.dev");
    // No private key fields leaked.
    expect(Object.keys(id1).sort()).toEqual([
      "created_at",
      "key_version",
      "launchpad_origin",
      "public_hex",
      "public_id",
    ]);

    // Second call returns the exact same identity (idempotent).
    const id2 = await getOrCreateClientIdentity("client-alpha", env);
    expect(id2).toEqual(id1);

    // Stored KV record is encrypted (contains wrapped_seed_b64 & iv_b64, no plaintext private JWK).
    const storedRaw = (await kv.get(`${ID_KEY_PREFIX}client-alpha`, "json")) as Record<string, unknown>;
    expect(typeof storedRaw.wrapped_seed_b64).toBe("string");
    expect(typeof storedRaw.iv_b64).toBe("string");
    expect(storedRaw.d).toBeUndefined();
    expect(storedRaw.pkcs8).toBeUndefined();

    // Real Ed25519 sign + verify round-trip.
    const message = "ID Launchpad sign-in\nhttps://id-launchpad.developing-today.workers.dev\nnonce123";
    const signed = await signLaunchpadChallenge("client-alpha", message, env);
    expect(signed.public_id).toBe(id1.public_id);
    expect(signed.public_hex).toBe(id1.public_hex);
    expect(signed.signature_hex).toMatch(/^[0-9a-f]{128}$/u);
    expect(await verifyEd25519Signature(signed.public_hex, message, signed.signature_hex)).toBe(true);
    expect(await verifyEd25519Signature(signed.public_hex, message + "!", signed.signature_hex)).toBe(false);
  });

  it("rejects decryption on client_id AAD mismatch or wrong KEK", async () => {
    const kv = new MemoryKV();
    const env: IdKeyVaultEnv = {
      OAUTH_KV: kv as unknown as KVNamespace,
      ID_KEY_VAULT_KEK: makeKekB64(0x22),
    };
    await getOrCreateClientIdentity("client-a", env);

    // Copy client-a's wrapped record under client-b's key to simulate record swap.
    const swapped = (await kv.get(`${ID_KEY_PREFIX}client-a`)) as string;
    await kv.put(`${ID_KEY_PREFIX}client-b`, swapped);

    await expect(signLaunchpadChallenge("client-b", "hello", env)).rejects.toMatchObject({
      code: "id_vault_decrypt_failed",
      status: 403,
    });

    // Wrong KEK also fails closed.
    const wrongKekEnv: IdKeyVaultEnv = {
      OAUTH_KV: kv as unknown as KVNamespace,
      ID_KEY_VAULT_KEK: makeKekB64(0x99),
    };
    await expect(signLaunchpadChallenge("client-a", "hello", wrongKekEnv)).rejects.toMatchObject({
      code: "id_vault_decrypt_failed",
      status: 403,
    });
  });

  it("runs challenge-response against /try/store/auth and caches session cookie server-side", async () => {
    const kv = new MemoryKV();
    const origin = "https://id-launchpad.developing-today.workers.dev";
    const env: IdKeyVaultEnv = {
      OAUTH_KV: kv as unknown as KVNamespace,
      ID_KEY_VAULT_KEK: makeKekB64(0x33),
      LAUNCHPAD_ORIGIN: origin,
    };

    const challenge = `ID Launchpad sign-in\n${origin}\n${"a".repeat(64)}`;
    let verifiedFinish = false;
    const fetchFn = vi.fn(async (url: string, init: RequestInit) => {
      expect(url).toBe(`${origin}/try/store/auth`);
      expect(init.redirect).toBe("manual");
      const body = JSON.parse(String(init.body)) as Record<string, unknown>;
      if (body.op === "key") {
        return new Response(JSON.stringify({ ticket: "ticket-1", options: { challenge } }), {
          headers: { "content-type": "application/json" },
        });
      }
      expect(body.op).toBe("finish");
      expect(body.ticket).toBe("ticket-1");
      const resp = body.response as { id: string; signature: string };
      verifiedFinish = await verifyEd25519Signature(resp.id, challenge, resp.signature);
      return new Response(JSON.stringify({ ok: true }), {
        headers: {
          "content-type": "application/json",
          "set-cookie": "__Host-launchpad=sess_secret_xyz; Path=/; Secure; HttpOnly; SameSite=Strict; Max-Age=3600",
        },
      });
    });

    const s1 = await getLaunchpadSessionCookie("client-lp", env, fetchFn);
    expect(verifiedFinish).toBe(true);
    expect(s1.cookie).toBe("__Host-launchpad=sess_secret_xyz");
    expect(s1.public_id).toMatch(/^u-[0-9a-f]{64}$/u);
    expect(fetchFn).toHaveBeenCalledTimes(2);
    expect(await kv.get(`${ID_SESSION_PREFIX}client-lp`, "json")).toBeTruthy();

    // Second call uses cached cookie without hitting /try/store/auth again.
    const s2 = await getLaunchpadSessionCookie("client-lp", env, fetchFn);
    expect(s2.cookie).toBe(s1.cookie);
    expect(fetchFn).toHaveBeenCalledTimes(2);
  });
});
