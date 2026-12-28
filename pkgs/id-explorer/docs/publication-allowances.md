# Publication allowances

In Explorer or authorized community curation, open **Groups** and load a personal or group namespace.
Administrators can change the maximum listings, package bytes and uploads per
minute, or restore defaults. A publisher sees usage and limits for the chosen
namespace in **Publish**. The server checks membership again when a group
upload finishes. Guests and publisher tokens cannot configure allowances.

The defaults for a namespace are 64 listings, 128 MiB of current package data
and 60 upload starts per rolling minute. A listing is one normalized name in
its namespace. Group members share that group's allowance. Hidden releases
still count. A smaller allowance never removes existing publications.

- Inline publication consumes one start in the same transaction as the write.
- An R2 reservation consumes one start, including when a later transfer fails.
  Completion rechecks count and storage without consuming a second start.
- A pending new name reserves one slot. Replacement reserves only positive
  growth so pending shrinkage cannot fund another upload prematurely.
- Rollback rechecks the restored package size. It transfers no new upload.
- The byte figure measures current logical packages and outstanding reservations.
  It excludes archived versions and transient deletion records. Existing R2
  limits on concurrent transfers, per-actor usage, object size and physical
  storage still apply, as do all manifest limits.

The same-origin JSON commands `allowance` and `set_allowance` use an explicit
`namespace`. The latter requires an administrator and a complete `limits`
object with nonnegative whole numbers in `apps`, `storageBytes` and
`uploadsPerMinute`. Set `limits` to `null` to restore defaults.
The private server returns `defaults`, `limits`, `usage`, `overridden`
and the UTC observation time. Public publishers can inspect only their
own and their groups' usage. Only the trusted curator can configure public
allowances. The public and private stores keep separate quota settings
and rolling upload counters.

## Admission and group membership

Each store initializes the visible catalog index in a transaction before
accepting writes. Publication checks that namespace's current metadata budget
(512 KiB, at most 64 KiB per manifest), including on rollback. The number of
other publishers' releases and their aggregate manifest bytes do not affect
that decision. Other package, upload and storage limits still apply.

**Groups** returns at most 40 grants at once, ordered by namespace and member.
Administrators can continue with **Next grants** or return to **First grants**.
The membership budget of 4,096 applies independently to each member's own
list of group namespaces. Adding a different member remains possible.
Transfer concurrency and physical storage limits remain in force across the service.
