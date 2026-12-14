# Paper Comet

Fly a folded swallow through three passes before dusk. Every move travels one column east. **D** glides down one row, **S** dives down two and **W** spends a fold to climb one. You start with two folds. A climb at zero folds is ignored. Wait as long as you like between moves.

Aim for a thermal **^** to rise two rows immediately on arrival. Land on a perch **=** to recover exactly one fold, even if you already have two. Your remaining folds carry into the next pass. Hit a cliff **#** and the run ends. The only gap in each eastern ridge is a flag **>**. Chase **\*** for ten points apiece. Each flag earns 100 points and each unused fold is worth one.

Use `reset` to start over. The 39-byte maximum save holds the version and every accepted move. This is a single-player, fixed-course puzzle. The seed-zero route also works at every other seed. Fly one line per pass.

```
dddddwddddwd
dsdddwddddwd
dddwddsdwddd
```

Glide, fold or dive to take off. The swallow glides forward between inputs. Make your first move again to start the next pass. Use Pause to stop the clock or Step to advance a beat. In the terminal, enter `tick` for one idle beat.
