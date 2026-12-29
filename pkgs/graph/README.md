plan is as follows

- make a website which basically gives prepared query access to a sqlite database
- use go for backend
- allow libsql or turso backend for sqlite
- maybe allow 'curl' sqlite and use as libsql
- attach to a database, run queries from that point.
- make website pretty with htmx and tailwind
- make a starter database
- make a neo4j graph thing
- put each database in the graph thing
- relate all things to each other somehow?
- location? specific metadata? psuedorandomly? manually?
- make website able to cypher
- ratelimiting
- acl / auth / login
- users still attach to one database in web ui
- user(userOriginDb) + attachedDatabase = what is allowed
- to access the system: <database> <user> <?password/2fa/whatever/secretSauce?>
- this leaves you attaches to <database>
- then you can attach<database2>
- database2 auth? to start, all databases will be public. all information public.
- after you can connect to any which database and query multiple databases with cypher and stuff
- come back and input real auth
- oh god nix buck deploying with nixos i might die

## Scheduled CI coverage

Two scheduled GitHub Actions workflows cover `pkgs/graph` and are tracked in `doc/fleet-schedule-registry.md` (Surface 4):

- `.github/workflows/go-modules-build.yml` runs nightly at `17 7 * * *` (07:17 UTC) and on `workflow_dispatch`. It compiles, vets, and verifies module tidiness across the `pkgs/{chat,database,graph,import,launcher,tea}` Go modules.
- `.github/workflows/mod-tidy.yml` runs nightly at `17 7 * * *` (07:17 UTC) and on `workflow_dispatch` (`timeout-minutes: 15`, `permissions: contents: write`). It runs `go mod tidy -compat=1.17` in `pkgs/graph` using `pkgs/graph/go.mod` and commits any tidy changes on `schedule` or `push`.

Update `doc/fleet-schedule-registry.md` (Surface 4) in the same pass whenever these scheduled workflow cadences or module targets change.
