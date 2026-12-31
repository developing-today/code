// Preconfigured temporary shortlink enrollment store & multi-arch POSIX sh
// bootstrap script generator.
//
// Supports:
//   - Custom slugs (/^[a-z0-9][a-z0-9-]{1,47}$/) or random 8-char slugs.
//   - Both host and MCP client enrollment links.
//   - Atomic max_uses redemption (UPDATE ... WHERE uses_count < max_uses).
//   - Multi-arch (linux/darwin, x86_64/arm64) POSIX sh installer verifying
//     system requirements and SHA-256 checksums before running `fleet enroll`.

import { authorizePmRoute } from "./authz-gate.ts";
import type { BrowserOAuthD1Database, BrowserOAuthD1Statement } from "./browser-oauth-storage.ts";
import { loadBody, response } from "./mcpx-client-admin.ts";
import type { ResolvedPrincipal } from "./front-door.ts";
import type { McpxClientRegistry } from "./mcpx-client-registry.ts";
import { encodeQrMatrix, type QrMatrix } from "./qr-svg.ts";

export const ENROLL_LINKS_API_PATH = "/api/enroll-links";
export const ENROLL_LINK_SLUG_RE = /^[a-z0-9][a-z0-9-]{1,47}$/;
const ENROLL_PUBLIC_RE = /^\/e\/([a-z0-9][a-z0-9-]{1,47})(\/redeem)?$/;

export interface EnrollLinkSystemReqs {
  min_ram_mb?: number;
  min_disk_gb?: number;
  required_bins?: string[];
  allowed_arches?: string[];
}

export interface EnrollLinkRecord {
  slug: string;
  owner_account: string;
  owner_binding: string;
  kind: "host" | "client";
  label: string;
  client_name_prefix: string;
  scopes_json: string;
  expected_capabilities_json: string;
  disallow_extra_capabilities: number;
  auto_pools_json: string;
  system_reqs_json: string;
  max_uses: number | null;
  uses_count: number;
  expires_at: number;
  revoked_at: number | null;
  created_at: number;
}

export interface EnrollLinkView {
  slug: string;
  ownerAccount?: string;
  ownerBinding?: string;
  kind: "host" | "client";
  label: string;
  clientNamePrefix: string;
  scopes: string[];
  expectedCapabilities: string[];
  disallowExtraCapabilities: boolean;
  autoPools: string[];
  systemReqs: EnrollLinkSystemReqs;
  maxUses: number | null;
  usesCount: number;
  expiresAt: number;
  revokedAt: number | null;
  createdAt: number;
  curlUrl: string;
  browserUrl: string;
  curlCommand: string;
  qrMatrix: QrMatrix;
}

const DDL = `CREATE TABLE IF NOT EXISTS pm_enroll_links (
  slug TEXT PRIMARY KEY,
  owner_account TEXT NOT NULL,
  owner_binding TEXT NOT NULL,
  kind TEXT NOT NULL,
  label TEXT NOT NULL,
  client_name_prefix TEXT NOT NULL,
  scopes_json TEXT NOT NULL,
  expected_capabilities_json TEXT NOT NULL,
  disallow_extra_capabilities INTEGER NOT NULL DEFAULT 0,
  auto_pools_json TEXT NOT NULL,
  system_reqs_json TEXT NOT NULL,
  max_uses INTEGER,
  uses_count INTEGER NOT NULL DEFAULT 0,
  expires_at INTEGER NOT NULL,
  revoked_at INTEGER,
  created_at INTEGER NOT NULL
)`;

function randomSlug(): string {
  const alphabet = "abcdefghjkmnpqrstuvwxyz23456789";
  const bytes = crypto.getRandomValues(new Uint8Array(8));
  let out = "";
  for (const b of bytes) out += alphabet[b % alphabet.length];
  return out;
}

