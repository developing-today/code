# R2 census — 2027-01-02

Measured live via cf CLI + Cloudflare GraphQL analytics ~13:30Z
(token by name: `cloudflare.api-token-day-to-day`, via cf-authed;
wrangler banned). No List/Head loops: two single-object-page lists total.
Prior same-day pass: PR #37273 / doc/2027-01-02T11-40-00Z_audit_cloudflare-stack-reduction.

## Storage: 87.2 GB GraphQL (91.7 GB metrics payload), 183,888 objects

Included 10 GB; overage (87.2-10) x $0.015 = ~$1.16/mo.

- supabase-backups 67.39 GB / 13,907 — deleted 2026-12-24 in the
  R2->Drive migration, recreated 2026-12-25, +~8 GB/day since. Current
  backup scripts target Drive (backupdrive), yet atlas/<date>/ daily
  ~0.93 GB dumps still land here: a stale writer leg. Draining it is
  the #1 storage lever (-67 GB, -$1.01/mo) but needs writer ID +
  Drive-copy retention proof first. NOT drained in this pass.
- fleet-git-rehost 12.32 GB / 394 — DEFAULT_MAX_RETAINED_GENERATIONS=20.
  Lowering retention is a backup-policy call, not applied.
- webhook-gateway-payloads 2.61 GB / 164,223 — policy is 30d for
  delivered payloads (~27k objects steady state at ~900 puts/day);
  164k implies sweeper backlog or many undelivered (kept indefinitely
  by policy). No lifecycle expiry applied: it would kill replay payloads.
- nix-cache-nars 2.54 GB, id-launchpad-releases 1.17 GB, drive-mirror
  0.64 GB, id-maven-mirror 0.43 GB, rest ~0.
- Infrequent Access rejected: saves $0.005/GB-mo storage but doubles
  Class A ($9/M vs $4.50/M) + retrieval fees; net worse at current op rates.
- No bucket had lifecycle expiry (only default 7d multipart abort).
  Expiry on restic/backup buckets would corrupt repos: rejected.

## Class A: ~40k/day sustained 24h (7d avg ~17k/day); spike verified, not 90k/day

The 90k/day pace was an hourly extrapolation (UploadPart ~3.3k/h +
ListObjects 2,030 in the 11Z hour). 24h actuals: fleet-git-rehost
UploadPart 28,572; supabase-backups ListObjects 4,494, PutObject 1,558;
nix-cache-nars PutObject 2,271; fleet-git-rehost PutObject 1,518.
~1.2M/mo at 24h pace = ~$0.90 over the 1M included; 7d pace is under.
Root cause: rclone S3 defaults = 5 MiB multipart parts, each billed
Class A. Fix in this PR: --s3-chunk-size 64M --s3-upload-cutoff 64M on
rehost_publish.py + bundle_r2.py uploads => UploadPart ~13x fewer
(~28.6k -> ~2.2k/day at same bytes), Class A -> ~14k/day.
supabase-backups List/GetBucketLocation/Head ~667/day each suggests a
~2-min cadence restic/rclone caller: identify with the stale writer.

## Class B: ~53k/day = 1.6M/mo, 16% of 10M included. Healthy.

nix-cache-nars GetObject 37,311/day dominates. Edge/negative caching
landed today in developing-today/nix-cache#37 (+ deploy fix #38);
hourly GetObject had not yet dropped at 12-13Z: verify deploy took.

## Applied live (cf, verified by readback)

Multipart abort 7d -> 1d on fleet-git-rehost, supabase-backups,
nix-cache-nars, webhook-gateway-payloads, id-launchpad-releases.
Buckets are not in infra/cloudflare TF (only pki-artifacts is), so no
IaC resource exists to update; adopting buckets into TF is follow-up.
