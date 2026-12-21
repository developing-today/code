// Tenancy mapping for fleet-hosted (#12583; design §4.1, §3.1).
//
// The tenancy plane (component E) owns accounts. This layer consumes
// exactly two of its facts:
//   1. subject -> account: an RP token's (issuer, subject) pair maps to
//      a tenancy account whose key is its `binding_id` — the minted
//      32-lowercase-hex id of the E/#2258 binding contract (the same
//      shape pkgs/id/hosted-worker's routing.ts validates). Stamps and
//      caller contexts record the binding_id, NEVER an email or a
//      provider subject (E's keying rule, design §4.1).
//   2. service tokens: per-caller tokens recorded by the tenancy plane,
//      one per caller, scoped to named routes (design §4.1). Records
//      here are keyed by the token's SHA-256 — the plaintext token is
//      never stored or looked up directly.
//
// The service accepts exactly the accounts the tenancy plane marks
// active (design §4.1); an unmapped subject or an inactive account
// fails closed.
//
// SKELETON SEAM: component E's tenancy DB does not exist yet, so the
// directory below is an interface plus a fixture implementation fed
// from configuration (TENANCY_FIXTURE_JSON — tests and local dev —
// plus TENANCY_EXTRA_JSON, the additive source described on
// CompositeTenancyDirectory below). When E lands, a DB-backed
// TenancyDirectory replaces the fixtures behind this same interface;
// no caller changes.

/** Minted binding_id shape (component E / #2258 binding contract). */
export const BINDING_ID_RE = /^[0-9a-f]{32}$/;

export interface SubjectRecord {
  bindingId: string;
  active: boolean;
}

export interface ServiceTokenRecord {
  bindingId: string;
  /** Door ids this token may call (design §4.1: scoped to named routes). */
  routes: string[];
  active: boolean;
  label?: string;
}

/** Membership in a KV group is keyed only by the canonical tenancy
 * binding id and a normalized group id. `revision` and `recordedAt`
 * describe the authoritative source observation; callers must not
 * cache this result as a durable authorization decision. */
export interface GroupMembershipRecord {
  bindingId: string;
  groupId: string;
  active: boolean;
  revision: number;
  recordedAt: string;
}

export type MembershipLookupErrorCode = "unavailable" | "stale" | "ambiguous";

export class MembershipLookupError extends Error {
  constructor(
    readonly code: MembershipLookupErrorCode,
    message: string,
  ) {
    super(message);
    this.name = "MembershipLookupError";
  }
}

export interface TenancyDirectory {
  /** Map a validated RP token's (issuer, subject) to its account. */
  resolveSubject(issuer: string, subject: string): Promise<SubjectRecord | null>;
  /** Find a service-token record by the token's SHA-256 hex digest. */
  findServiceToken(tokenSha256Hex: string): Promise<ServiceTokenRecord | null>;
  /** Read current group membership. Production admission must use an
   * authoritative implementation; fixture membership is only for tests
   * and local development until the audited tenancy backend is wired. */
  lookupGroupMembership(bindingId: string, groupId: string): Promise<GroupMembershipRecord | null>;
}

/** Keeps the established identity and service-token sources while
 * replacing fixture membership reads with the authoritative backend. */
export class MembershipBackedTenancyDirectory implements TenancyDirectory {
  constructor(
    private readonly identities: TenancyDirectory,
    private readonly membership: Pick<TenancyDirectory, "lookupGroupMembership">,
  ) {}

  resolveSubject(issuer: string, subject: string): Promise<SubjectRecord | null> {
    return this.identities.resolveSubject(issuer, subject);
  }

  findServiceToken(tokenSha256Hex: string): Promise<ServiceTokenRecord | null> {
    return this.identities.findServiceToken(tokenSha256Hex);
  }

  lookupGroupMembership(bindingId: string, groupId: string): Promise<GroupMembershipRecord | null> {
    return this.membership.lookupGroupMembership(bindingId, groupId);
  }
}

interface FixtureSubject {
  issuer: string;
  subject: string;
  binding_id: string;
  active: boolean;
}

interface FixtureServiceToken {
  sha256: string;
  binding_id: string;
  routes: string[];
  active: boolean;
  label?: string;
}

interface FixtureGroupMembership {
  binding_id: string;
  group_id: string;
  active: boolean;
  revision: number;
  recorded_at: string;
}

export interface TenancyFixture {
  subjects?: FixtureSubject[];
  service_tokens?: FixtureServiceToken[];
  /** Test/local fixture only. This is not an operator-authorized,
   * append-only production source and must never enable grant admission. */
  group_memberships?: FixtureGroupMembership[];
}

const GROUP_ID_RE = /^[a-z][a-z0-9-]{0,62}$/;

export function normalizeGroupId(raw: string): string {
  const normalized = raw.trim().toLowerCase();
  if (!GROUP_ID_RE.test(normalized)) {
    throw new Error("tenancy membership: group_id is not a normalized group id");
  }
  return normalized;
}

function checkedBindingId(raw: string, where: string): string {
  if (!BINDING_ID_RE.test(raw)) {
    throw new Error(`tenancy fixture: ${where} binding_id is not a minted binding id`);
  }
  return raw;
}

