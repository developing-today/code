# Release identity and save locations for ID Launchpad on Android

The launcher must say **ID Launchpad** across release and debug variants.
A debug slot separates app data for development. It is an implementation
detail and stays out of the icon label. The launcher activity inherits the
application label from one unqualified Android resource.

The original debug package and several temporary slots have circulated with
different signing certificates, including the Touch preview from
[Fleet run 49070965492](https://github.com/dezren39/fleet/actions/runs/49070965492).
Reserve `org.developingtoday.id.launchpad.app` for signed releases so an
existing preview can remain installed for data recovery. Keep the Java
namespace, approval flow, provider checks and debug package IDs unchanged.
Produce an unsigned release on Fleet. Sign it with the same durable key on
each release and increase the version code. Keep signing material outside
the repository, CI outputs and runner caches.

A new package cannot adopt a preview's WebView databases or device key.
Keep the preview installed while linking its device ID or exporting files.
Check that the new installation can open the intended data before retiring
the preview. Account pairing is per application and keeps its browser
handoff. Device IDs remain separate unless the user links them.

Make **Live** the first choice for installed modules from both the native
directory and graph. It opens the trusted hosted edition inside Launchpad,
which shares storage and authentication with Sprite Studio and account
management. An explicit **Offline** choice preserves the isolated bundled
player and clearly labels its device-only saves. Never turn a network error
into an implicit switch of save locations. Public rooms and publisher review
pages keep their existing routing and trust boundaries.

## Verification

Verified when Android build tools report ID Launchpad on both a debug
slot and the release, only the release has the reserved package ID, and
the signed artifact verifies against the intended release certificate.
The JVM route tests must show the same primary hosted URL whether or not
a module is installed and offer the secondary player only for eligible
single-shard first-party modules. Check a signed build on a device by
opening a saved sprite through Live and then reopening Offline with no
network. Neither path should erase the other player's saves.
