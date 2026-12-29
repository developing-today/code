# Catalogue

The catalogue chapter: things outside mcpx itself — MCP servers, registries,
resources, URLs and projects — and why each one is here.

- **Source** this directory, one page per section: `servers.md`,
  `registries.md`, `resources.md`, `urls.md`, `projects.md`.
- **Generated or written: C.** The list is hand-written — it says _which_
  servers, registries, resources, URLs and projects are in the catalogue and
  _why_; the facts per server are captured into a committed snapshot by a
  refresh script. Nothing at docs build time starts a server or calls the
  network.
- **First entries** are the seven servers configured on this machine —
  `codebase-memory`, `codedb`, `fff`, `fff-nix`, `fff-worktree`,
  `chrome-devtools` (the `session`-mode case) and `context7` — plus the
  official registry `registry.modelcontextprotocol.io`, the recorded
  rejection (HAPI), and the projects list from #1867.

The structure is recorded in `docs/compendium.md` ("The catalogue chapter");
the section pages are seeded by the follow-up task. Approach A (hand-written
entries only) and B (mirror `mcpx registry search`) stay rejected for the
reasons on #1867.

## Scheduled verification & fleet registry

- **Docs CI workflow:** [`.github/workflows/mcpx-docs.yml`](../../../../.github/workflows/mcpx-docs.yml) runs on a daily `17 7 * * *` (`07:17 UTC`) schedule and `workflow_dispatch` (`10–30 min` per-job timeouts).
- **Fleet schedule registry:** Indexed under Surface 4 in [`doc/fleet-schedule-registry.md`](../../../../doc/fleet-schedule-registry.md).