function toView(row: EnrollLinkRecord): EnrollLinkView {
  const curlUrl = `https://mcpx.security.cab/e/${row.slug}`;
  const browserUrl = `https://pm.security.cab/e/${row.slug}`;
  return {
    slug: row.slug,
    ownerAccount: row.owner_account,
    ownerBinding: row.owner_binding,
    kind: row.kind === "host" ? "host" : "client",
    label: row.label,
    clientNamePrefix: row.client_name_prefix,
    scopes: JSON.parse(row.scopes_json) as string[],
    expectedCapabilities: JSON.parse(row.expected_capabilities_json) as string[],
    disallowExtraCapabilities: row.disallow_extra_capabilities === 1,
    autoPools: JSON.parse(row.auto_pools_json) as string[],
    systemReqs: JSON.parse(row.system_reqs_json) as EnrollLinkSystemReqs,
    maxUses: row.max_uses,
    usesCount: row.uses_count,
    expiresAt: row.expires_at,
    revokedAt: row.revoked_at,
    createdAt: row.created_at,
    curlUrl,
    browserUrl,
    curlCommand: `curl -fsSL ${curlUrl} | sh`,
    qrMatrix: encodeQrMatrix(browserUrl),
  };
}

function shEscape(value: string): string {
  return `'${value.replaceAll("'", "'\\''")}'`;
}

export function renderMultiArchInstallerScript(
  link: Omit<EnrollLinkView, "qrMatrix"> & Partial<Pick<EnrollLinkView, "qrMatrix">>,
  origin: string,
): string {
  const reqs = link.systemReqs ?? {};
  const allowedArches = (reqs.allowed_arches ?? []).join(" ");
  const requiredBins = (reqs.required_bins ?? []).join(" ");
  const minRamMb = typeof reqs.min_ram_mb === "number" && reqs.min_ram_mb > 0 ? Math.trunc(reqs.min_ram_mb) : 0;
  const minDiskGb = typeof reqs.min_disk_gb === "number" && reqs.min_disk_gb > 0 ? Math.trunc(reqs.min_disk_gb) : 0;
  const redeemUrl = `${origin.replace(/\/+$/, "")}/e/${link.slug}/redeem`;
  const kindFlag = link.kind === "host" ? "--host" : "--client";

  return `#!/bin/sh
# Fleet multi-arch bootstrap installer for shortlink '${link.slug}' (${link.kind})
# Label: ${link.label.replace(/[\r\n]/g, " ")}
set -eu

ENROLL_SLUG=${shEscape(link.slug)}
ENROLL_KIND=${shEscape(link.kind)}
REDEEM_URL=${shEscape(redeemUrl)}
ALLOWED_ARCHES=${shEscape(allowedArches)}
REQUIRED_BINS=${shEscape(requiredBins)}
MIN_RAM_MB=${minRamMb}
MIN_DISK_GB=${minDiskGb}

die() { echo "ERROR: $*" >&2; exit 1; }
need_cmd() { command -v "$1" >/dev/null 2>&1 || die "missing required command: $1"; }

need_cmd curl
if command -v sha256sum >/dev/null 2>&1; then
  SHA256="sha256sum"
elif command -v shasum >/dev/null 2>&1; then
  SHA256="shasum -a 256"
else
  die "missing sha256sum or shasum"
fi

OS="$(uname -s | tr '[:upper:]' '[:lower:]')"
RAW_ARCH="$(uname -m)"
case "$OS" in
  linux|darwin) ;;
  *) die "unsupported OS: $OS (expected linux or darwin)" ;;
esac
case "$RAW_ARCH" in
  x86_64|amd64) ARCH="x86_64" ;;
  aarch64|arm64) ARCH="aarch64" ;;
  *) die "unsupported architecture: $RAW_ARCH (expected x86_64 or arm64)" ;;
esac

if [ -n "$ALLOWED_ARCHES" ]; then
  case " $ALLOWED_ARCHES " in
    *" $ARCH "*) ;;
    *) die "architecture $ARCH is not allowed by this enrollment link (allowed: $ALLOWED_ARCHES)" ;;
  esac
fi

for bin in $REQUIRED_BINS; do
  need_cmd "$bin"
done

if [ "$MIN_RAM_MB" -gt 0 ] && [ -r /proc/meminfo ]; then
  AVAIL_MB="$(awk '/^MemTotal:/ {print int($2/1024)}' /proc/meminfo)"
  if [ "$AVAIL_MB" -lt "$MIN_RAM_MB" ]; then
    die "insufficient RAM: \${AVAIL_MB}MB < required \${MIN_RAM_MB}MB"
  fi
fi

if [ "$MIN_DISK_GB" -gt 0 ]; then
  FREE_GB="$(df -Pk "\${HOME:-/tmp}" | awk 'NR==2 {print int($4/1024/1024)}')"
  if [ "$FREE_GB" -lt "$MIN_DISK_GB" ]; then
    die "insufficient free disk: \${FREE_GB}GB < required \${MIN_DISK_GB}GB"
  fi
fi

INSTALL_DIR="\${FLEET_INSTALL_DIR:-\${HOME:-/usr/local}/.local/bin}"
mkdir -p "$INSTALL_DIR"

if ! command -v fleet >/dev/null 2>&1 && [ ! -x "$INSTALL_DIR/fleet" ]; then
  ASSET="fleet-\${ARCH}-\${OS}-musl"
  if [ "$OS" = "darwin" ]; then
    ASSET="fleet-\${ARCH}-apple-darwin"
  fi
  echo "Downloading latest fleet release asset: $ASSET"
  TMP_DIR="$(mktemp -d)"
  trap 'rm -rf "$TMP_DIR"' EXIT
  BASE_URL="https://github.com/developing-today/code/releases/latest/download"
  curl -fsSL "$BASE_URL/$ASSET" -o "$TMP_DIR/$ASSET" || die "could not download $ASSET for $OS/$ARCH"
  if curl -fsSL "$BASE_URL/\${ASSET}.sha256" -o "$TMP_DIR/\${ASSET}.sha256"; then
    EXPECTED="$(awk '{print $1}' "$TMP_DIR/\${ASSET}.sha256")"
    ACTUAL="$($SHA256 "$TMP_DIR/$ASSET" | awk '{print $1}')"
    [ "$EXPECTED" = "$ACTUAL" ] || die "SHA-256 mismatch for $ASSET"
  fi
  chmod 0755 "$TMP_DIR/$ASSET"
  mv "$TMP_DIR/$ASSET" "$INSTALL_DIR/fleet"
fi

FLEET_BIN="$(command -v fleet || echo "$INSTALL_DIR/fleet")"
HOST_NAME="$(hostname 2>/dev/null || uname -n)"
echo "Enrolling $HOST_NAME via $REDEEM_URL ($ENROLL_KIND)..."
"$FLEET_BIN" enroll --link-url "$REDEEM_URL" ${kindFlag} --hostname "$HOST_NAME"
if [ "$ENROLL_KIND" = "host" ]; then
  echo "Establishing host connectivity & autosync..."
  "$FLEET_BIN" host connect --autosync --once || true
fi
echo "Enrollment complete for shortlink '$ENROLL_SLUG'."
`;
}