/** Fixture-backed directory for the skeleton (see the seam note above). */
export class FixtureTenancyDirectory implements TenancyDirectory {
  private readonly subjects = new Map<string, SubjectRecord>();
  private readonly serviceTokens = new Map<string, ServiceTokenRecord>();
  private readonly groupMemberships = new Map<string, GroupMembershipRecord[]>();

  constructor(fixture: TenancyFixture) {
    for (const s of fixture.subjects ?? []) {
      this.subjects.set(`${s.issuer}\n${s.subject}`, {
        bindingId: checkedBindingId(s.binding_id, "subject"),
        active: s.active === true,
      });
    }
    for (const t of fixture.service_tokens ?? []) {
      if (!/^[0-9a-f]{64}$/.test(t.sha256)) {
        throw new Error("tenancy fixture: service token sha256 is not a SHA-256 hex digest");
      }
      this.serviceTokens.set(t.sha256, {
        bindingId: checkedBindingId(t.binding_id, "service token"),
        routes: [...t.routes],
        active: t.active === true,
        label: t.label,
      });
    }
    for (const membership of fixture.group_memberships ?? []) {
      const bindingId = checkedBindingId(membership.binding_id, "group membership");
      const groupId = normalizeGroupId(membership.group_id);
      if (!Number.isSafeInteger(membership.revision) || membership.revision < 1) {
        throw new Error("tenancy membership: revision must be a positive safe integer");
      }
      if (!Number.isFinite(Date.parse(membership.recorded_at)) || !membership.recorded_at.endsWith("Z")) {
        throw new Error("tenancy membership: recorded_at must be a UTC timestamp");
      }
      const key = `${groupId}\n${bindingId}`;
      const history = this.groupMemberships.get(key) ?? [];
      history.push({
        bindingId,
        groupId,
        active: membership.active === true,
        revision: membership.revision,
        recordedAt: membership.recorded_at,
      });
      this.groupMemberships.set(key, history);
    }
  }

  async resolveSubject(issuer: string, subject: string): Promise<SubjectRecord | null> {
    return this.subjects.get(`${issuer}\n${subject}`) ?? null;
  }

  async findServiceToken(tokenSha256Hex: string): Promise<ServiceTokenRecord | null> {
    return this.serviceTokens.get(tokenSha256Hex) ?? null;
  }

  async lookupGroupMembership(bindingId: string, groupId: string): Promise<GroupMembershipRecord | null> {
    const checkedBinding = checkedBindingId(bindingId, "membership lookup");
    const checkedGroup = normalizeGroupId(groupId);
    const history = this.groupMemberships.get(`${checkedGroup}\n${checkedBinding}`) ?? [];
    if (history.length === 0) return null;
    const latestRevision = Math.max(...history.map((record) => record.revision));
    const latest = history.filter((record) => record.revision === latestRevision);
    if (latest.length !== 1) {
      throw new MembershipLookupError("ambiguous", "tenancy membership has multiple records at the same revision");
    }
    return { ...latest[0] };
  }
}

export function parseTenancyFixture(json: string): FixtureTenancyDirectory {
  const parsed: unknown = JSON.parse(json);
  if (typeof parsed !== "object" || parsed === null || Array.isArray(parsed)) {
    throw new Error("tenancy fixture: top level is not a JSON object");
  }
  return new FixtureTenancyDirectory(parsed as TenancyFixture);
}

/** Several directories consulted in order, first hit wins.
 *
 * This is how additive tenancy configuration works (#17074): the
 * primary fixture (TENANCY_FIXTURE_JSON) is the standing record, and
 * the extra sources (TENANCY_EXTRA_JSON, then TENANCY_EXTRA_2_JSON —
 * Worker secrets) carry records issued later — per-caller service
 * tokens above all. Every source is a secret whose full contents an
 * issuer cannot read back, so rewriting one to add a caller would
 * risk every record already in it; the extra sources make issuance
 * and revocation touch only the records being issued or revoked,
 * and a new issuance generation opens a new source rather than
 * rewriting an older one blind (#17141). Order is precedence: on a
 * key collision the earlier directory's record stands, so an extra
 * source can add callers but never silently override the standing
 * record. */
export class CompositeTenancyDirectory implements TenancyDirectory {
  private readonly directories: TenancyDirectory[];

  constructor(directories: TenancyDirectory[]) {
    this.directories = [...directories];
  }

  async resolveSubject(issuer: string, subject: string): Promise<SubjectRecord | null> {
    for (const directory of this.directories) {
      const record = await directory.resolveSubject(issuer, subject);
      if (record !== null) return record;
    }
    return null;
  }

  async findServiceToken(tokenSha256Hex: string): Promise<ServiceTokenRecord | null> {
    for (const directory of this.directories) {
      const record = await directory.findServiceToken(tokenSha256Hex);
      if (record !== null) return record;
    }
    return null;
  }

  async lookupGroupMembership(bindingId: string, groupId: string): Promise<GroupMembershipRecord | null> {
    const normalizedGroup = normalizeGroupId(groupId);
    for (const directory of this.directories) {
      const record = await directory.lookupGroupMembership(bindingId, normalizedGroup);
      if (record !== null) return record;
    }
    return null;
  }
}
