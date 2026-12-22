# Make a cabinet in five minutes

S1.3 · #27664. Use Node 24 and Python 3 in a working copy of the repository. Start at its root. The starter itself needs only Node. Install the project dependencies for the wider test suite.

```sh
cd pkgs/id-explorer
npm install
node super/new-cabinet.mjs my-slug
node --test super/my-slug/game.test.mjs
python3 -m http.server 8000 --bind 127.0.0.1 --directory super
```

Open [Moonmail](http://127.0.0.1:8000/my-slug/) on that computer. Use a narrow phone viewport to check the tap controls. The server stays on loopback. Stop it with Ctrl+C. Choose another lowercase slug to start a second cabinet. The generator rejects existing folders and paths outside its own directory.

1. Start a round. Tap the lane under the letter or press 1, 2 or 3. Twelve letters in a row earn 78 points. A miss breaks the streak.
2. Pause, select Rush and press Next tick. The letter advances once. Resume or restart the same route. At the end, Replay shows the recorded inputs and pauses at their original times. Close replay to play again.
3. Open Personal records. Choose Save future results and Add last round to keep that score. The asterisk marks local practice. Saving is optional and scoped to this slug and browser origin. Clear records removes saved scores. The latest replay remains in memory until reload or another finish. No score is public and nothing uploads.

## Make it yours

Edit the five files inside `super/my-slug/`. Change colors in `style.css` and the mail symbol in `index.html` and `play.mjs`. For a first rule change in `game.mjs`, replace `s.points+=s.streak` with `if(s.streak)s.points+=2`, change the build to `moonmail-2` and replace both expected 78s in `game.test.mjs` with 24. Rerun the test. Keep clocks, DOM access and randomness outside the reducer. Add every control to `validInput` and pass it through `run.input`. Pass every pace change through `run.settings`. See [run recording](sdk.md) and [personal boards](boards.md).

Each practice session stops at 4,096 recorded events plus its closing frame to bound repeated restarts. A normal round uses 192 Orbit ticks or 96 Rush ticks. A session interrupted by the cap earns no score. The generated test verifies the final score, single steps, restart, settings, replay, opt-in storage and tamper rejection.

## Fleet and publication

On a Fleet Node 24 runner, check out the pushed revision and run the following from the repository root.

```sh
cd pkgs/id-explorer
npm install
node --test super/new-cabinet.test.mjs
npm run test:super
```

The generator test builds in a disposable directory and runs the generated test against the real SDK and boards. A checked-in custom game also needs an explicit `node --test super/my-slug/game.test.mjs` because the suite matches only top-level Super tests. Browser play still needs a separate check.

Generation never edits the hotel, catalog, service worker or production asset list. Before publishing, review the game code and adapt the host controls and storage to the active profile. Follow the [integration guide](guide.md) for explicit registration, cache and release checks. Keep the generator, tests and unreviewed code out of production.
