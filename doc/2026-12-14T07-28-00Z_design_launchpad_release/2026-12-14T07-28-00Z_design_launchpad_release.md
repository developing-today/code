# Launchpad release and Android updates

Drew wants a release in developing-today/code to deliver the public Workers, offline catalog and installable APK, and an installed app to discover and apply the next release.

## Design

Use one browser build for the live Launchpad, the Explorer Worker and the Android offline player. Keep existing automatic web deployments. Scope Android publication to stable Launchpad versions so the many other releases in this monorepo cannot start an app update. Check the exact release commit, catalog and live version before announcing an update. Require increasing Android version codes and use the shared, pinned Fleet certificate. Build unsigned inputs in isolation from the signing key.

Publish one installable APK per version plus checksums and machine-readable metadata. Keep a small independent latest.json at a fixed GitHub Releases address for Android, advancing it after the versioned assets have been verified. Keep credentials, signing material and debug builds out of the public files. A retry should recover an interrupted upload without replacing an already published build or downgrading the channel.

Offer a manual check and optional daily checks when opening the launcher. A network failure must leave offline games available. Restrict downloads to the project release location. Verify the bytes, package, version and signer before handing the file to Android for user confirmation. Keep release, debug and preview installs isolated.

**Verified when** the browser release build finishes, the Workers serve the intended version, the release metadata identifies the signed APK and its byte count and digest, and Android tests cover invalid manifests, wrong certificates and rollback. A phone upgrade from this first updater build needs a later version for a full device check.
