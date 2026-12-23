# Body Metrics Calculator

Enter `bmi 70 175` for weight in kilograms and height in centimetres: 70 / 1.75^2 = 22.857, displayed as BMI 22.9, in the healthy range (18.5 to 24.9). Enter `bmr m 70 175 30` for a Mifflin-St Jeor basal metabolic rate: for a 30-year-old man at 70 kg and 175 cm the steps are 10 x 70 + 6.25 x 175 - 5 x 30 + 5 = 1648.75, displayed 1649 kcal/day; the women's constant (-161 instead of +5) gives 1482.75, displayed 1483. Enter `tdee m 70 175 30 moderate` to multiply the BMR by an activity factor (sedentary 1.2, light 1.375, moderate 1.55, active 1.725, athlete 1.9): 1648.75 x 1.55 = 2555.6, displayed 2556 kcal/day.

Every result carries the caveat in plain language: these are population estimates, not medical advice. All arithmetic is exact integer arithmetic (tenths of a kilogram, hundredths of a kilocalorie), rounded once at display. Invalid entries leave the previous result intact.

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

`app.toml` declares `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, and `roc-ssh` at route `/body-metrics-calc` with `default_surface = "semantic"`, `line_mode = true`, `purity = "pure"`, `permissions = []`, and `wasm_bundle = "web/body-metrics-calc-web.wasm"`.
