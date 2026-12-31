## Commonly published internal/shared primitives for ID apps.
## Intended for internal platform reuse so apps call the real functions
## (URI canonicalization, legacy alias mapping, daily seed hashing, slugging,
## and safe wikilink extraction) instead of half-reimplementing them.
package [Primitives, OptionalCap, Cohort] {
    foundation: "../id-foundation/package.roc",
    json: "../id-json/package.roc",
}
