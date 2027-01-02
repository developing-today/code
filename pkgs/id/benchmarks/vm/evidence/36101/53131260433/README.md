# LIKO-12 Scout save version 2

[Run 53131260433](https://github.com/developing-today/code/actions/runs/53131260433) measured checkout `980e722fbb7c6cd4f148221152becb72fdbfadf2`. These are the unchanged `vm-adapters/adapters.json` files from its two archives. Verify the extracted bytes with `sha256sum --check --strict SHA256SUMS` here.

| Hosted runner | Source job | Artifact | ZIP SHA-256 |
| --- | --- | --- | --- |
| ARM64 0x41/0xd49 | [164528072901](https://github.com/developing-today/code/actions/runs/53131260433/job/164528072901) | 18399065862 | `5acb5ed4355d5bb672156f31e48491920bc9a7c8c66e14e179f19b7704d3c8bd` |
| AMD EPYC 7763 | [164528073237](https://github.com/developing-today/code/actions/runs/53131260433/job/164528073237) | 18399200117 | `33f69bc0f43daf9bc60a1187382169e97f949280dcdb9e66a6e13b4bb0b79222` |

Only the two `adapter-liko12` records become references. Both ran three repetitions of 120 ticks with no omissions. The v2 save envelope includes callback state, so its restored digest differs from v1. The original measurements remain available to compare older builds. Keep the two versions and the two CPU models separate.

The x86-64 workflow **failed** the independent Game Boy p95 check. That failure remains visible in the original suite and is tracked by #36101 X.281. It does not supply a new Game Boy baseline. These hosted results do not cover physical devices.
