# Roadmap: NixOS flake and infra

This file covers the NixOS flake (`flake.nix`, `lib/`, `nixos/`, `keys/`, `sops/`) and the manifests that run beside it (`infra/talos`, `infra/dns`, `apps/`).

The rows under Now and Next were filled on 2026-12-24 from open issues that no roadmap listed. The rest come from the repo's own notes and are ideas. How to read this file: [planning README](../README.md).

## Constraints that shape the work

- Hosts are declared in `nixos/hosts/default.nix` and each attribute names a directory under `nixos/`. Adding a capability usually means adding a directory and naming it there.
- Most inputs follow `nixpkgs-unstable`, because the `neededForBoot` patch in `patches/nixpkgs/` applies only to that tree. Do not re-follow inputs to a stable channel without checking the patch.
- The two real hosts are `nixos` and `amd`. `rebuild` scripts change a live machine and run only on those.

## Now

| Title                                                   | Status      | Intent                                                                                                                                 | Links          |
| ------------------------------------------------------- | ----------- | -------------------------------------------------------------------------------------------------------------------------------------- | -------------- |
| The laptop rebuilds itself, behind health gates         | in-progress | The machine follows main daily without a hand-run rebuild. It defers whenever a desktop session is logged in, so it has yet to switch. | #18338, #20473 |
| The laptop does not sleep on one bad battery reading    | in-progress | A single wrong sample took the machine away for 2 h 40 m on 2026-10-28.                                                                | #1687          |
| Fleet services survive a boot before Tailscale is ready | in-progress | The broker and the agent start when the address appears, instead of giving up. The last time cost about 20 hours.                      | #15533         |

## Next

| Title                                            | Status      | Intent                                                                                                                       | Links                                                               |
| ------------------------------------------------ | ----------- | ---------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------- |
| Infrastructure as code under Fleet               | in-progress | Cloudflare, DNS and the other live resources have remote state and are imported, and a plan that comes back empty proves it. | #28198                                                              |
| Laptop services converge from a verified release | in-progress | Services and timers on the laptop pull the release they should run and report which one they have.                           | #28199, #18340                                                      |
| Home Manager override ledger                     | in-progress | A temporary override is recorded, and the next build does not silently revert it.                                            | #18342                                                              |
| Name an owner for NixOS and infra work           | dropped     | Superseded: the work above is filed, and work here does not wait for a named owner.                                          | [FDR-0013](../../doc/decisions/FDR-0013-no-owner-decision-gates.md) |

## Later and ideas

These come from scratch notes in `TODO.md` and `doc/todo.md`. They are listed so they are not lost, and each needs a decision first.

| Title                                    | Status | Intent                                                                                                                                                               | Links                            |
| ---------------------------------------- | ------ | -------------------------------------------------------------------------------------------------------------------------------------------------------------------- | -------------------------------- |
| Impermanence review                      | idea   | The root `TODO.md` holds a commented impermanence setup (persisted machine-id, ssh host keys, rollback and sudo lectures). Decide what applies to `nixos` and `amd`. | [TODO.md](../../TODO.md)         |
| Automatic upgrades                       | idea   | A note points at the NixOS manual section on automatic upgrades.                                                                                                     | [TODO.md](../../TODO.md)         |
| Wireless backend                         | idea   | Compare iwd and wpa_supplicant.                                                                                                                                      | [TODO.md](../../TODO.md)         |
| Content-addressed derivations by default | idea   | A note links the NixOS call for testers.                                                                                                                             | [doc/TODO.md](../../doc/todo.md) |
| Mail service on Cloudflare Workers       | idea   | `nixos/services/id-mail` deploys a Worker through `idMailDeploy`. Its direction is not written down.                                                                 | `nixos/services/id-mail`         |
| Infra scripts to a documented workflow   | idea   | `infra/dns` is driven by many small shell wrappers around Terraform. A short runbook would help whoever runs them next.                                              | `infra/dns`                      |

## Done

Completed work is recorded in GitHub — see closed issues and merged PRs.
