# Native private document lineage

#32464 requires navigation between all document forks. The owner can
review two exact signed heads but currently has to find them outside the
CLI. Provide a private, read-only document history command. Require an
independent owner key, editor build and historical grant. Verify the
entire bounded signed revision index in one store view. Never select a
winner or return a partial graph when evidence is missing.

Use the same catalog identity as Explorer for unmerged revisions and
the authenticated catalog target for a recorded merge. Present parent
order, common base, chosen resolutions and changelog position without
printing document content. Separate verification of the editor fold
continues to require the original signed record and approved editor.

**Verified when** the real CLI lists both offline tips and matching
Explorer IDs before the Chromium merge and lists only the signed new
head with its two preserved parents and changelog position afterward.
A missing witness, hidden head, unsigned revision or wrong authorization
must withhold the listing.
