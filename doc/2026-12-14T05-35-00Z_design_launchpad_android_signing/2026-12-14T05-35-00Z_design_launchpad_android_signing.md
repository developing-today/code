# Launchpad on the developing.today signing identity

Release installs as `today.developing.id.launchpad`. Debug adds `.debug` and optional named previews add `.slot.<name>` to debug only. Each has independent Android storage. There is no upgrade or device-key migration from the former packages.

## Build and signing boundary

Fleet compiles unsigned APK inputs. Both build types explicitly clear Android's implicit signing configuration. A single signing step runs on the trusted host for regular builds and for Fleet outputs. It requires the four shared `android-signing.*` vault entries and the existing openchamber alias. It checks the package, debuggability and certificate before publishing an APK. Missing credentials or a mismatched certificate stop delivery. Keep private material and passwords out of Git, artifacts, the runner and command arguments.

## Google

Pin the project's web audience in Credential Manager. The Worker supplies a one-use challenge, and the app refuses a different audience. Google binds Android registrations to each package and the shared signing certificate. An Android presenter may differ from the token audience. Keep the exact web audience, signature, issuer, expiry and nonce checks in the Worker. No Android OAuth client identifiers belong in source or the APK.

## Verified when

Read the compiled manifests of release, debug and a named debug preview. Confirm the release package is unchanged with a slot selected. Verify each signature with Android SDK apksigner and require the single SHA-1 fingerprint `AF:F4:03:EB:E3:1A:9F:69:55:FB:AE:EE:85:11:E2:92:19:23:D8:FB`. Run Launchpad's Android unit tests, Worker tests and browser sign-in, account and private save flows. A device with a registered Google account is still required to confirm the production account picker.
