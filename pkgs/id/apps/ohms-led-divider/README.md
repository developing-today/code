# Ohm, LED and Voltage-Divider Calculator

Enter `led 5000 2000 20` to size a series LED resistor: a 5000 mV supply and a 2000 mV LED forward drop at 20 mA leave 3000 mV across the resistor, so it is 150 ohm dissipating 60 mW, and the panel names a rating with at least twice that power. Enter `divider 9000 10000 10000` for a voltage divider: a 10k/10k pair halves 9000 mV to 4500 mV (4.5 V) with a 5000 ohm equivalent resistance. The Ohm's-law trio works in the same units: `current 5000 1000` (mV and ohm give mA), `voltage 20 150` (mA and ohm give mV), and `resistance 5000 20` (mV and mA give ohm).

All inputs are whole millivolts, milliamps and ohms, so every result is exact integer arithmetic. A supply that does not exceed the LED forward voltage, or a zero current or resistance where one is divided by, is a typed error and leaves the previous result intact.

## Hosts and checks

Use `example` to try it and `reset` to start over. Each host uses the same pure Roc program and requests no permissions. A host can save the snapshot string, which contains the original inputs in plain text.

Run these commands in the pinned ID build environment on a Fleet runner, starting in this app's directory.

```sh
roc test core/main.roc
bash program/build.sh
bash web/build.sh
bash stdio/build.sh
```
