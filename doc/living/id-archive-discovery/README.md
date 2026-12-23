# Archive discovery is not replay or access

Decision for the Memento research in
[#27645](https://github.com/developing-today/code/issues/27645), using the
[RFC 7089 supplement](../../20261218090404_research_supplement-rfc7089-http-memento-time-based-access/README.md).

An archive index can map a requested time to an eligible retained version.
A selected version can have immutable bytes and a stable content identity.
These are different resources with different cache rules. In particular,
the requested time is not proof that a capture exists at that time. Any
future display should show the actual archived time and the selected revision.

ID's current [local world replay command](../../../pkgs/id/book/reference/cli-worlds-admin.md)
takes explicit module, fixture and seed inputs. Reproducing a transition
from those inputs does not select a hosted capture, attest wall-clock time
or grant access to a historical world. Likewise a current world preflight
manifest is metadata about a known world, not a time selector.

**Defer a network TimeGate.** First establish one real archive reader with
stable per-version identity, explicit retention, and current policy checks
for listing and fetching. Then test two retained public versions separated
by a gap plus a private and a withdrawn version. An in-gap request must
report the actual chosen public capture or absence, never silently use the
live head. A withdrawn version must not be advertised as a current option;
a private version must not leak through the header, choice of timestamp
or count exposed to an unauthorized reader. An immutable byte identity
does not give an intermediary permission to cache access-controlled data.

No history URLs or archive retention rules change here.
