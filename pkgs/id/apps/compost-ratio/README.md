# Compost Ratio Calculator

Enter `mix` followed by material and volume-parts pairs to estimate a pile's combined carbon-to-nitrogen ratio. For example, `mix grass 2 leaves 1` mixes two parts of grass clippings (about 19:1) with one part of dry leaves (about 60:1) and reports a combined ratio of 32.7:1 — inside the ideal 25:1 to 35:1 band for hot composting, near the classic 30:1 target.

Materials and their typical published ratios: grass 19:1, leaves 60:1, straw 80:1, coffee 20:1, scraps 15:1, manure 15:1, wood 400:1 and cardboard 350:1. Parts are whole numbers from 1 to 100 per material. The combined ratio is the volume-weighted mean of the material ratios; the app also reports total volume and moisture guidance. Invalid entries leave the previous estimate intact.

## Hosts and checks

Use `example` to try it and `reset` to start over. Each host uses the same pure Roc program and requests no permissions. A host can save the snapshot string, which contains the original inputs in plain text.

Run these commands in the pinned ID build environment on a Fleet runner, starting in this app's directory.

```sh
roc test core/main.roc
bash program/build.sh
bash web/build.sh
bash stdio/build.sh
```