export class EnrollLinksStore {
  private readyPromise: Promise<void> | null = null;

  constructor(
    private readonly db: BrowserOAuthD1Database,
    private readonly now = () => Math.floor(Date.now() / 1000),
  ) {}

  private ready(): Promise<void> {
    this.readyPromise ??= (async () => {
      const prepared = this.db.prepare(DDL);
      const stmt = (typeof prepared.bind === "function" ? prepared.bind() : prepared) as BrowserOAuthD1Statement;
      await stmt.all();
    })();
    return this.readyPromise;
  }

  private async query<T>(sql: string, ...values: (string | number | null)[]): Promise<T[]> {
    await this.ready();
    const stmt = this.db.prepare(sql).bind(...values) as BrowserOAuthD1Statement;
    const res = await stmt.all<T>();
    if (res.success !== true || !Array.isArray(res.results)) throw new Error("enroll links DB unavailable");
    return res.results;
  }

  async list(ownerAccount: string, ownerBinding: string): Promise<EnrollLinkView[]> {
    const rows = await this.query<EnrollLinkRecord>(
      "SELECT * FROM pm_enroll_links WHERE owner_account=? AND owner_binding=? ORDER BY created_at DESC LIMIT 100",
      ownerAccount,
      ownerBinding,
    );
    return rows.map(toView);
  }

