# Daily Lexicon rules

`Daily.start(day)` creates a six-guess local daily puzzle. Use a nonnegative
UTC day index at the host boundary for consistent indexing. The small v1 board
rotates through 32 authored lowercase words. It is public and repeats; it is
not a blind challenge service or a large dictionary.

`Daily.solution(day)` returns the five-letter v1 answer for `day % 32`.
`Daily.grade(answer, guess)` awards exact matches first and only counts unused
occurrences for misplaced letters (`Mark`: `Exact`, `Present`, `Absent`).
`Daily.guess(state, word)` applies one guess and returns a `Turn`
(`{ state, marks, remaining }`) without consuming attempts on invalid inputs.
`Daily.replay(day, guesses)` rebuilds `State` (`{ day, attempts, status }` with
`Status`: `Playing`, `Won`, `Lost`) solely from the day and legal guesses,
rejecting extra turns after the result (`Failure`: `BadAnswer`, `BadGuess`,
`Finished`). The core allows any five lowercase ASCII letters; dictionary
membership, host, trivia and public ranking are not included.
