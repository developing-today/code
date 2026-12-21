# Race Pace & Split Calculator

Enter `pace` followed by a finish time and a distance in kilometres to see the target pace and every cumulative kilometre split. For example, `pace 50:00 10` reports a 5:00/km target pace and lists all 10 kilometre splits (5:00, 10:00, …, 50:00), summing exactly to 50:00. Enter `predict` followed by a finish time and two distances for an even-pace prediction between race distances: `predict 50:00 10 20` predicts 1:40:00 for 20 km at the same 5:00/km pace.

Finish times are `minutes:seconds` (`50:00`) or `hours:minutes:seconds` (`1:30:00`); distances are whole kilometres from 1 to 200. When a finish time does not divide evenly across the distance, the first splits are one second longer, so the splits still sum exactly to the finish time. Invalid entries are a typed error in the panel and leave the previous result intact.

## Hosts and checks

Use `example` to try it and `reset` to start over. Each host uses the same pure Roc program and requests no permissions. A host can save the snapshot string, which restates the current calculation as a `pace` command in plain form.

Workspace commands (powered by `id-utility-kit`): `preset save <name>`, `preset load <name>`, `preset del <name>`, `presets`, `history`, `history clear`, `pin a`, `pin b`, `compare`, `undo`, `redo`, and `export csv|md|json|graph`.

Run these commands in the pinned ID build environment on a Fleet runner, starting in this app's directory.

```sh
roc test core/main.roc
bash program/build.sh
bash web/build.sh
bash stdio/build.sh
```