  async getBySlug(slug: string): Promise<EnrollLinkView | null> {
    if (!ENROLL_LINK_SLUG_RE.test(slug)) return null;
    const rows = await this.query<EnrollLinkRecord>("SELECT * FROM pm_enroll_links WHERE slug=? LIMIT 1", slug);
    const row = rows[0];
    if (!row || row.revoked_at !== null || row.expires_at <= this.now()) return null;
    return toView(row);
  }

  async create(input: {
    ownerAccount: string;
    ownerBinding: string;
    slug?: string;
    kind: "host" | "client";
    label?: string;
    clientNamePrefix?: string;
    scopes?: string[];
    expectedCapabilities?: string[];
    disallowExtraCapabilities?: boolean;
    autoPools?: string[];
    systemReqs?: EnrollLinkSystemReqs;
    maxUses?: number | null;
    ttlSeconds?: number;
  }): Promise<EnrollLinkView | null> {
    const slug = (input.slug?.trim().toLowerCase() || randomSlug());
    if (!ENROLL_LINK_SLUG_RE.test(slug)) return null;
    const now = this.now();
    const ttl = Math.max(60, Math.min(Math.trunc(input.ttlSeconds ?? 86400), 30 * 86400));
    const maxUses =
      input.maxUses === null || input.maxUses === undefined
        ? null
        : Math.max(1, Math.min(Math.trunc(input.maxUses), 10_000));
    const rows = await this.query<EnrollLinkRecord>(
      `INSERT INTO pm_enroll_links
        (slug, owner_account, owner_binding, kind, label, client_name_prefix, scopes_json, expected_capabilities_json, disallow_extra_capabilities, auto_pools_json, system_reqs_json, max_uses, uses_count, expires_at, revoked_at, created_at)
       VALUES (?,?,?,?,?,?,?,?,?,?,?,?,0,?,NULL,?)
       RETURNING *`,
      slug,
      input.ownerAccount,
      input.ownerBinding,
      input.kind === "host" ? "host" : "client",
      (input.label?.trim() || `${input.kind} enrollment link`).slice(0, 120),
      (input.clientNamePrefix?.trim() || slug).slice(0, 64),
      JSON.stringify(input.scopes ?? ["mcpx", "hosts:read", "hosts:write"]),
      JSON.stringify(input.expectedCapabilities ?? []),
      input.disallowExtraCapabilities ? 1 : 0,
      JSON.stringify(input.autoPools ?? []),
      JSON.stringify(input.systemReqs ?? {}),
      maxUses,
      now + ttl,
      now,
    );
    return rows[0] ? toView(rows[0]) : null;
  }

  async revoke(slug: string, ownerAccount: string, ownerBinding: string): Promise<boolean> {
    if (!ENROLL_LINK_SLUG_RE.test(slug)) return false;
    const rows = await this.query<{ slug: string }>(
      "UPDATE pm_enroll_links SET revoked_at=? WHERE slug=? AND owner_account=? AND owner_binding=? AND revoked_at IS NULL RETURNING slug",
      this.now(),
      slug,
      ownerAccount,
      ownerBinding,
    );
    return rows.length > 0;
  }

  async redeem(slug: string): Promise<EnrollLinkView | null> {
    if (!ENROLL_LINK_SLUG_RE.test(slug)) return null;
    const now = this.now();
    const rows = await this.query<EnrollLinkRecord>(
      `UPDATE pm_enroll_links SET uses_count = uses_count + 1
       WHERE slug=? AND revoked_at IS NULL AND expires_at > ?
         AND (max_uses IS NULL OR uses_count < max_uses)
       RETURNING *`,
      slug,
      now,
    );
    return rows[0] ? toView(rows[0]) : null;
  }
}

export function isEnrollLinksAdminPath(path: string): boolean {
  return path === ENROLL_LINKS_API_PATH || path.startsWith(ENROLL_LINKS_API_PATH + "/");
}

