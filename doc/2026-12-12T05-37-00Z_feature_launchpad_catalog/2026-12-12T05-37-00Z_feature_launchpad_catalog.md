# Launchpad catalog, publishing and identity

Extend Launchpad to the full packaged ID app inventory and available platform implementations. Build the web targets in the release job, run browser-capable code with the existing Roc host, and preserve truthful launch paths for service and native platforms. Keep untrusted release bytes outside the trusted runtime. Store large packages in private R2 and publish the pointer only after upload. Add user sign-in on an isolated store origin, preserving the existing private Explorer and its admin catalog.

**Verified when** a remote build compares the catalog to packaged manifests, exercises the launcher and each compiled app, and tests independent publishers, group grants and R2 downloads in a Worker runtime. Production release evidence includes the deployment and read-only HTTP checks.
