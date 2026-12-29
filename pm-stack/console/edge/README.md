# pm-console-edge

The Cloudflare Worker in front of `https://pm.security.cab`. It serves
the PM app, its state, its notifications and the phone widget from
Cloudflare, and with its two tokens it does the core itself: it reads
and writes GitHub and the queue store directly, whether or not a
machine is connected. The laptop that runs the fleet's tools is one
machine that connects to it: it reports what only a machine has and
does what only a machine can.

## What runs where

With the switch on and both tokens there (the usual state; see
"The two tokens" below):

| Thing                                                                                                         | Where                                                                                                                 | With no machine connected                                                                                                                                                                       |
| ------------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| The app's page, script and icons                                                                              | edge                                                                                                                  | unchanged                                                                                                                                                                                       |
| Checking who is calling                                                                                       | edge, and again on the laptop                                                                                         | the edge still answers the owner; anyone it is unsure of gets nothing                                                                                                                           |
| The board, the owner's prompts, pull requests, ranked issues, what is labelled as needing the owner           | edge, read from GitHub and the queue store on each section's own interval                                             | unchanged                                                                                                                                                                                       |
| One pull request's page, the queue by state, roadmaps, bugs, intake, releases                                 | edge, read when asked for                                                                                             | unchanged                                                                                                                                                                                       |
| Ask, reply, close a prompt, comment, rank, move a task, merge, start a deploy, file a note, a bug or a change | edge, at once; never sent to a machine, so never done twice                                                           | unchanged                                                                                                                                                                                       |
| Messages to agents; the agents list and the message log                                                       | edge, through the bridge Worker on its service binding, under the PM stack's own bridge identity (`service:pm-stack`) | unchanged while the bridge holds that identity; without it, a message is held for a machine as before, and the lists are a machine's report                                                     |
| The queue task of a prompt, a note or a bug filed at the edge                                                 | a machine: the edge files the issue and holds the task (`prompt.enqueue`, `triage.enqueue`)                           | held, filed once when one connects, dropped after a day and said so                                                                                                                             |
| Sessions (and what one of them is waiting on the owner for), questions, units                                 | a machine's report, kept at the edge                                                                                  | as of its last report, and the app says how old                                                                                                                                                 |
| Notifications: keys, subscriptions, sending                                                                   | edge                                                                                                                  | unchanged; a reply to a prompt is noticed by the edge itself, which wakes each minute while a device is subscribed; one says the laptop has gone quiet                                          |
| Linked phones and the widget's summary                                                                        | edge                                                                                                                  | unchanged                                                                                                                                                                                       |
| Actions only a machine can do, safe to do late (answers, messages to agents, …)                               | a machine, relayed at once                                                                                            | held at the edge, run once when it is back, dropped after a day and said so                                                                                                                     |
| Actions only a machine can do, not safe to do late (units, unblock, …)                                        | a machine, relayed at once                                                                                            | refused, saying why                                                                                                                                                                             |
| The dashboard's own pages, logs                                                                               | a machine                                                                                                             | a plain notice with a link to the app                                                                                                                                                           |
| Front-door directory (`/pages`), `/projects` redirect, and unknown-page 404s                                  | edge (`src/entry.ts` + `src/route-manifest.ts`)                                                                       | unchanged: `/pages` lists the 38 target PM surfaces, `/projects` redirects (302) to `/program#projects-pool` preserving filter query params (#1497), and unknown HTML paths return a hosted 404 |
| The signed Android build (`/console/pm-console.apk`)                                                          | GitHub's release first; else the laptop, and a copy at the edge                                                       | the release is served (checked against its own description of itself); with none published, the copy is, and the app says so when the copy is older than the laptop's newest                    |

With the switch off, or a token missing, the edge reads and does
nothing itself: every section is the laptop's last report, and every
action is the laptop's, relayed at once or held.

The list of actions that may be done late is `HOLDABLE` in
`../src/edge-proto.ts`.

"A machine" above is whatever reports under the key the edge holds. It
says what it is called and what it can do in each report (`machine` in
the report: its name, the kinds of action it has, the sections it
reads), and the edge keeps what it last said beside when it last
reported. `GET /console/api/machines` answers from that with no machine
asked: what the edge does itself right now (its own actions always, the
core when it has the means, less what it was turned away for), each
machine, and what is held. `held.drop` takes one held action back
before a machine has it, and records it as not sent under its name.

## How it is put together

```
phone / browser
      │  HTTPS
Cloudflare Access ── sign-in (email code; Google once its client exists)
      │
pm-console-edge (this Worker, on the hostname's route)
  ├─ src/worker.ts          wiring: the object, the app's files, the laptop
  ├─ src/entry.ts           what to do with a request
  ├─ src/route-manifest.ts  38-surface target route manifest, /pages, and 404s
  ├─ src/edge.ts            the state, in one Durable Object
  └─ src/direct.ts   the console's own classes (Ops, Work, Plan) with
                     stand-ins for the fleet binary: GitHub's REST API
                     and the queue store, called from here
      │  same hostname, through the tunnel
laptop: pm-console (../src/server.ts), reporting through ../src/sync.ts
```

- **Every request goes to the object first**, which checks who is
  calling with the same code the laptop uses (`../src/auth.ts`). It
  answers only when it is sure of the owner. When it is not, it does not
  refuse: it passes the request to the laptop, which decides as it always
  has. So a mistake at the edge can cost the edge's speed, never the
  owner's way in, and a stranger gets from the laptop exactly what a
  stranger got before.
- **The app's own files are not downloaded twice.** `wrangler.jsonc`
  mounts `./dist` on the `ASSETS` binding with `run_worker_first: true`
  so every request hits `src/worker.ts` before `env.ASSETS.fetch`.
  The platform's file store tags each file by its content; the Worker passes the tag on and
  answers a browser that names it with "still that" (304) and nothing
  else. They are still asked for every time (`no-cache`), so a deploy
  shows at once. `/console/health` says, to anyone, which release of the
  Android app this side knows of (`androidRelease`), beside the copy of
  the laptop's build (`androidBuild`): that is how either arriving here
  is checked from outside. Beside them it says which commit this Worker
  was deployed from (`version`, the full commit id the release stamps as
  the `VERSION` var) and when (`deployedAt`, the `DEPLOYED_AT` var the
  release stamps with the deploy; `ageSeconds` counts the seconds since,
  so a stale copy cannot pass the deploy's health gate as this one).
  The canonical root path `/health` and the existing `/console/health`
  path both return this same public report.
- **No class keeps the platform's `fetch` itself.** In the Worker
  runtime `fetch` refuses to be called as a method of another object
  ("Illegal invocation"), and bun does not mind, so no test under bun
  could see it: for the first day every notification the edge sent and
  every read of the Android release failed that way. Each class keeps a
  plain caller (`../src/plain.ts`); the tests hand the classes a fetch
  that refuses as the runtime does (`asThePlatformFetch`); and the
  deploy's run of the bundle in the runtime itself checks that the
  state can make a request of its own. `/console/health` says why the
  release could not be read when it could not
  (`androidReleaseTrouble`).
- **The laptop reports** to `POST /console/edge/sync`: the sections of
  state that changed, how current each unchanged one is, and what became
  of anything held for it. `version` is the running commit and `tree` is
  the full 40-character Git tree object ID from the active release's
  immutable `.release` metadata. `tree` is absent on older hosts and
  checkout/dev runs. The edge validates the full tree ID and exposes the
  last accepted value as `hostTree` in `/console/health` and each machine
  row in `/console/api/machines`; it is `null` until a valid report.
  Worker-side tree comparison and a sustained-divergence warning in the
  Machines screen are a follow-on, not part of this reporting contract.
  The answer says whether anyone is looking, and carries the actions the
  owner took while it was away.
- **The signed Android build travels in a report**, once per build, when
  the edge says it lacks it, and is kept only if it matches its
  fingerprint. It never stands in the way of the reports themselves,
  which are how the edge knows the laptop is there. Beside sections that
  would take the report past its room (counted in bytes as sent) it goes
  alone and they follow at once. If a report carrying it does not get
  through (a slow connection runs out of time, or it is turned away), or
  the file cannot be read, the reports after that go without it, and it
  is tried again ten minutes later.
- **An action for the laptop is relayed at once** when the laptop is in
  reach; its answer carries what it read again, so the edge's copy shows
  the change before the next report.
- **A held action is run at most once.** The laptop writes its id down
  before starting it; if it dies part-way, the action is reported as
  interrupted and never run again.
- **Scheduled five-minute cron trigger (`*/5 * * * *` in `wrangler.jsonc`).**
  `src/worker.ts` (`scheduled()`) runs two checks on every five-minute tick:
  1. Platform Worker version checks (`src/worker-checks.ts`, `WORKER_BINDINGS`,
     #15793): asks all 28 service-bound platform Workers (plus records
     `pm-console-edge` itself from `VERSION`) for their deployed commit and
     stores the latest round in the Durable Object for `/console/health`.
  2. Queue transport broker probe (`src/queue-transport.ts`, #13503 slice 2,
     #16242): probes `QUEUE_BROKER_URL/healthz` through Cloudflare Access when
     `QUEUE_BROKER_ACCESS_ID` and `QUEUE_BROKER_ACCESS_SECRET` are configured.
- **Before the laptop's first report, and whenever the Worker throws**,
  requests go to the laptop exactly as they did before this Worker
  existed.

## Who trusts what

- **The owner** is whoever presents a sign-in token that verifies
  against the issuer's published keys, for this application, carrying the
  owner's address. The edge learns the issuer and the address from the
  laptop's report.
- **The laptop** is whoever signs a report with the laptop's key. The
  key pair is made on the laptop and the private half never leaves it.
  The edge learns the public half by asking the laptop through the
  tunnel (`GET /console/edge/key`), which only the laptop can answer.
  There is no shared secret, here or in the repository. A report is
  refused unless the signature verifies, its time is within two minutes
  of the edge's clock, and it is later than the last one accepted.
  The path is open to anyone, since the laptop cannot sign in, and a
  report may be megabytes: one that says it is too large, or is not
  shaped like a report, is refused without being read, and an address
  with twenty refused reports in a minute is refused unread until the
  minute is out. A report the laptop signed that is merely wrong (an
  old clock, a replay) is not held against its address.
- **A phone** is whoever holds a token the edge issued after the owner
  approved it. The edge keeps only the token's hash.
- **The laptop trusts the edge** for one thing: the held actions in the
  answer to its own report, fetched over TLS from this hostname. It runs
  only actions on the late list, and records each in its audit log as
  `via: edge-held` with who took it and when.

### The two tokens

Three Worker secrets let the edge do the core: `GITHUB_TOKEN` (the
repository automation token), `QUEUE_TOKEN` (the queue store token),
and `EDGE_DIRECT`, the switch, which must read `on` for either to be
used. The laptop's `scripts/expose.py` puts them there, reading the
two tokens by name from the secret store and sending them through
Cloudflare's API with the token it already holds; nothing is installed
on the laptop for it, and no value is printed or written anywhere.

On is how this is set up: a run of that script that was never told
either way gives the Worker all three, and its timer keeps them there.
`--edge-direct off` turns the switch off, takes the two tokens away,
and is remembered, also on a laptop that never had it on; the owner
has the same switch in the app, under More, Cloudflare. A run that was
never told and cannot do it (a secret not readable, Cloudflare
refusing) says so and carries on, and the next run tries again.

`/console/health` says whether the switch is on, whether each token is
present, whether the edge is doing the core (`primary`), and the result
of its self-check: one read of each kind, run when the secrets arrive
and at most once an hour after. A secret is sent only to its own
service (the GitHub token only to GitHub, the queue token only to the
queue store) and is never returned by health. The other keys the
Worker uses it made itself (notification signing) or were published to
it (the laptop's, the sign-in issuer's).

### How the edge reads

- **A section the edge reads is the edge's alone.** The laptop's copy
  of it is not taken, nor its word on how current it is: two sources
  for one section would take turns being shown. The edge says which
  sections those are in its answer to a report (`owns`), and the laptop
  stops sending them. If the switch is turned off, the laptop's copies
  come back with its next report.
- **Never in the way of an answer.** A document is answered at once
  from what the edge has; a section whose interval has passed is read
  again behind the answer, and the app's next look has it. A read that
  fails leaves the last good copy and says why.
- **Kept across restarts.** Each good read is stored, so an object that
  has just started shows it at once, as old as it is, and reads again
  behind that. Content that has not changed is not written again. The
  prompts kept this way also say what each thread held, so a prompt
  that has not changed is not fetched again.
- **A minute's wake, only when there is someone to tell.** While a
  device takes notifications the object wakes itself each minute, reads
  the prompts, and tells the owner of a reply. With nobody subscribed
  it wakes only to notice a laptop gone quiet.
- **One place for each read.** The reads that need only GitHub and the
  queue store are `../src/reads.ts`, used by the laptop's server and by
  the edge alike.
- **A refusal is handed on, never shown as the owner's failure.** The
  edge's token is not the laptop's way in, and may be allowed less. When
  GitHub or the queue store refuses it (401, 403) before anything was
  written, nothing has been done, so the action goes to the laptop as it
  would have without the tokens: done at once, held, or refused as not
  safe to do late. The edge leaves that kind of action to the laptop for
  an hour, and `/console/health` lists the kinds under `refused`, which
  is how a missing permission is seen. A refusal after a write was
  taken, a write that got no answer, and any failure that is not a
  refusal are not handed on: they are said as they are. Reading the
  queue is not a write; changing it is.
- **Calling too often is not a refusal.** GitHub turns a caller away
  for that with the same 403 (and says so in its answer), or a 429.
  It is handed on in the same way, but not for the hour: it passes by
  itself. GitHub says when, and that time is kept to: until it comes
  the edge asks GitHub nothing that draws on what ran out, not a read,
  not a write and not its own check, because asking on while turned
  away is what GitHub warns callers off and every such call would get
  the same answer. It says it one of two ways. `retry-after`, in
  seconds, means the caller is going too fast whatever it asks, and
  everything waits. `x-ratelimit-reset`, with nothing left
  (`x-ratelimit-remaining: 0`), means one allowance is used up, and
  GitHub counts two apart: searches, a few dozen to the minute, and
  everything else, by the hour. Only what draws on the one that ran
  out waits, so ranked issues (a search) are still read while the
  hour's allowance is spent, and a minute's searches running out does
  not stop the lists. Where GitHub gives no time it is five minutes
  for what was being done, and nothing else waits. No time is kept to
  for more than sixty-five minutes, since the longer allowance is
  counted by the hour and a time further off is a header that cannot
  be right. Why a read failed starts with the time ("GitHub says to ask
  again at ...") and carries GitHub's own words, which is how the app
  says when it answers again and which of the two it was. Health has
  the times as `github.quiet.core` and `github.quiet.search`. "Try
  again now" lifts both.
- **A notification says what happened and carries what can be done
  about it.** Each message the notifier sends has up to two buttons
  (`PushAction` in `src/notify.ts`): on a reply from the fleet, "Reply"
  (a line typed on the notification itself, where the device can take
  one; where it cannot, the thread is opened) and "Close it"; on
  something only the owner can do, "I did it" and "Open"; on a unit
  that failed, "Restart it" and "Look". A button that does something
  does it the way the app does anything: the service worker writes it
  down on the device, sends it under a name, and with no connection it
  is kept and sent later, never twice. With the app closed a
  notification in the same place says what became of it ("Done.",
  "Kept on this device…", or that it could not be done); with the app
  open, the app says it. The body says enough to act on: the reply
  itself, what to do and on which item, which unit and what it is for.
  A push service takes a message of 4096 bytes and may refuse a longer
  one (RFC 8030), so a message that would be longer as it is sealed is
  cut to the longest start that fits, marked as cut, buttons kept.
- **A prompt is sent as what it is.** On Ask the owner chooses "Do
  this", "Answer this" or "From now on" (`ASK_INTENTS` in
  `src/work.ts`: task, question, directive). The issue is titled for it
  ("Owner: ", "Owner asks: ", "Owner directs: "), which is also how the
  kind is told apart later, and its note and its task ask for what that
  kind needs: a question is answered with what the answer rests on,
  changes nothing and is left open for him to close; a standing
  instruction is recorded where every agent reads it and work under way
  is brought in line. Filed here with no machine, the kind is held with
  the task for the machine that files it. A reply on a question is
  queued as a question.
- **What was finished lately is read here too.** The `done` document
  (`Work.done()`, the Done screen, and the fifth tile on Now) is tasks
  the queue says are done, pull requests merged and issues closed: one
  round trip to the queue store and one question of GitHub. The tasks
  are found by the events that say they were finished, which the store
  keeps in order of time (the tasks themselves it does not, and there
  are tens of thousands); a task is shown once, at its last finishing,
  and only while it still stands as done. GitHub is asked for one page
  of what is closed, at an address that does not change from one
  asking to the next, so an answer that has not changed costs nothing.
  A full page of things touched within the day is said as "at least".
- **The app is told when something changes.** The open app holds a
  WebSocket to the Worker (`/console/api/events`, the owner signed in
  like any other request). The Worker's object keeps it by the
  platform's hibernation API, so the connection stays open while the
  object is put away and costs nothing between events. When a document
  would be answered with another tag (a list read with other content
  or another health, something the owner did, what is held), everyone
  connected is told which documents, once however many changes arrive
  together: `{"t":"changed","docs":["core"]}`. The app reads those
  again by their tags. While someone is connected the object wakes
  every twenty seconds to read again what it reads itself and has gone
  stale; with nobody connected it does not wake for this. The app says
  "ping" every 45 seconds, which the platform answers itself. What the
  owner does still goes by its own requests (kept on the device and
  sent again when there is no connection), never over this. With no
  live connection (a machine serving the app by itself, or a network
  that will not carry one) the app looks every twenty seconds, as
  before; with one, once a minute in case something was missed. The
  health answer says how many are connected (`listening`).
- **The repository's settings are the platform's own.** Which
  repository and queue, where the queue's store answers and what its
  token is called, the Android app's package and the label that marks
  an instruction are in `src/settings.ts`. The console on a machine
  uses them where its environment says nothing else; the Worker's
  bundle has them, and the Worker goes by its own whatever a machine's
  report says. So they change with a merge to main and a deploy, and
  with nothing else: a laptop on another checkout, or a branch nobody
  merged, does not move where the queue's token is sent. What a machine
  tells for them is kept as told and compared. The health answer says
  in which the machine differs (`machineSettingsDiffer`: names only,
  never a value, `null` while no machine has said anything), and the
  Machines screen says each with what the machine says, what main
  says, and which the Worker goes by. Two things are not the platform's
  own yet. Who may sign in is the deployment's and is still as a
  machine tells it (#13495). And the list of repositories looked in
  for what needs the owner is still the machine's while a machine tells
  one: a machine takes a reply only for an item in a repository on its
  own list, and what the Worker cannot do itself it leaves to a
  machine, so reading by another list than the machine's would show
  items the machine then refuses (#14163).
- **What is labelled as needing the owner is read from each
  repository's own list.** Two labels say that something waits on him,
  `user/review` and `user/escalated`. The edge asks each repository
  the configuration names (`needsRepos`: unless told otherwise, the
  ones the dashboard censuses, and a test holds the two lists to each
  other; the edge is told the list by the laptop, which #14163 is to
  end) for its open issues carrying each
  (`GET /repos/<repo>/issues?state=open&labels=<label>`; that list has
  the pull requests too), and makes the three lists the app shows
  with the same function the laptop's console uses on the dashboard's
  census: what only he can do (a hands mark in the body), reviews, and
  the rest. A test holds the two readings to each other on the same
  issues. The search is not used for this: it is counted by the minute,
  it lags, and it takes issues and pull requests in separate queries
  (asked for both at once it answers 422 to some tokens, a GitHub App's
  among them, though not to the one the dashboard runs with, whose
  census asked it so until #14103; it asks the same lists now, and a
  test holds the two to asking for the same pages). The lists are asked for
  by their tags like any other, so the eight of them cost nothing while
  nothing changes. A repository the token cannot see (404, or a 403
  that is not about calling too often) is named in what is shown, and
  the rest is shown; the app says the list is not whole. Any other failure ends
  the read at once and nothing more is asked: being called too often
  or GitHub being out of reach would be no different for the next
  list. No repository readable at all is a failed read, never an empty
  list. The list carries no time of its own (the section's stamp says
  when it was read), so one that has not changed is not written out
  again. A new thing only the owner can do is told to his devices by
  the edge's own wake, with no machine reporting. What he does about
  an item the edge does itself: a reply, and "done" on what needed his
  hands. "Done" is the label taken off and then the fleet told, in
  that order: taking a label off twice is the same as once (GitHub
  says "Label does not exist", which is what was wanted) and saying it
  twice is two comments, so a failure part-way is tried again from the
  start and said once. The list is read again before the answer goes
  back, so the item is gone from the next look. A machine that has
  not said which repositories to look in (a console from before it
  did) goes on reporting the list itself: read from no repositories it
  would be an empty list, and whole.
- **A list that has not changed costs nothing.** The token is the
  fleet's too: the agents draw on the same hourly allowance, which is
  the account's, and twice on 2026-11-23 they used the hour up. So the
  edge keeps each answer to a read under its address with the
  tag GitHub gave it (`etag`) and asks again by that tag
  (`if-none-match`). GitHub answers "not modified" for one that has not
  changed, and a call answered so
  [does not count against the allowance](https://docs.github.com/en/rest/using-the-rest-api/best-practices-for-using-the-rest-api#use-conditional-requests-if-appropriate).
  A screen left open asks for the same lists every minute or two, so
  most of what the edge asks is now free. Nothing is served from the
  kept answers without asking: GitHub decides each time whether the
  answer still stands, so what is shown is never older than it was
  before. The answers are kept in the object's storage, not its
  memory (see the next point: as first built, on 2026-11-23, they were
  in memory, and in service every read was a full one). An answer is
  stored in pieces of 600,000 characters, since a stored value holds
  about two million bytes and a list of open pull requests is more
  than that. Each piece is marked with the address and the tag it
  belongs to, and the index that names them is written last: an answer
  half stored when the object was put away reads as nothing kept,
  never as an answer. At most 240 answers and thirty million
  characters, the one longest unasked-for going first. The time GitHub
  said to ask again is stored the same way, so an object that starts
  during a wait keeps to it. A store that cannot be read is a memory
  that forgot, and is not written over. A tag belongs to the token it
  was given to, so after a new token the old tags only get full
  answers. An answer whose body was cut off part-way is not kept:
  under GitHub's tag it would have been the answer every time GitHub
  said "not modified" after. Health counts GitHub's answers and how
  many were "not modified" (`github.answers`, `github.unchanged`,
  counted since `github.since` whichever object answered) and says how
  many answers are kept (`github.kept`). GitHub gives its search
  answers no tag, so ranked issues (a search) are a full answer every
  time; they draw on the search allowance, not the hour's. This does
  not give the edge an allowance of its own: when the agents use the hour up, the edge
  is turned away with them until it turns (#13489 has what would
  change that).
- **The object is put away whenever it is idle.** Cloudflare takes an
  idle object out of memory within seconds and starts another, with
  nothing in mind, on the next request; `woke` in health is when the
  one answering started. So nothing the edge needs later is kept only
  in memory, and nothing it starts is left running behind a request.
  A deadline on an outgoing request is made with `timed`
  (`src/timed.ts`), which clears its timer when the request is over
  (and an answer whose body will not be read is let go of with
  `unread`):
  `AbortSignal.timeout` leaves its timer running for the whole of the
  deadline, and an object with a timer running is not put away. In
  the local runtime an object that had asked GitHub one thing, with
  twenty seconds allowed, was still in memory 26 seconds after its
  last request; one that had left no timer was gone within 14. In
  service, over three minutes of health reads twenty seconds apart,
  eight of nine were answered by an object started since the read
  before: under twenty seconds idle. A test
  follows the Worker's imports and fails if anything it runs uses
  `AbortSignal.timeout`. The real-runtime check (`scripts/edge-smoke.ts`)
  leaves the Worker alone until health says another object answers,
  and only then asks whether a list is still asked for by its tag and
  GitHub's wait still kept to. What is known of the released Android
  build is stored for the same reason (GitHub is asked for it every
  ten minutes, not by every object that starts), and the queue store
  has twenty seconds to answer like everything else the edge asks.
  What is read back from storage is held to what could have been put
  there: a time further off than could have been set is not kept to
  at all, since cut down to the longest it would be cut down afresh
  by every object that started and never end. Health's `clock` says
  whether the object wakes itself each minute (it does while it does
  the core itself and a device takes notifications) and when it has
  next asked to be woken: the time is the platform's to hold, so any
  object can say it.
- **The same for what it reads.** A section the edge is refused for is
  the laptop's to read for the hour, exactly as it was before the edge
  read anything: the edge stops naming it under `owns`, the laptop's
  next reports bring its copy, and health lists it as
  `read.<section>`. A section is judged by the answers of the services
  it is read from (the board from the queue store, pull requests and
  ranked issues from GitHub, the prompts from both), so one service
  refusing does not hand over what is read from the other. While a
  device takes notifications and the prompts are the laptop's, the
  object asks to be woken when their time is up, so that with nobody
  looking and no laptop reporting it still tries again. A copy of the
  laptop's that is already here is shown without a gap; a copy the edge
  read itself is shown with the reason beside it until the laptop's
  comes. A screen read on request
  (a pull request, the deploys, a roadmap) that is refused, or that
  answers in part because one of its reads was, is asked of the laptop
  while one is reporting; with none, what could be read is shown, or
  the refusal is said as what it is. So a token that may do less than
  was thought leaves the app no worse off than before it was given.
- **Remembered across restarts, and tried again when the owner says.**
  What the edge is turned away for is written to its storage with the
  time it stands until. The object is put away when idle; one that
  forgot would claim every section again on each start, the laptop,
  told so, would stop sending its copy, and nothing would show the
  section at all. When the token has been put right, More, Cloudflare
  has "Try again now" (`edge.retry`), which is the edge's own to do and
  clears the list at once.
- **What changed is read from where it changed.** After an action the
  edge reads again the sections it touched before it answers, from
  their source and never from a copy kept before a restart. When a
  machine did the action (one handed on, one only a machine does, one
  held and done late), the sections it says it changed that the edge
  reads are read again here at once, not when their interval comes
  round. A read that was already under way when the change was made is
  waited for and not trusted: the section is read once more.

## Deploy, and going back

Pushes to `main` that touch the console deploy it
(`.github/workflows/pm-console-edge-deploy.yml`); an opt-in manual staged
`cf` CLI release path also exists in
`.github/workflows/pm-console-edge-cf-release.yml` (`workflow_dispatch`
only), and `.github/workflows/pm-console-nightly.yml` (`17 7 * * *`, daily
07:17 UTC and `workflow_dispatch`, #14297) runs the console's type-check and
test suite nightly on `main`. The automatic deploy workflow runs: the console's tests,
which drive this Worker's routing and state against the laptop's real
handler; a bundle; a run of that bundle in the Worker runtime itself
(`scripts/edge-smoke.ts`, below), because the tests run under bun and
the two do not behave alike everywhere; the release; then a check that
the deployed Worker answers its health check as that commit, with a
truthful deployed age.

The release is [`release.mjs`](release.mjs), and it starts from whatever
is there, including nothing:

1. No Worker of that name: an empty one is stood up
   ([`init/`](init/worker.ts): the Durable Object's class and an answer
   that says it is empty). A version cannot be uploaded to a Worker that
   does not exist, and the storage behind the class is only made by a
   deploy. This step is made up to four times: Cloudflare is sometimes
   not done making a new Worker when wrangler, having uploaded it, goes
   on to ask about it ("This Worker does not exist", code 10007), and
   the command leaves the same empty Worker each time it is made.
2. This commit is uploaded as a version. It serves nothing yet.
3. That version is put at 100%.
4. The Worker is asked which version it is. If it does not answer as
   this commit, the version that was serving is put back and the run
   fails.

A new Durable Object migration in `wrangler.jsonc` cannot travel in a
version, so then steps 2 and 3 are one `wrangler deploy`.

So an account with no Worker needs nothing but this workflow to get
one. That is not taken on trust: whenever a push changes the release
itself (`release.mjs`, `release-plan.mjs`, `init/`, `wrangler.jsonc`,
the lockfile or the workflow), and on a manual run with `scratch`, the
same steps are first run on `pm-console-edge-scratch`, which is removed
before (so the start is nothing) and removed after. The real Worker is
not touched by that, and the scratch one is the only Worker the script
will ever delete.

```bash
gh workflow run pm-console-edge-deploy.yml                    # deploy main's head
gh workflow run pm-console-edge-deploy.yml -f scratch=true    # and show the stand-up from nothing first
```

The Worker has no route in `wrangler.jsonc` on purpose. The laptop's
`scripts/expose.py` (on a 15 minute timer) sends the hostname through it
once it answers its health check, after telling the console where to
report. Three ways back, quickest first:

```bash
python3 pm-stack/console/scripts/expose.py --edge off   # hostname goes straight to the laptop; remembered
gh workflow run pm-console-edge-deploy.yml -f rollback_version=<version id>   # an earlier version of the Worker
git revert <merge>                                       # and the next push deploys it
```

### Queue transport notification rollout (#13503)

Slice 1 (additive) made the console the notifier: it read
`queue-transport-alert`'s `/status` over a service binding on the
five-minute trigger and told the owner itself, while the alert Worker
stayed the probe and kept its GitHub incident, Telegram and enqueue
handling.

### Queue transport retirement rollout (#13503 slice 2, #16242)

This slice retires the alert Worker: the object probes the broker
itself on the same five-minute trigger (`queue-transport.ts` ports
the Worker's probe, state machine, incident and recovery-enqueue
semantics; telling the owner stays the console's own notifications).
The probe asks the broker's public `/healthz` through Cloudflare
Access with a service token the console holds as its own Worker
secrets (`QUEUE_BROKER_ACCESS_ID` / `QUEUE_BROKER_ACCESS_SECRET`),
provisioned by name from the vault by `infra/pm-cloudflare`'s apply
(repository secrets `PMCF_BROKER_ACCESS_ID` / `PMCF_BROKER_ACCESS_SECRET`,
holding the same named Access token the retired Worker's deploy
used — `cloudflare.access.queue-broker-client-id` /
`cloudflare.access.queue-broker-client-secret` — provisioned by
name, never copied off the retiring Worker). Without the pair the
probe is skipped, never an alert. Incidents are filed and commented
with the console's own GitHub token, and the recovery triage task is
enqueued through the console's own queue door with the same
repo-task/v1 packet and dedupe key the Worker used.

Deploy-before-merge gate, as slice 1: deploy this change from
Actions on its branch, then `/console/health` must include
`queueTransport` with a non-null `checkedAt` from a subsequent tick
— the console's own probe, not the retired Worker's `/status` —
before the slice is merged. The retired Worker's Cloudflare script
is deleted only after the merged deploy on main is seen answering
with a fresh `queueTransport`: until then it stays in service as
the rollback's probe (the two implementations dedupe onto one
incident by title prefix, so an overlap files nothing twice).

Rollback, quickest first:

1. While the alert Worker still exists: put back the console version
   that was serving before this rollout (the version the health
   answer named before the branch deploy) with
   `gh workflow run pm-console-edge-deploy.yml -f rollback_version=<version id>`.
   That version reads the alert Worker's `/status` over the binding
   this slice removes from `wrangler.jsonc` — the binding is only
   gone from the new version's upload, and the alert Worker is
   untouched, so the slice-1 path resumes whole.
2. After the alert Worker is deleted: redeploy this slice's version
   (the probe is self-contained; its state starts afresh in the
   object and incidents dedupe by title prefix), or `git revert` the
   merge and let the next push deploy the revert — a revert restores
   the Worker's source and registry row in the repository, and its
   deploy workflow stands it back up.

The rollout adds storage keys only (`queue-transport-probe` beside
the slice-1 keys), with no Durable Object migration or deletion;
the previous version ignores those keys. Cron Triggers are applied
separately after version deployment; rolling back a version leaves
the five-minute trigger in place.

## Run it here

```bash
cd pm-stack/console && bun test                 # routing, state and the laptop's link, end to end
bun run scripts/edge-demo.ts                    # the app behind the edge with made-up state: http://127.0.0.1:4897/
cd edge && npm ci && node build.mjs
npx wrangler deploy --dry-run --outdir .wrangler/dry    # does it bundle
npx wrangler dev --port 8799 --var PUBLIC_HOST:localhost --var HOST_ORIGIN:http://127.0.0.1:4898 --var VERSION:smoke \
  --var EDGE_DIRECT:on --var GITHUB_TOKEN:smoke-github --var QUEUE_TOKEN:smoke-queue \
  --var GITHUB_API_ORIGIN:http://127.0.0.1:4898/github --var QUEUE_DB_ORIGIN:http://127.0.0.1:4898/queue
SMOKE_PRIMARY=1 bun run ../scripts/edge-smoke.ts   # in another shell: the real Worker runtime against a local host
```

`HOST_ORIGIN`, `GITHUB_API_ORIGIN` and `QUEUE_DB_ORIGIN` exist for that
last run only: they put a host, GitHub's API and the queue store on
this machine, so that the Worker's own reads are made in its real
runtime against stand-ins. Deployed, none is set: the laptop is what
is behind the hostname, GitHub is GitHub, and the queue store is the
one a machine reports. The two tokens in that command are made up and
open nothing.

## Limits worth knowing

- What only a machine has (sessions and what one of them is waiting on
  the owner for, questions, units, agents) is its last report. It ages
  while no machine is connected, and the app says how old it is.
- Something filed at the edge still needs a machine for its queue task:
  the issue is filed at once and only the task is held, as
  `prompt.enqueue` or `triage.enqueue`, until one connects. The queue
  task is never written from the edge itself: there is no fleet binary
  there, and copying the queue's rows by hand would break its contract.
  (The fleet's own hosted queue door, `pkgs/fleet/hosted-worker`, is
  where that changes.)
- The edge learns who may sign in (the owners, the sign-in issuers, the
  Android signing fingerprints) from a machine's report, and keeps it:
  that is set where the hostname is set up, which is a script on the
  laptop today (#13495). One that has never had a report serves
  nothing. Where things are it knows by itself: see "The repository's
  settings" above.
- GitHub's search allows thirty requests a minute for the token, shared
  with whatever else uses it. Ranked issues are read every three
  minutes and a roadmap page at most once a minute for that reason.
- An action the edge runs itself is never sent to the laptop, so the
  laptop cannot repeat it; an action that was relayed and got no answer
  is only ever resolved by the laptop, which wrote its name down before
  starting. That is the rule against doing anything twice.
- The same rule reaches the device. An action may come with a name the
  device gave it (`id`, a UUID), because a device with no connection
  keeps what the owner did and sends it later, and again if it never
  heard back. What the edge does itself it writes down under that name
  before starting and with its answer after (a week, three hundred
  names, an answer of up to four thousand characters): the name offered
  again is answered from that, marked `again`, and not done again. One
  still being done is answered 409 `running`; one started by an object
  that was put away before it ended is said to be unknown, once, and
  not retried. What goes to the laptop goes under the same name, and
  the laptop keeps the record. Held twice under one name, an action
  waits once. A name is taken by one arrival at a time, here and on the
  laptop, before anything else is waited for: of two that arrive
  together one does it and the other is told it is being done.
- A name keeps to the side that first took it. What the edge hands to
  a machine it writes down as given, under the name; sent again, it
  goes to a machine again, even if the edge would do that kind itself
  by then, and what the edge did is answered from the edge's record
  even if it would hand that kind over by then. Chosen afresh each
  time, a name whose answer was lost while the choice changed could be
  done once on each side. The cost: something that may not be done
  late, given to a machine that then cannot be reached, stays the
  machine's (the edge cannot know whether it was done).
- What is done late is done in the order the owner did it. An action
  that may be held goes behind an earlier one about the same thing (the
  same issue, task, reference or set of questions) that a machine has
  not taken yet, even when the machine can be reached again: sent
  straight on it would be done first, and the older one would undo it.
  What is about something else goes straight on. Where the newer one is
  the edge's own to do, the older held one still comes first: if a
  machine has been handed it, or only a machine can do it, the newer
  waits behind it; otherwise the edge does the older itself first (or,
  for a rank followed by a newer rank of the same issue, drops it as
  replaced: the last one wins, and only over its own kind).
- **What is held and the edge can do, it does itself when it can.**
  What the owner did while the edge was turned away and no machine
  could be reached is held, but it does not have to wait for a machine.
  When the time GitHub gave has come, or the hour the edge leaves a
  kind alone is up, or the owner says to try again, the edge wakes
  itself and does what it holds of the kinds it runs: the oldest first,
  and each thing's actions in the order they were done.
  Nothing is done twice, by one rule: an action is one side's or the
  other's. It is a machine's once it may have reached one, and the edge
  never takes it then, nor anything else about the same thing. It is
  the edge's once it has taken it out of the held list, which it does,
  and writes down (`taken`), before it begins. A machine reporting
  meanwhile is not handed it, nor what waits behind it about the same
  thing. Turned away again before anything was written, the action goes
  back where it was. An object put away with an action taken is settled
  by the next one from its record: ended; never begun, so it waits
  again; or begun and not known to have ended, which neither side does
  again and the owner is told to look at. What has waited a day is
  dropped whether or not a machine ever reports.
- **Only what certainly reached no machine is the edge's to do.** An
  action may have reached a machine in two ways: a report's answer
  handed it out, or it was sent to the host and nothing came back to
  say it never arrived. The second is the common one. Asking the host
  ends in an answer of the host's, in no answer at all (the time ran
  out, the connection broke), or in an answer from what stands in
  front of the host. Only one of those says the host never had the
  request: Cloudflare's own 530 (its error 1033 for a tunnel), given
  when the tunnel has no connection to send anything down. That is
  what a laptop that is asleep or off looks like. Anything else (a
  gateway that got no answer out of the host, a wait that ran out)
  leaves it open whether the host did the thing, so the action is kept
  as the host's by name: the host, which writes a name down before it
  starts, is handed it when it reports and says what became of it.
  Each held action carries the word `unsent` only when it is known to
  have reached nobody: it never set off toward a machine, or it set
  off once and that one asking was answered 530. Every setting-off is
  counted under the action's name, because a device that gave up
  waiting offers the same name again while the first asking may still
  be out: word that the second never arrived says nothing of the first.
  A held action without the word (one kept by a version from before
  it, too) is a machine's. One waiting here that reached nobody is not
  sent toward the host when its device offers it again; it goes on
  waiting for whichever side is first. The app says which of the three
  each one is ("either", "machine", "asked"), the Machines screen shows
  it, and the health answer counts them.
- Edge state lives in one SQLite-backed Durable Object (`PM` / `PmEdge`);
  a section larger than one stored value is kept in pieces. Alongside it,
  both `wrangler.jsonc` and `cloudflare.config.ts` bind the Cloudflare D1
  database `LEDGER_DB` (`fleet-platform`,
  `57d15925-b0b8-4466-a92c-c200a6af4c45`, #14968), which backs the hosted
  ledger pages (`LEDGER_PAGES = "on"`, `LEDGER_STORE = "d1"`) and `/dns`
  reader (`DNS_PAGES = "on"`) in `src/worker.ts` (with the Turso
  `PM_LEDGER_DB_URL` / `PM_LEDGER_DB_TOKEN` read path kept beside it as
  rollback).

## Schedule & CI registry alignment

Cross-reference with `doc/fleet-schedule-registry.md` (Surface 4, Surface 6, and Surface 7, #15793, #14297, #17379, #12505, #13494):

- **Worker cron trigger (`wrangler.jsonc` `triggers.crons`):** `*/5 * * * *` (every 5 minutes UTC) invokes `scheduled` in `src/worker.ts`, polling all 30 platform Worker service bindings in `WORKER_BINDINGS` (`src/worker-checks.ts`, plus `self`) and probing `QUEUE_BROKER_URL` (`https://queue-broker.security.cab`, #13503 slice 2). Note: `wrangler.jsonc` currently declares 30 total `services` bindings (`BRIDGE` + 29 platform Workers); `cloudflare.config.ts` currently declares only 2 (`BRIDGE`, `DECISION_EVENTS`), omits `DECISION_PAGES`, and omits `triggers.crons`.
- **Durable Object alarm (`src/edge.ts` `Edge.alarm`):** fires 10 minutes after the last host report when the laptop goes silent (#12505).
- **Nightly CI (`17 7 * * *` UTC + `workflow_dispatch`):**
  - `.github/workflows/pm-console-nightly.yml` — runs `tsc --noEmit` and `bun test` (monitored by `.github/workflows/main-broken.yml`).
  - `.github/workflows/pm-console-android-offline.yml` — builds and runs the offline Android emulator check.
  - [`.github/workflows/pm-stack-tests.yml`](../../../.github/workflows/pm-stack-tests.yml) (`pm-stack tests`, job `test`) — runs `npm ci --no-audit --no-fund` (`Install the console's type-check tools`) and `npx tsc --noEmit -p ../tsconfig.json` (`Type-check the console`) from `pm-stack/console/edge` (catalogued under Surface 4 in [`doc/fleet-schedule-registry.md`](../../../doc/fleet-schedule-registry.md)).
- **Push/dispatch deploy workflows (not scheduled):** `.github/workflows/pm-console-edge-deploy.yml` (automatic main deploy) and `.github/workflows/pm-console-edge-cf-release.yml` (opt-in staged `cf` release).
