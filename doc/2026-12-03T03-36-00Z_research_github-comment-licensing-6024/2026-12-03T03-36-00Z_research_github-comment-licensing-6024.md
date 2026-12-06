# Research — may Atlas ingest external GitHub comments/discussions? (#6024)

Date: 2026-12-03
Status: research of record for [#6024](https://github.com/developing-today/code/issues/6024)
(parent [#6018](https://github.com/developing-today/code/issues/6018), Atlas ingestion
program; licensing family #5977/#5979/#5984/#5986). This note answers the
gate question Drew posed — _can I copy a comment from a GitHub discussion?
Is it Creative Commons?_ — from primary sources, and ends in a per-posture
gate ruling recommendation. It is research, not legal advice. **The
external half of the GitHub-corpus extraction does not start until Drew
accepts a posture from §4.**

## 1. What license covers a GitHub comment? (Q1)

**Short answer: the author keeps copyright; no Creative Commons license
applies by default; the only license other users get is scoped to use
through GitHub itself.**

From the GitHub Terms of Service (effective April 27, 2026), Section D
("User-Generated Content"):

- **D.3 — users own their content.** "You own Your Content." Posting an
  issue, PR comment, or Discussion post transfers nothing to GitHub or
  to other users beyond the grants below.
- **D.4 — the license to GitHub** (store, host, archive, parse, display,
  make copies, and — since the 2026 terms — train GitHub's and its
  Affiliates' AI features) runs to **GitHub and its Affiliates**, to
  operate and improve the Service. It is not a grant to arbitrary third
  parties building their own corpus.
- **D.5 — the license to other Users.** Public content, expressly
  including "issues, comments, and contributions to other Users'
  repositories," may be viewed by others, and making a repository public
  grants other Users a nonexclusive, worldwide license to use, display,
  perform and reproduce (by forking) the content **"through the Service
  as permitted by GitHub's functionality."** The grant is
  service-scoped: it covers viewing and forking inside GitHub. It does
  not by its terms grant copying content _out_ of GitHub into an
  external store for an external system's own use.
- **D.8 — lawful use preserved, not granted.** The Terms state they do
  not restrict _lawful_ access to or use of public-repository contents
  by third parties. That preserves whatever rights law itself gives
  (e.g. fair use, §3 below); it is not itself a license.
- **Nothing in the Terms applies a Creative Commons license** to user
  content. (GitHub's own Agreement text is CC0; user content is not.)
  Contrast Stack Overflow, whose terms license subscriber content
  CC BY-SA — that posture is Stack Overflow's, not GitHub's, and must
  not be imported into GitHub corpus decisions.

Sources: [GitHub Terms of Service](https://docs.github.com/en/site-policy/github-terms/github-terms-of-service), Section D (esp. D.3–D.6, D.8), effective 2026-04-27, read 2026-12-03.

## 2. Distinctions that change the answer (Q2)

- **Our own comments on external repos.** Our copyright, our call —
  no third-party license question. Caveat: a comment that quotes a
  third party's text carries that text with it; treat quoted blocks as
  third-party content.
- **Issues/PRs vs Discussions vs gists vs wikis.** The Terms treat all
  of them as User-Generated Content under the same Section D grants;
  no surface gets a broader license than another. Discussions get no
  extra grant and tend to carry more personal, conversational text —
  a risk-weighting difference, not a license difference.
- **D.6 — "inbound = outbound" is the one real exception path.** The
  Terms provide that when you add Content to a repository containing
  notice of a license, you license that Content under the same terms.
  Read literally, a comment filed in a repo carrying an MIT/GPL notice
  is licensed under that license. This is widely asserted for code
  contributions; its reach to prose tracker comments is untested, and
  copyleft readings (a GPL comment corpus) cut both ways. Do not build
  the corpus plan on D.6 either way: it does not clearly grant, and it
  does not clearly withhold.
- **Project license ≠ tracker license, generally.** A repo's GPL/AGPL
  license covers the project's code; it does not by itself relicense
  every comment in its tracker — D.6 above is the only Terms hook that
  even points that way. Conversely a permissive project license does
  not waive commenters' rights outside D.6's reading.
- **API Terms (Section H) constrain collection independent of
  copyright.** No sharing API tokens to exceed rate limits; no API
  downloads for spamming or selling personal information; abuse can
  suspend API access; all API use is subject to the Privacy Statement.
  The API Terms do not contain a general ban on storing API-served
  public content — but they give GitHub a contract lever (account/API
  suspension) that copyright law alone would not.
- **Acceptable Use Policies, §7 (information use).** Researchers may
  use public, non-personal information for research purposes only if
  resulting publications are open access; archivists may use public
  information for archival purposes; use must comply with the Privacy
  Statement, and misuse of personal information is prohibited. A
  private personal search corpus is neither squarely "research
  publication" nor "archival" — these allowances are neighbouring
  shelter, not a fit.
- **Personal data is a separate layer.** Comments carry usernames,
  names, and sometimes emails. Copyright posture does not settle
  privacy posture; any ingestion tier must retain author attribution
  metadata (which D.7's attribution right also favours) and honour
  deletion of the source where feasible.

## 3. Private storage vs redistribution (Q2, the load-bearing split)

- **Redistribution / publication of third-party comment text** has no
  license behind it: D.5's grant is through-the-Service only. Full
  stop.
- **Private, personal, never-redistributed storage + embedding for
  retrieval** is not licensed either — but it sits in the space D.8
  preserves: a _lawful-use_ argument (in the US, fair use: personal,
  non-commercial, transformative indexing use, against the
  counterweights that the works are copied wholesale and a corpus is
  a durable copy). That is a defence to be weighed by the gate owner,
  not a permission this note can grant. Embeddings reduce exposure
  (no text stored) but are derived from the text and can leak it;
  they are a risk reduction, not a legal transformation.

## 4. Postures and gate ruling recommendations

| #   | Posture                                                                                                                                                                       | Ruling recommendation                                                                                                                                                                                                                                      |
| --- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| A   | **Own comments only** on external repos (plus our own repos, ungated)                                                                                                         | **ALLOW** — no third-party rights engaged; strip or flag quoted third-party blocks.                                                                                                                                                                        |
| B   | **Store-no-text**: ingest metadata + embeddings for external comments; resolve/display text live from GitHub at read time (the #3125 resolve-at-read pattern)                 | **ALLOW — recommended default for the external corpus.** No third-party text is stored or redistributed; display happens through GitHub, inside D.5's scope. Costs: live-fetch latency and availability, embedding-leak caveat (§3) accepted and recorded. |
| C   | **Ingest-all into a private internal tier**: full text stored, never redistributed, never hydrated into shared/published contexts, attribution retained, source-deletion sync | **HOLD for Drew's explicit acceptance** — the fair-use-leaning posture (§3). Defensible, not licensed. If accepted, the tier boundaries in this row are the conditions.                                                                                    |
| D   | **Redistribute or publish** third-party comment text (any surface, any audience beyond the corpus owner)                                                                      | **DENY** — no license supports it (D.5 is service-scoped; no CC applies). Per-item exceptions only where the content itself carries a license (e.g. a D.6 reading the gate owner accepts in writing, or explicit author permission).                       |
| E   | **Discussions** (any tier beyond B)                                                                                                                                           | **EXCLUDE for now** — same license position as issues/PRs but denser personal text; revisit when a posture for C/D is accepted. Discussions under posture B are fine.                                                                                      |

**Bottom line for the gate:** the external corpus build may proceed on
postures **A + B** today; **C** waits on Drew's recorded acceptance;
**D** is denied; **E** is excluded beyond B. "Is it Creative Commons?"
— **no.**

## 5. Sources

- GitHub Terms of Service, effective April 27, 2026 — Section D
  (D.3 ownership; D.4 license to GitHub; D.5 license to other Users,
  service-scoped; D.6 inbound = outbound; D.7 moral/attribution
  rights; D.8 lawful use preserved), Section H (API Terms).
  https://docs.github.com/en/site-policy/github-terms/github-terms-of-service
  (read in full, 2026-12-03)
- GitHub Acceptable Use Policies — §7, information use (research /
  archival allowances; scraping defined; privacy compliance).
  https://docs.github.com/en/site-policy/acceptable-use-policies/github-acceptable-use-policies
- Contrast (not a GitHub source): Stack Overflow's CC BY-SA licensing
  of subscriber content — the posture the gate question asked about;
  it does not transfer to GitHub content.
