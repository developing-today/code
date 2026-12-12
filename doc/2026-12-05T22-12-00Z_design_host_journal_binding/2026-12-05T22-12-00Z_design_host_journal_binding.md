# Host catalog/journal binding consistency (#3898)

Use the optional catalog jurisdiction from #20263 as the explicit input to the existing locked partition journal opener. Standalone `open_in_root` loads an existing catalog; supervisor replay uses its already loaded catalog. A matching assigned journal replays; a conflicting or legacy journal refuses an assigned catalog. An unassigned catalog retains legacy opening, which already refuses partition sidecars. Missing catalogs retain unassigned behavior; malformed catalogs fail closed.

Do not infer assignments from world names, directories or sidecars. This does not migrate existing journals, add partition-qualified directories, authenticate callers, enable guests, or enforce shards. Journal locking remains the authority for binding validation; the catalog is not a concurrent-writer CAS. Supervisor recovery may still read `journal_facts` before replay and record failure metadata; this slice prevents mismatched replay and mutation, not every preliminary read. Failed opens must leave journal and ancillary world files unchanged.

Verified when: the existing `partitioned_host_storage` suite checks the catalog/journal cross product through standalone open, supervisor start and live restart, including unchanged durable world files on refusal. The narrow Cargo suite is dispatched remotely; a queued dispatch is not passing evidence.
