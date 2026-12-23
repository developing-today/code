# Grade & GPA Calculator

Enter `needed 82 40 90` to solve a final exam: a student on 82% with 40% of the course grade still to come needs 102.0% on the final to finish at 90% — above 100%, so the app reports the target as out of reach. For a target of 86 the same student needs exactly 92.0%. (The issue's worked example pairs a 90% target with "about 92%"; the exact solve for 90 is 102.0, and 92.0 is the exact solve for an 86 target.)

Enter `gpa A 3 B 4` to compute a GPA from letter grades and credit hours: an A in a 3-credit course and a B in a 4-credit course give 24.0 quality points over 7 credits, a GPA of 3.43. Grades are A (4.0), B (3.0), C (2.0), D (1.0) and F (0.0); credits are whole numbers from 1 to 30. All arithmetic is exact fixed-point integer arithmetic, rounded once at display. Invalid entries leave the previous result intact.

## Hosts and checks

Use `example` to try it and `reset` to start over. Each host uses the same pure Roc program and requests no permissions. A host can save the snapshot string, which contains the original inputs in plain text.

Run these commands in the pinned ID build environment on a Fleet runner, starting in this app's directory.

```sh
roc test core/main.roc
bash program/build.sh
bash web/build.sh
bash stdio/build.sh
```

## Manifest metadata

`app.toml` declares `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, and `roc-ssh` at route `/grade-gpa-calc` with `default_surface = "semantic"`, `line_mode = true`, `purity = "pure"`, `permissions = []`, and `wasm_bundle = "web/grade-gpa-calc-web.wasm"`.
