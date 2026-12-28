# Built-in graph publication

The private publisher supplies a first-party admission and a signed
namespace binding. The manifest may opt into built-in publication with
a platform object ID and a list of reusable art and code. Each shared
entry identifies its exact graph descriptor, author, license and kind.
These fields travel in the signed target. They do not grant access or
prove a license. Older manifest bytes retain their identities.

The authenticated host supplies the plan and classification for each
object. The direct manifest dependencies include the platform, source,
boot record and shared objects. The boot record in turn names a wire
bundle and its members. The graph's usual transitive checks cover the
rest of the source and any dynamic inputs. Authorizing a boot member
does not authorize source.

Use `builtInPublications(storage).promote(release, host, expected)`
with the current promoted binding or null for the first entry. A
different binding wins a race only if the old binding is still current
when the transaction appends the new row. The trusted host opens the
signed pack, rechecks access to source and replays each demo before
writing the closure. The independent verifier reopens the retained
objects. A missing asset or failed check leaves the previous row intact.

The private host calls `latest({ namespace, name }, host)` to resolve
the promoted target. A newer name binding can be staged independently.
Callers check `proof.current()` at use and disconnect the returned
release when finished. `open(release, host, { pinned: true })` accepts
an exact historical release with current authority. Withdrawal and
admission expiry still apply. SQL stores only pointers. This integration
adds no public endpoint or deployment configuration.
