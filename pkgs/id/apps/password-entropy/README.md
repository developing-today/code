# Password Entropy

Estimate how hard a password or passphrase is to guess. A 12-character
password picked at random from all 94 printable ASCII symbols has about
78.7 bits of entropy; a 5-word passphrase from a 7,776-word list has about
64.6 bits (#26183).

## Commands

| Command                  | Result                                                                                |
| ------------------------ | ------------------------------------------------------------------------------------- |
| `check <password>`       | Length and character classes (lowercase, uppercase, digits, symbols) and the entropy  |
| `shape <length> <luds>`  | The same estimate from a length and class letters, without typing the password        |
| `random <pool> <length>` | A random string of `length` symbols from a pool of `pool`                             |
| `phrase <words> [seed]`  | A passphrase of 1 to 20 words from the bundled list, the same words for the same seed |
| `word <five dice>`       | The list word for a roll of five dice, such as `word 35214`                           |

`example`, `help` and `reset` work on every host.

Each result shows average guess times (half the space) at 1,000 guesses a
second (an online, rate-limited attack), 1 billion a second (offline against
a fast hash) and 100 trillion a second (a large cluster). Years from 1,000
up are shown as a mantissa and a power of ten.

## Notes

- The estimate assumes every character or word was picked at random. A
  password a person chose is usually far weaker than its estimate.
- `check` reduces the password to its length and classes at once; the
  password is not kept in the state, the records or the snapshot, which
  holds the equivalent `shape` command.
- The bundled list has 7,776 five-letter words, one per roll of five
  six-sided dice, each made of two syllables and an ending so every word is
  different and easy to say.
- Logarithms use 30-bit fixed point; there is no floating point.
- The app makes no network requests and asks the host for nothing.

## Build and test

```sh
nix develop ./pkgs/id --command roc test pkgs/id/apps/password-entropy/core/main.roc
nix develop ./pkgs/id --command bash pkgs/id/apps/password-entropy/web/build.sh
node pkgs/id/apps/password-entropy/test-web.mjs
```
