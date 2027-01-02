# Reuse the Mac switch controller

`just mac-switch --dry-run` and `just mac-switch --build-only --no-commit` use
the **same Python source** as Drewry's darwin-nix `./s`, not code's NixOS rebuild
implementation. The entire argv is forwarded without shell interpolation. The
source controller owns strict parsing, hostname selection, logs, nom output and
the build/activation privilege boundary. Linux `just switch` is unchanged.

Default source: `~/.config/nix`. For a review checkout:

```sh
DREWRY_NIX_SOURCE="/path/to/darwin-nix-review" \
  just mac-switch --dry-run --build-only
```

This minimal integration intentionally adds **no flake input or lock change**.
The existing dependency direction is:

`darwin-nix -> OpenChamber -> OpenCode -> code (mcpx-src)`.

A full code -> darwin-nix flake dependency would recurse. Instead the adapter
imports only the operator-selected local `scripts/darwin_switch.py`. It requires
the Python-switch darwin-nix change to be present in that checkout, and refuses
clearly if it is absent. This is a runtime source dependency, not a hermetically
pinned package or a second copy of the controller. A later packaging PR can use
darwin-nix's standalone `pkgs/darwin-switch/default.nix` from a pinned **non-flake**
source, supplying code's own `pkgs`; do not evaluate darwin-nix's parent flake.

v1 refuses Core/OpenChamber package changes and directs the operator to get a
**new reviewed deploy-controller packet**. It does not import/replay a consumed
campaign, touch the database, stop live agents, or attempt activation in this PR.
For all switch policy/skip flags and behavior changes, consult the source
checkout's `docs/darwin-switch.md`.

Verification: `python3 -I scripts/mac-switch.test.py` uses a fake source only.
No NixOS/Darwin activation, sudo, real token refresh, service stop or database
access is part of these tests. This is deliberately a small opt-in reuse PR;
packaged/pinned distribution and operational activation verification remain for
the follow-up owner.

## Related

- [Fleet Schedule Registry](../fleet-schedule-registry.md) — canonical inventory of fleet schedules, including Surface 5 (Mac launchd jobs defined in `dezren39/darwin-nix`).
