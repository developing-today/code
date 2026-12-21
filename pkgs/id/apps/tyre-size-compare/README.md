# Tyre Size Comparator

Enter `compare` followed by width, aspect ratio and rim diameter for the current tyre, then the same for the new tyre, then a speed in km/h. For example, `compare 225 65 17 235 60 17 100` compares 225/65R17 (146.2 mm sidewall, 724.2 mm overall diameter) with 235/60R17 (141.0 mm sidewall, 713.8 mm diameter): the new tyre is 10.4 mm smaller, so at 100 km/h indicated the actual speed is 98.5 km/h, a −1.4% change.

Widths 100 to 400 mm, aspect ratios 20 to 90, rims 10 to 30 inches, speeds 1 to 300 km/h. All arithmetic is integer tenths of a millimetre. Invalid entries leave the previous comparison intact.

## Hosts and checks

Use `example` to try it and `reset` to start over. Each host uses the same pure Roc program and requests no permissions. A host can save the snapshot string, which contains the original inputs in plain text.

Run these commands in the pinned ID build environment on a Fleet runner, starting in this app's directory.

```sh
roc test core/main.roc
bash program/build.sh
bash web/build.sh
bash stdio/build.sh
```
