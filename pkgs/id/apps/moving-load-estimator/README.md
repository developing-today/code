# Moving Load Estimator

List what each room holds and get the volume of the move, the van or truck size that carries it, and a packing checklist. Every command works the same on the web, in stdio and as a program.

- `add bedroom medium 6` adds six medium boxes to the bedroom. Items are box sizes (`small`, `medium`, `large`, `wardrobe-box`), furniture by name (enter `items` for the list), or any piece written as its size in whole centimetres, such as `200x90x85` or `200x90x85cm`, from 1 to 300 a side. The count defaults to 1.
- `remove bedroom medium 2` takes two away, and `remove bedroom` drops the room.
- `room bedroom` lists one room line by line; `load` goes back to the whole move.
- `units ft` shows cubic feet first, `units m` cubic metres. `clear` empties the list and keeps the units. `example`, `help` and `reset` work across hosts.

## Challenge

`challenge` starts a six-round arcade game built from the estimator's own math: box volumes in hundredths of a cubic metre, tape rolls, 25% headroom, a sofa in tenths of a cubic foot, truck loads, and the worked-example bedroom. Answer with a bare whole number or `answer <n>`; correct answers earn 100–350 points plus a streak bonus, wrong answers cost 50 points and one of three lives (with a DANGER warning on the last life), and `hint` costs 30 points once per round for the formula and an answer range. `next` advances after answering, and after game over it starts a harder run with the quantities scaled up. Four or more wins out of six wins the game, graded S–F. The view always shows the goal/score line and a `[Challenge] [Hint] [Next] [Help] [Reset]` button row; the calculator keeps working during and after a game, and snapshots carry a game in progress while older snapshots restore with no challenge.

## Worked example

`example` lists two rooms:

| Room    | Items                                                                                                          | Volume                                                |
| ------- | -------------------------------------------------------------------------------------------------------------- | ----------------------------------------------------- |
| bedroom | double bed 140×200×50, wardrobe 100×60×200, dresser 120×50×80, 6 medium boxes 50×40×40, 4 small boxes 40×30×30 | 1.4 + 1.2 + 0.48 + 0.48 + 0.144 = 3.704 m³            |
| kitchen | fridge 60×65×180, washer 60×60×85, dining table 160×90×75, 4 chairs 45×50×90, 8 medium boxes, 6 small boxes    | 0.702 + 0.306 + 1.08 + 0.81 + 0.64 + 0.216 = 3.754 m³ |

That is 7.458 m³, shown as 7.46 m³ or 263.4 ft³, in 24 boxes and 10 pieces. With a quarter in hand it needs 9.3225 m³: more than a medium van's 7 m³ and within a large van's 12 m³, so the estimate recommends a large van. The checklist asks for 10 small and 14 medium boxes, 3 rolls of tape and wrapping for 10 pieces.

## How it estimates

Each item's volume is its outer width × depth × height. Furniture sizes are typical outer sizes and boxes are common moving box sizes; measure anything unusual and add it by size. Loads never pack perfectly, so the recommendation is the smallest class whose load space holds the total with 25% to spare, filling at most four fifths of it:

| Class           | Load space |
| --------------- | ---------- |
| small van       | 4 m³       |
| medium van      | 7 m³       |
| large van       | 12 m³      |
| luton van       | 20 m³      |
| 7.5-tonne truck | 35 m³      |

Past 28 m³ it gives the number of 7.5-tonne truck loads. Load spaces vary by model, so check the hire company's figure before booking. The checklist counts one roll of tape per 8 boxes.

All arithmetic is in whole cubic centimetres. Cubic metres are shown to two decimals and cubic feet to one, each rounded half up from the exact figure; a cubic foot is 28316.846592 cm³. Up to 12 rooms, 40 different items and 999 of any item in a room keep the panel readable. Invalid input explains itself and leaves the list as it was. It makes no network requests.

## Platforms and build

`app.toml` declares `[app]` (`id = "moving-load-estimator"`, `version = "0.1.0"`, `primary_genre = "calculator"`, `genres = ["calculator", "everyday-tool"]`), `[program]` (`kind = "roc-world"`, `source = "program/"`), `[interfaces.web]` (`mode = "adapter"`, `route = "/moving-load-estimator"`), and `[platforms]` (`roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, and `roc-ssh` with `default_surface = "semantic"`, `line_mode = true`, `purity = "pure"`, `permissions = []`, and `wasm_bundle = "web/moving-load-estimator-web.wasm"`). In `core/App.roc`, `wants = |_model| "{}"` and 65 inline `expect` checks verify the volume math, vehicle classes, checklists, and the challenge game.

From this app's directory inside the `pkgs/id` Nix development shell:

```sh
roc test core/main.roc
bash program/build.sh
bash web/build.sh
bash stdio/build.sh
node test-web.mjs
```
