# `id-maven-mirror` — Cloudflare Workers + R2 Maven & Gradle Mirror

Transparent read-through caching mirror for `pkgs/id/android` Gradle builds, mitigating HTTP `429 Too Many Requests` rate limits from Maven Central, Google Maven, and the Gradle Plugin Portal on shared CI and remote dev egress IPs.

## Upstream Routes

| Route Prefix        | Auth Required | Upstream Base URL                                                                                                                          | Max Artifact Size |
| ------------------- | ------------- | ------------------------------------------------------------------------------------------------------------------------------------------ | ----------------- |
| `/health`           | No (public)   | Minimal JSON status (`{ "ok": true, "service": "id-maven-mirror" }`)                                                                       | —                 |
| `/google/*`         | Yes           | `https://dl.google.com/dl/android/maven2/*`                                                                                                | 64 MiB            |
| `/central/*`        | Yes           | `https://repo.maven.apache.org/maven2/*` (fallback: `https://maven-central.storage-download.googleapis.com/maven2/*` on `403`/`429`/`5xx`) | 64 MiB            |
| `/gradle-plugins/*` | Yes           | `https://plugins.gradle.org/m2/*`                                                                                                          | 64 MiB            |
| `/distributions/*`  | Yes           | `https://services.gradle.org/distributions/*`                                                                                              | 256 MiB           |

## Authentication (Fail-Closed)

All proxy/artifact routes (`/google/*`, `/central/*`, `/gradle-plugins/*`, `/distributions/*`) require authentication against the Worker secret `MIRROR_AUTH_TOKEN` using constant-time SHA-256 digest comparison (`crypto.subtle.timingSafeEqual` in Workers):

- **Bearer token**: `Authorization: Bearer <token>` (used by `curl` and Gradle `HttpHeaderCredentials`).
- **HTTP Basic**: `Authorization: Basic <base64(user:token)>` where password equals `MIRROR_AUTH_TOKEN` (for Gradle `credentials {}` compatibility).
- **Fail-closed behavior**:
  - If `MIRROR_AUTH_TOKEN` is unset, artifact routes return `503 Service Unavailable` (unless `ALLOW_UNAUTHENTICATED_TESTS=1` is explicitly passed in local unit tests).
  - Missing or wrong credentials return `401 Unauthorized` with `WWW-Authenticate: Bearer realm="id-maven-mirror"`.
  - `/health` stays public and returns only `{ "ok": true, "service": "id-maven-mirror" }`.

## Caching & Safety Policy

- **Read-through R2 cache** (`MAVEN_CACHE` → bucket `id-maven-mirror`):
  - Serves `GET`/`HEAD` cache hits directly from R2 with `X-Mirror-Cache: HIT`.
  - Populates R2 on misses (`X-Mirror-Cache: MISS`).
- **Immutable artifacts** (`.jar`, `.aar`, `.pom`, `.module`, `.zip`, `.sha1`, `.sha256`, `.sha512`, `.md5`):
  - Cached permanently in R2 with `Cache-Control: public, max-age=31536000, immutable`.
- **Mutable metadata** (`maven-metadata.xml` and companion checksums):
  - Cached with a short 5-minute TTL (`Cache-Control: public, max-age=300`) and refreshed automatically after expiry.
- **Manual redirect validation (anti-SSRF)**:
  - Uses `redirect: "manual"` with a maximum of **5 hops**.
  - Every `Location` target must use `https:` (default port `443`, no embedded credentials), must not be an IP literal or private/loopback host, and must match the explicit upstream/CDN allowlist:
    - `dl.google.com`
    - `repo.maven.apache.org`
    - `repo1.maven.org`
    - `maven-central.storage-download.googleapis.com`
    - `plugins.gradle.org`
    - `plugins-artifacts.gradle.org`
    - `services.gradle.org`
    - `downloads.gradle.org`
    - `downloads.gradle-dn.com`
    - `objects.githubusercontent.com`
    - `github.com`
    - `release-assets.githubusercontent.com`
  - Non-HTTPS, private/IP, off-allowlist, malformed, or >5-hop redirects fail closed with `502 Bad Gateway`.
- **Large-file & integrity safety**:
  - Enforces strict size caps (`MAX_MAVEN_BYTES = 64 MiB`, `MAX_DISTRIBUTION_BYTES = 256 MiB`); upstream responses with invalid or oversized `Content-Length` fail closed with `502`.
  - Known-length distributions `>64 MiB` (such as `gradle-8.14.4-bin.zip`, ~131 MiB) stream directly into R2 via `FixedLengthStream` (constant isolate memory, aborting R2 writes on byte-count mismatch so truncated immutable objects are never stored) and are then streamed back from R2.
  - Unknown-length chunked responses cap buffered R2 caching at `64 MiB` and pass through safely to clients without OOM or truncated R2 writes when larger.
- **Retry & negative-cache guard**:
  - Retries upstream HTTP `429` and `5xx` with exponential backoff (respecting numeric or HTTP-date `Retry-After`).
  - Never caches `4xx`, `429`, `5xx`, or `text/html` / `application/xhtml+xml` error bodies.
- **Path validation**:
  - Bounded 8-round fixed-point percent-decode guard rejects unknown prefixes (`404`), unsupported methods (`405`), query strings / query smuggling (`400`), backslashes, double slashes, control chars, and literal or multi-encoded `..` / `.` traversal (`400`).