export function matchPublicEnrollLinkPath(path: string): { slug: string; redeem: boolean } | null {
  const m = path.match(ENROLL_PUBLIC_RE);
  return m ? { slug: m[1]!, redeem: Boolean(m[2]) } : null;
}

function enrollMutationAllowed(req: Request, expectedOrigin: string): boolean {
  const secFetchSite = req.headers.get("sec-fetch-site");
  const originOk = req.headers.get("origin") === expectedOrigin;
  const headerOk = req.headers.get("x-pm-mcpx-admin") === "1";
  const fetchSiteOk = !secFetchSite || secFetchSite === "same-origin";
  if (!originOk || !headerOk || !fetchSiteOk) return false;

  const rawContentType = req.headers.get("content-type");
  const mediaType = rawContentType?.split(";", 1)[0]?.trim().toLowerCase() ?? "";
  if (req.method === "DELETE") {
    return rawContentType === null || rawContentType.trim() === "" || mediaType === "application/json";
  }
  return mediaType === "application/json";
}

export async function handleEnrollLinksAdmin(
  req: Request,
  principal: ResolvedPrincipal,
  registry: Pick<McpxClientRegistry, "canManage">,
  db: BrowserOAuthD1Database,
  expectedOrigin: string,
): Promise<Response> {
  if (!authorizePmRoute(principal, "pm:mcpx:admin", principal.bindingId).allowed || !registry.canManage(principal)) {
    return response({ error: "forbidden" }, 403);
  }
  const url = new URL(req.url);
  const store = new EnrollLinksStore(db);

  if (req.method === "GET" && url.pathname === ENROLL_LINKS_API_PATH) {
    const links = await store.list(principal.accountId, principal.bindingId);
    return response({ links });
  }
  if (req.method === "POST" && url.pathname === ENROLL_LINKS_API_PATH) {
    if (!enrollMutationAllowed(req, expectedOrigin)) return response({ error: "invalid_origin_or_header" }, 403);
    const body = await loadBody(req);
    if (!body) return response({ error: "invalid_body" }, 400);
    const kind = body.kind === "host" ? "host" : "client";
    try {
      const created = await store.create({
        ownerAccount: principal.accountId,
        ownerBinding: principal.bindingId,
        slug: typeof body.slug === "string" ? body.slug : undefined,
        kind,
        label: typeof body.label === "string" ? body.label : undefined,
        clientNamePrefix: typeof body.clientNamePrefix === "string" ? body.clientNamePrefix : undefined,
        scopes: Array.isArray(body.scopes) ? (body.scopes as string[]) : undefined,
        expectedCapabilities: Array.isArray(body.expectedCapabilities)
          ? (body.expectedCapabilities as string[])
          : undefined,
        disallowExtraCapabilities: body.disallowExtraCapabilities === true,
        autoPools: Array.isArray(body.autoPools) ? (body.autoPools as string[]) : undefined,
        systemReqs:
          body.systemReqs && typeof body.systemReqs === "object"
            ? (body.systemReqs as EnrollLinkSystemReqs)
            : undefined,
        maxUses: typeof body.maxUses === "number" ? body.maxUses : null,
        ttlSeconds: typeof body.ttlSeconds === "number" ? body.ttlSeconds : undefined,
      });
      if (!created) return response({ error: "invalid_slug_or_params" }, 400);
      return response({ link: created }, 201);
    } catch {
      return response({ error: "slug_already_exists" }, 409);
    }
  }
  if (req.method === "DELETE" && url.pathname.startsWith(ENROLL_LINKS_API_PATH + "/")) {
    if (!enrollMutationAllowed(req, expectedOrigin)) return response({ error: "invalid_origin_or_header" }, 403);
    const slug = url.pathname.slice(ENROLL_LINKS_API_PATH.length + 1);
    const ok = await store.revoke(slug, principal.accountId, principal.bindingId);
    return ok ? response({ ok: true, revoked: slug }) : response({ error: "not_found" }, 404);
  }
  return response({ error: "method_not_allowed" }, 405);
}
