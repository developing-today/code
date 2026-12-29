# Review private document forks from id

The native graph reader can print a single pinned ProseMirror document. Its text merger cannot compare two signed document branches using the [document transforms](../../pkgs/id/web/src/collab-graph-merge.ts) required by [#32464](https://github.com/developing-today/code/issues/32464) and [#32509](https://github.com/developing-today/code/issues/32509).

Use the same local namespace collection and caller-supplied owner key as document reads. Require both ordered heads and independent editor and authority pins. Read the actual verified divergence from id-store. A local review tool can feed that exact projection to the existing editor and present both changes, any step conflicts and a resolved preview. Refuse an ambiguous base, incompatible input, unexpected historical authority or stale choice. A group needs a separate membership check. Do not open a network service, write a head, bind a name or give a guest an executable path.

## Verified when

Test the real id command against signed offline edits. Exercise clean and overlapping branches, the wrong owner, build and grant, bad heads, failed transform checks, exact conflict choices and unchanged stored heads. Check the existing Explorer path and the native review against the same engine on Fleet.
