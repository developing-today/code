# Daily Lexicon rules

`Daily.start(day)` creates a six-guess local daily puzzle. Use a nonnegative
UTC day index at the host boundary for consistent indexing. The small v1 board
rotates through 32 authored lowercase words. It is public and repeats; it is
not a blind challenge service or a large dictionary.

`Daily.grade` awards exact matches first and only counts unused occurrences
for misplaced letters. Invalid inputs do not consume attempts. `Daily.replay`
rebuilds status solely from the day and legal guesses, rejecting extra turns
after the result. The core allows any five lowercase ASCII letters; dictionary
membership, host, trivia and public ranking are not included.
