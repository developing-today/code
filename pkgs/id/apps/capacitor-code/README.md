# Capacitor and Inductor Code Decoder

Enter `cap 104K` to decode a three-digit capacitor code: the first two digits are the mantissa and the third is the power-of-ten multiplier in picofarads, so 104 is 10 x 10^4 pF = 100 nF, and the trailing letter is the EIA tolerance (K = +/-10%, J = +/-5%, F = +/-1%, G = +/-2%, M = +/-20%, Z = +80%/-20%). Enter `ind 221` to decode an inductor code the same way in microhenries: 221 is 22 x 10^1 = 220 uH.

Codes are exactly three digits plus one optional tolerance letter. Invalid entries leave the previous decoding intact.

## Hosts and checks

Use `example` to try it and `reset` to start over. Each host uses the same pure Roc program and requests no permissions. A host can save the snapshot string, which contains the original inputs in plain text.

Run these commands in the pinned ID build environment on a Fleet runner, starting in this app's directory.

```sh
roc test core/main.roc
bash program/build.sh
bash web/build.sh
bash stdio/build.sh
```
