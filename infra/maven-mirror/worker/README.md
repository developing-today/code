# `id-maven-mirror` — Cloudflare Workers + R2 Maven & Gradle Mirror

Transparent read-through caching mirror for `pkgs/id/android` Gradle builds, mitigating HTTP `429 Too Many Requests` rate limits from Maven Central, Google Maven, and the Gradle Plugin Portal on shared CI and remote dev egress IPs.

## Upstream Routes

| Route Prefix | Upstream Base URL |
|---|---|
| `/google/*` | `https://dl.google.com/dl/android/maven2/*` |
| `/central/*` | `https://repo.maven.apache.org/maven2/*` |
| `/gradle-plugins/*` | `https://plugins.gradle.org/m2/*` |
| `/distributions/*` | `https://services.gradle.org/distributions/*` |
| `/health` | Returns JSON status (`status`, `service`, `r2Bound`, `upstreams`) |

## Caching & Safety Policy

- **Read-through R2 cache** (`MAVEN_CACHE` → bucket `id-maven-mirror`):
  - Serves `GET`/`HEAD` cache hits directly from R2 with `X-Mirror-Cache: HIT`.
  - Streams cache misses directly to the client while populating R2 (`X-Mirror-Cache: MISS`).
- **Immutable artifacts** (`.jar`, `.aar`, `.pom`, `.module`, `.zip`, `.sha1`, `.sha256`, `.sha512`, `.md5`):
  - Cached permanently in R2 with `Cache-Control: public, max-age=31536000, immutable`.
- **Mutable metadata** (`maven-metadata.xml` and companion checksums):
  - Cached with a short 5-minute TTL (`Cache-Control: public, max-age=300`) and refreshed automatically after expiry.
- **Retry & negative-cache guard**:
  - Retries upstream HTTP `429` and `5xx` with exponential backoff (respecting numeric or HTTP-date `Retry-After`).
  - Never caches `4xx`, `429`, `5xx`, or `text/html` / `application/xhtml+xml` error bodies.
- **Path validation**:
  - Rejects unknown prefixes (`404`), unsupported methods (`405`), query strings / query smuggling (`400`), backslashes, double slashes, control chars, and literal or percent-encoded/double-encoded `..` / `.` traversal (`400`).

## Maven Dependency Size Analysis

Measured against `pkgs/id/android` (see `explorer_infra_media/handoff.md`):

- `:app`: **0** direct Maven library dependencies (AGP `8.7.3` + Kotlin `2.0.21` plugins + `cargo ndk`).
- `:launchpad`: **7** direct Maven dependencies:
  - `com.caverock:androidsvg-aar:1.4`
  - `androidx.core:core:1.15.0`
  - `androidx.credentials:credentials:1.5.0`
  - `androidx.credentials:credentials-play-services-auth:1.5.0`
  - `com.google.android.libraries.identity.googleid:googleid:1.1.1`
  - `junit:junit:4.13.2` (test)
  - `org.json:json:20240303` (test)
- **Estimated total bucket footprint**:
  - Transitive Maven dependencies + AGP `8.7.3` + Kotlin `2.0.21`: **~300–600 MB**.
  - Optional Gradle distribution (`gradle-8.11.1-bin.zip`): **~135 MB**.
  - Total: **~0.5–1.0 GB** (well under R2's 10 GB/month free tier).

## Cloudflare Workers + R2 Cost Estimate

| Resource | Estimated Usage (CI + Dev) | Free Tier | Overage Rate | Estimated Cost |
|---|---|---|---|---|
| R2 Storage | ~0.5–1.0 GB | 10 GB / mo | $0.015 / GB-mo | **$0.00 / mo** |
| R2 Class A Ops (PUT cache fill) | < 10K / mo | 1M / mo | $4.50 / 1M | **$0.00 / mo** |
| R2 Class B Ops (GET cache hit) | < 100K / mo | 10M / mo | $0.36 / 1M | **$0.00 / mo** |
| R2 Egress | Any | Unlimited | $0.00 | **$0.00 / mo** |
| Workers Requests | < 100K / mo | 100K / day | $0.30 / 1M (Paid) | **$0.00 / mo** |

Total estimated monthly cost: **~$0/mo** (comfortably inside the Cloudflare R2 and Workers free tiers).

## Testing

```bash
node --test infra/maven-mirror/worker/test/mirror.test.mjs
```

## Deployment

From `infra/maven-mirror/worker/`:

```bash
wrangler r2 bucket create id-maven-mirror
wrangler deploy
```

Verify after deployment:

```bash
curl -fsS https://id-maven-mirror.<subdomain>.workers.dev/health
```

## Gradle Usage

`pkgs/id/android/settings.gradle.kts` checks the Gradle property `mavenMirrorUrl` first, then the environment variable `MAVEN_MIRROR_URL`. When set, the mirror repositories are registered ahead of `google()`, `mavenCentral()`, and `gradlePluginPortal()`. When unset, Gradle falls back cleanly to upstream repositories.

```bash
# Via Gradle property:
gradle -p pkgs/id/android test -PmavenMirrorUrl=https://id-maven-mirror.<subdomain>.workers.dev

# Via environment variable:
MAVEN_MIRROR_URL=https://id-maven-mirror.<subdomain>.workers.dev gradle -p pkgs/id/android test
```

CI workflows can also download the Gradle distribution from `${MAVEN_MIRROR_URL}/distributions/gradle-8.11.1-bin.zip`.
