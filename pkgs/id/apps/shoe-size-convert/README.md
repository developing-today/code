# Shoe & Clothing Size Converter

Enter `shoe men 9` to convert a US men's shoe size: US men's 9 is UK 8.5, EU 42.5 and JP 27.0 cm. Enter `shoe women 8` for women's sizes: US women's 8 is UK 6.0, EU 39.0 and JP 24.5 cm. Sizes are entered in half-size steps. Enter `clothing M` for letter sizes: M is US M, UK M, EU 48 and JP L (letters S, M, L, XL and XXL are covered).

The conversions use the standard published table anchors, exact in tenths of a size: men's UK = US − 0.5, EU = US + 33.5, JP = US + 18.0 cm; women's UK = US − 2.0, EU = US + 31.0, JP = US + 16.5 cm. This app carries apparel size tables only; physical-unit conversion with dimension checking lives in `calc-units-fx`. Invalid entries leave the previous result intact.

## Hosts and checks

Use `example` to try it and `reset` to start over. Each host uses the same pure Roc program and requests no permissions. A host can save the snapshot string, which contains the original inputs in plain text.

Run these commands in the pinned ID build environment on a Fleet runner, starting in this app's directory.

```sh
roc test core/main.roc
bash program/build.sh
bash web/build.sh
bash stdio/build.sh
```