## Maven Dependency Size Analysis

Measured against `pkgs/id/android` (`pkgs/id/android/build.gradle.kts` & `pkgs/id/android/launchpad/build.gradle.kts`):

- `:app`: **0** direct Maven library dependencies (AGP `8.13.2` + Kotlin `2.5.0` plugins + `cargo ndk`; upgraded from AGP `8.7.3`/`8.9.1`).
- `:launchpad`: **7** direct Maven dependencies:
  - `com.caverock:androidsvg-aar:1.4`
  - `androidx.core:core:1.15.0`
  - `androidx.credentials:credentials:1.5.0`
  - `androidx.credentials:credentials-play-services-auth:1.5.0`
  - `com.google.android.libraries.identity.googleid:googleid:1.1.1`
  - `junit:junit:4.13.2` (test)
  - `org.json:json:20240303` (test)
- **Measured total bucket footprint**:
  - Transitive Maven dependencies + AGP `8.13.2` + Kotlin `2.5.0`: **~642 MiB** (474 mirrored artifacts in fresh Gradle cache).
  - Pinned Gradle distribution (`gradle-8.14.4-bin.zip`, required for Kotlin `2.5.0`, SHA-256 `f1771298a70f6db5a29daf62378c4e18a17fc33c9ba6b14362e0cdf40610380d`): **~131 MiB** (`137,388,246` bytes).
  - Total: **~0.8 GB** (well under R2's 10 GB/month free tier).

## Cloudflare Workers + R2 Cost Estimate

| Resource                        | Estimated Usage (CI + Dev) | Free Tier  | Overage Rate      | Estimated Cost |
| ------------------------------- | -------------------------- | ---------- | ----------------- | -------------- |
| R2 Storage                      | ~0.5–1.0 GB                | 10 GB / mo | $0.015 / GB-mo    | **$0.00 / mo** |
| R2 Class A Ops (PUT cache fill) | < 10K / mo                 | 1M / mo    | $4.50 / 1M        | **$0.00 / mo** |
| R2 Class B Ops (GET cache hit)  | < 100K / mo                | 10M / mo   | $0.36 / 1M        | **$0.00 / mo** |
| R2 Egress                       | Any                        | Unlimited  | $0.00             | **$0.00 / mo** |
| Workers Requests                | < 100K / mo                | 100K / day | $0.30 / 1M (Paid) | **$0.00 / mo** |

Total estimated monthly cost: **~$0/mo** (comfortably inside the Cloudflare R2 and Workers free tiers).

## Testing

```bash
node --test infra/maven-mirror/worker/test/mirror.test.mjs
```

## Deployment

Declarative CI deployment is managed by `.github/workflows/id-maven-mirror-deploy.yml` (runs unit tests, ensures R2 bucket `id-maven-mirror` exists idempotently, deploys `infra/maven-mirror/worker/wrangler.toml`, and smoke-checks `/health` → `200` and unauthenticated `/central/...` → `401`).

Manual deployment from `infra/maven-mirror/worker/`:

```bash
wrangler r2 bucket create id-maven-mirror
wrangler secret put MIRROR_AUTH_TOKEN
wrangler deploy
```

Verify after deployment:

```bash
curl -fsS https://id-maven-mirror.developing-today.workers.dev/health
curl -sS -o /dev/null -w "%{http_code}\n" https://id-maven-mirror.developing-today.workers.dev/central/junit/junit/4.13.2/junit-4.13.2.pom
# Expected: 401
curl -fsS -H "Authorization: Bearer ${MAVEN_MIRROR_TOKEN}" https://id-maven-mirror.developing-today.workers.dev/central/junit/junit/4.13.2/junit-4.13.2.pom
```

## Gradle & CI Usage

`pkgs/id/android/settings.gradle.kts` checks Gradle properties `mavenMirrorUrl` / `mavenMirrorToken` first, then environment variables `MAVEN_MIRROR_URL` / `MAVEN_MIRROR_TOKEN`. When configured, the mirror repositories (`IdMirrorGoogle`, `IdMirrorCentral`, `IdMirrorGradlePlugins`) are registered ahead of `google()`, `mavenCentral()`, and `gradlePluginPortal()` with `Authorization: Bearer` header authentication. When unset, Gradle falls back cleanly to upstream repositories.

```bash
# Via environment variables:
MAVEN_MIRROR_URL=https://id-maven-mirror.developing-today.workers.dev \
MAVEN_MIRROR_TOKEN="$MAVEN_MIRROR_TOKEN" \
  gradle -p pkgs/id/android test

# Via Gradle properties:
gradle -p pkgs/id/android test \
  -PmavenMirrorUrl=https://id-maven-mirror.developing-today.workers.dev \
  -PmavenMirrorToken="$MAVEN_MIRROR_TOKEN"
```

`pkgs/id/android/launchpad/build-release.sh` and `.github/workflows/id-launchpad-android-tests.yml` also use `${MAVEN_MIRROR_URL}/distributions/gradle-8.14.4-bin.zip` (with `MAVEN_MIRROR_TOKEN` Bearer auth when set) before falling back to `services.gradle.org`, always verifying the pinned SHA-256 checksum.
