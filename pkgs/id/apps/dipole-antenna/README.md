# Dipole and Antenna Length Calculator

Enter `dipole 146 95` to size a half-wave dipole for 146 MHz wire with a velocity factor of 0.95: the free-space half wave (from c = 299792458 m/s) is shortened by the velocity factor to 975 mm total, 487 mm per leg, in whole millimetres. Enter `quarter 146 95` for a quarter-wave vertical element (487 mm) and `folded 146 95` for a folded dipole, which keeps the dipole dimensions and raises the feedpoint to about 300 ohm.

The frequency is whole MHz above 0 and the velocity factor is a whole percent from 1 to 100. Invalid entries leave the previous sizing intact.

## Hosts and checks

Use `example` to try it and `reset` to start over. Each host uses the same pure Roc program and requests no permissions. A host can save the snapshot string, which contains the original inputs in plain text.

Run these commands in the pinned ID build environment on a Fleet runner, starting in this app's directory.

```sh
roc test core/main.roc
bash program/build.sh
bash web/build.sh
bash stdio/build.sh
```
