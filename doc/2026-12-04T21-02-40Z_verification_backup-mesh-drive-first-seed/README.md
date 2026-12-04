# First R2-to-Drive seed measurement

**Issue:** [#13457](https://github.com/developing-today/code/issues/13457)  
**Attempt:** 2026-12-04, one-shot user service `turso-mesh-drive-seed-13457-20261204.service`  
**Code:** merged one-shot copier from PR #19823 at `3dd58057a3f88a5711e58ae07e13adbbba3cd915`  
**Result:** failed the exact snapshot-set oracle; preserve the Drive repository and investigate its identity before another copy.

## Repositories and pre-copy sets

The runner reads repository locations through the environment variables `TURSO_MESH_R2_REPOSITORY` (or its supported fallback `TURSO_MESH_RESTIC_REPOSITORY`) and `TURSO_MESH_DRIVE_REPOSITORY`. Their values are omitted here; no credential values were printed.

The pre-copy read recorded six R2 snapshots and an empty Drive snapshot set. R2 logical size was **549,047,494 bytes**. The R2 IDs recorded before the copy were:

- `0d878c448253eb1f52c5d0f55493bfec679f2875f8c672852a5d9f52169e7530`
- `1ed4b4130ec9a01ba6501d03bcd403ecd1f7999e768320fa3fb4b4d48df0478b`
- `21a980e6026a6d3afdf2b693fb63c3624aef9c920b5d7f0d40fc9e4c00e183d1`
- `63d28dc541ee474c2bd39b70a8d5f1eb7a1f1425e020f405a8b013c3e4635fa0`
- `c91252e1d9f0c04348c9669710ab882307397b1ce8dafe00dffdc87fe0509f63`
- `f8d419425bea1b98a9301377114dff11f6bb9697ea3d9d75568a3406647edd49`

## Copy and verification result

The user service ran from **2026-12-04 21:16:58 UTC** to **21:26:16 UTC**, for **558 seconds** (9 minutes 18 seconds). Its journal records the one-shot command exit code as 1. The copier re-read R2 after the copy; because the failure was `drive: snapshot set diverged` rather than an R2-change error, the R2 set was unchanged.

The Drive post-copy set contained these six IDs, all absent from the recorded R2 set:

- `00770d3241ea65a33aefc8be54b5221b3e9288592d290c64f4a5b2a21da3bcf7`
- `16afb4c1b3162f0fc422fc046bf983cf7689a287e8ac6b008c44e4769353c131`
- `67defd5707f8908715ebcf00d23d0f1cd5cae3328d396faa2fc3cd7100b13624`
- `7b017298061f562b8fe9962f7b66db2ce76007d335eab80674c271163bdc8598`
- `88aa979ea66ab7ddd6ca46e967220966a0012c169eb62109b48fb3e05a5abd46`
- `c3bc3801ec79e38b8ab87a24ad2eb3ce606dc39bd3802c7da6b95662ca091d0c`

Thus the post-copy verification found all six R2 IDs missing from Drive and six nonmatching IDs in Drive. The copy did not satisfy exact-set equality. The service invoked no `forget` or `prune`; no recurring timer or laptop replication leg was started or changed.

## Resume condition

Before another copy, determine why the configured Drive repository yields these six non-R2 IDs despite the pre-copy empty-set read. Confirm the dedicated target through `TURSO_MESH_DRIVE_REPOSITORY` by variable name, preserve the observed Drive IDs, and retry only after the destination identity is resolved. Do not prune or forget the extra IDs as part of this measurement.

**Verification:** systemd user journal for `turso-mesh-drive-seed-13457-20261204.service`, 2026-12-04. No code changed, so no test run was needed.
