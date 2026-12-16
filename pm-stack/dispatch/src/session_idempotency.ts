import { createHash, randomUUID } from "node:crypto";
import { closeSync, mkdirSync, openSync, readFileSync, renameSync, unlinkSync, writeFileSync } from "node:fs";
import { homedir } from "node:os";
import { join } from "node:path";

export interface SessionReceipt {
  status: number;
  body: unknown;
}

interface StoredReceipt {
  version: 1;
  digest: string;
  state: "in_progress" | "complete";
  receipt?: SessionReceipt;
}

export class IdempotencyError extends Error {
  constructor(
    readonly status: 409 | 503,
    message: string,
  ) {
    super(message);
  }
}

/** Canonical JSON digest: object insertion order does not change identity. */
function canonical(value: unknown): string {
  if (Array.isArray(value)) return `[${value.map(canonical).join(",")}]`;
  if (value !== null && typeof value === "object") {
    const obj = value as Record<string, unknown>;
    return `{${Object.keys(obj)
      .sort()
      .map((key) => `${JSON.stringify(key)}:${canonical(obj[key])}`)
      .join(",")}}`;
  }
  return JSON.stringify(value);
}

export function requestDigest(repo: string, body: unknown): string {
  return createHash("sha256").update(canonical({ repo, body })).digest("hex");
}

/**
 * Durable successful receipts for POST /v1/sessions. A reservation is
 * created with O_EXCL before any external effects. Completed responses are
 * atomically replaced into the same per-key record, so retries after a lost
 * HTTP response return the original task, issue and session IDs.
 */
export class SessionIdempotencyStore {
  private readonly inFlight = new Map<string, { digest: string; promise: Promise<SessionReceipt> }>();

  constructor(private readonly directory: string) {}

  async run(
    key: string,
    repo: string,
    digest: string,
    operation: () => Promise<SessionReceipt>,
  ): Promise<SessionReceipt> {
    if (!/^[\x21-\x7e]{1,200}$/.test(key)) {
      throw new IdempotencyError(409, "Idempotency-Key must contain 1 to 200 visible ASCII characters");
    }
    const id = createHash("sha256").update(`${repo}\0${key}`).digest("hex");
    const file = join(this.directory, `${id}.json`);
    const active = this.inFlight.get(id);
    if (active) {
      if (active.digest !== digest)
        throw new IdempotencyError(409, "Idempotency-Key was already used with a different request");
      return await active.promise;
    }

    const stored = this.read(file);
    if (stored) {
      if (stored.digest !== digest)
        throw new IdempotencyError(409, "Idempotency-Key was already used with a different request");
      if (stored.state === "complete" && stored.receipt) return stored.receipt;
      throw new IdempotencyError(503, "a request with this Idempotency-Key is already in progress");
    }

    mkdirSync(this.directory, { recursive: true, mode: 0o700 });
    const reservation: StoredReceipt = { version: 1, digest, state: "in_progress" };
    try {
      const fd = openSync(file, "wx", 0o600);
      try {
        writeFileSync(fd, JSON.stringify(reservation));
      } finally {
        closeSync(fd);
      }
    } catch (error) {
      if (typeof error === "object" && error !== null && "code" in error && error.code === "EEXIST") {
        const raced = this.read(file);
        if (raced?.digest !== digest)
          throw new IdempotencyError(409, "Idempotency-Key was already used with a different request");
        if (raced?.state === "complete" && raced.receipt) return raced.receipt;
        throw new IdempotencyError(503, "a request with this Idempotency-Key is already in progress");
      }
      throw error;
    }

    const promise = (async () => {
      const receipt = await operation();
      if (receipt.status >= 200 && receipt.status < 300) {
        const complete: StoredReceipt = { version: 1, digest, state: "complete", receipt };
        const temporary = join(this.directory, `.${id}.${randomUUID()}.tmp`);
        try {
          writeFileSync(temporary, JSON.stringify(complete), { mode: 0o600, flag: "wx" });
          renameSync(temporary, file);
        } finally {
          try {
            unlinkSync(temporary);
          } catch {
            /* rename already consumed it */
          }
        }
      } else {
        // The endpoint's non-2xx paths compensate created work before
        // returning. Let the action retry the same key after that cleanup.
        unlinkSync(file);
      }
      return receipt;
    })();
    this.inFlight.set(id, { digest, promise });
    try {
      return await promise;
    } finally {
      this.inFlight.delete(id);
    }
  }

  private read(file: string): StoredReceipt | null {
    let raw: string;
    try {
      raw = readFileSync(file, "utf8");
    } catch (error) {
      if (typeof error === "object" && error !== null && "code" in error && error.code === "ENOENT") return null;
      throw error;
    }
    let parsed: unknown;
    try {
      parsed = JSON.parse(raw);
    } catch {
      throw new IdempotencyError(503, "stored idempotency record is unreadable; refusing duplicate side effects");
    }
    if (
      typeof parsed !== "object" ||
      parsed === null ||
      (parsed as StoredReceipt).version !== 1 ||
      typeof (parsed as StoredReceipt).digest !== "string" ||
      !["in_progress", "complete"].includes((parsed as StoredReceipt).state)
    )
      throw new IdempotencyError(503, "stored idempotency record is malformed; refusing duplicate side effects");
    return parsed as StoredReceipt;
  }
}

export function defaultSessionIdempotencyDirectory(env = process.env): string {
  const configured = env.PM_DISPATCH_SESSION_IDEMPOTENCY_DIR?.trim();
  return configured || join(env.HOME || homedir(), ".local", "state", "pm-dispatch", "session-idempotency");
}
