# Graph exchange in Explorer and on a shared bucket

A user should be able to build a collection, mark a relationship, send references first
and fill in only the files a recipient needs. Keep the ID graph pack v1 wire representation.
Add an Explorer editor operating on local files, with navigable links and separate reference
and complete exports. Support shared filesystem and optional S3-compatible object storage
for CLI transfers with a pinned manifest, verified incremental materialization and no
remote listing. Do not provision cloud resources or automatically publish private files.

Verified when CLI and browser round-trip one another's packs, damaged payloads do not
enter a collection, and repeated synchronization requests skip verified local data.
Exercise the user flow with desktop and phone browser viewports. Keep existing sign-in.
