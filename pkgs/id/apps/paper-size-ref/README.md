# Paper, Photo & Ring Size Reference

Enter `paper A4` for paper dimensions: A4 is 210 × 297 mm, which is 8.27 × 11.69 in. The paper table covers the ISO 216 A series (A0–A6) and the North American sheets (`letter`, `legal`, `tabloid`) at their exact inch definitions, so letter converts to exactly 8.50 × 11.00 in. Enter `photo 4x6` for standard print sizes (4x6, 5x7, 8x10), shown in inches and millimetres. Enter `ring 7` for a ring size: US 7 is 54.4 mm in circumference, 17.3 mm inside diameter, EU size 54.

Inch values are computed from the millimetre dimensions (inches = mm / 25.4) in exact integer arithmetic, rounded once at display. Ring circumference follows the standard US sizing progression (about 2.55 mm per size, anchored at US 7 = 54.4 mm). This is a size reference only; comparing a specific image's print layout and crop lives in `print-fit`. Invalid entries leave the previous result intact.

## Hosts and checks

Use `example` to try it and `reset` to start over. Each host uses the same pure Roc program (`purity = "pure"`, `permissions = []`) across all eight declared platforms (`roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`) on the `semantic` default surface (`line_mode = true`, browser bundle `web/paper-size-ref-web.wasm`). A host can save the snapshot string, which contains the original inputs in plain text.

Run these commands in the pinned ID build environment on a Fleet runner, starting in this app's directory.

```sh
roc test core/main.roc
bash program/build.sh
bash web/build.sh
bash stdio/build.sh
```
