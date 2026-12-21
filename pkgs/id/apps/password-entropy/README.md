# Password Entropy & Passphrase Estimator

Estimate how many bits of entropy a password or passphrase has, and how long trying every guess takes at a stated rate. `estimate 12 all` reads "12 characters from 94 symbols" and "Entropy: 78.7 bits", and a five-word passphrase from the 7,776-word list reads "Entropy: 64.6 bits".

Commands work the same on every host:

- `check <password>` measures a password by its length and the classes of characters it uses: lowercase, uppercase, digits, symbols and space. The password itself is never stored, shown or saved in a snapshot; only its length and classes are kept.
- `estimate 12 lower upper digits` sizes a password of that length drawn from those classes. `all` means lower, upper, digits and symbols.
- `phrase 5` draws 3 to 12 words from a seeded generator, and `seed 42` restarts it, so anyone with the seed can draw the same words. Roll real dice for a passphrase nobody can reproduce: `dice 16655` looks up the word for five dice.
- `rate 1000000` adds a guess rate to the two the app always shows: 1,000 guesses a second for an online attack and 10,000,000,000 for an offline one.
- `example`, `reset` and `help`.

Entropy assumes every character or word was picked at random, so a password a person makes up is usually much weaker than its figure. Times are for trying every guess, in years of 365.25 days. The app computes in whole numbers with 30 fractional bits, so every host gives the same figures. It makes no network requests.

The word list is the [EFF large wordlist](https://www.eff.org/dice) by the Electronic Frontier Foundation, under [CC BY 3.0 US](https://creativecommons.org/licenses/by/3.0/us/), copied from the fleet crate's copy in `pkgs/fleet/crates/fleet/src/generate/eff_large_wordlist.txt`.
