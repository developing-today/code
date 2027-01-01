# Deploying this book

This book is one of seven books on **one** GitHub Pages site. That single fact decides everything about how it deploys: the id book is never deployed on its own. Its build is checked on its own; its deployment happens only as one staging step inside the combined deploy that publishes the whole site at once. The live book is at **https://developing-today.github.io/code/id/**.

## The pieces

| Piece                             | What it is                                                                                                                                                                                                                                                                    |
| --------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `pkgs/id/book/`                   | The book sources — the Markdown chapters, in the layout the summary file names                                                                                                                                                                                                |
| `pkgs/id/book.toml`               | The mdBook configuration: title `id`, `src = "book"`, `build-dir = "rendered"`, `create-missing = false` — a chapter named in the summary but missing on disk is a build failure, never a silently generated stub                                                             |
| `pkgs/id/docs.nix`                | The build: an mdBook build of the sources above, sandboxed, with the flake-pinned mdBook from nixpkgs and no network access. It rewrites links that escape the book tree to their repository URLs in the rendered copy only, and takes the base URL as its `siteUrl` argument |
| `lib/default.nix`                 | Exposes that build to the flake as **`.#id-docs`**                                                                                                                                                                                                                            |
| `.github/workflows/id-docs.yml`   | The build-only workflow for this book (below)                                                                                                                                                                                                                                 |
| `.github/workflows/mcpx-docs.yml` | The combined deploy workflow for the whole Pages site (below)                                                                                                                                                                                                                 |

Build the book locally exactly as CI does:

```text
nix build .#id-docs
```

The flake output uses the default `siteUrl` of `/`. The Pages deploy overrides it with `/code/id/` — the id book's path inside the repository's project site. mdBook needs the real hosting path, or its generated 404 page points assets at the domain root.

Both builds check that the search index exists and is smaller than 10,000,000 bytes. Search results link directly to headings through level three. Unit term frequencies use the JSON number `1`, which has the same value as `1.0` and saves two bytes per occurrence. For mdBook 0.5.4 the ID build pins `elasticlunr-rs` to 3.1.0 so a term in a paragraph does not also count as a match in the breadcrumb trail. When updating mdBook, compare the generated search documents and try searches for terms in the onboarding, reference and research chapters before removing this override.

## The two workflows

### `id-docs.yml` — build only

This workflow runs on pushes to `main`, nightly on its schedule (`17 7 * * *` UTC, tracked in [`doc/fleet-schedule-registry.md`](../../../../doc/fleet-schedule-registry.md) Surface 4), on manual dispatch, and on pull requests touching app manifests, web build scripts, or the roster metadata paths listed in `.github/workflows/id-docs.yml`. Before installing Nix, it runs five Python validation steps: `scripts/docs-check` unit tests (`test_*.py`), `scripts/docs-check/check_books.py --book id` (structure, links, tables, headings, and Mermaid), `pkgs/id/scripts` (`test_app_roster.py`), `pkgs/id/scripts/app_roster.py --check`, and `pkgs/id-explorer/catalog.py --write` (Launchpad browser target declarations). It then installs Nix, builds `.#id-docs` with `nix build .#id-docs --print-build-logs`, stages the result — `cp -rL result site`, dereferencing the store symlink so the staged tree is a plain static site — and asserts `site/index.html` exists. It is the gate: a broken chapter, a missing chapter (`create-missing = false`), a roster drift, or a failed book check fails the build here, before anything can deploy.

It publishes nothing. Its permissions are `contents: read` only; there is no Pages deploy step in it, and adding one would be the standalone-deploy mistake described below. Its own header states the reason in full: a repository has exactly one GitHub Pages site and every Pages deployment replaces the whole site, so the id book is deployed by the `mcpx-docs` workflow's deploy job, staged under `id/` with `siteUrl` `/code/id/`.

### `mcpx-docs.yml` — the combined deploy

This is the repository's one Pages deployment. It runs on pushes to `main` touching any book or Nix build inputs, nightly on its schedule (`17 7 * * *` UTC, tracked in `doc/fleet-schedule-registry.md` Surface 4), and on manual `workflow_dispatch`. It builds each book and stages them into **one site tree**, then deploys that tree as the site's single artifact. The mcpx book is the site root; the other six books are staged under it:

| Staged path         | Book           | Site URL                                         |
| ------------------- | -------------- | ------------------------------------------------ |
| Site root (`site/`) | The mcpx book  | `https://developing-today.github.io/code/`       |
| `site/fleet/`       | The fleet book | `https://developing-today.github.io/code/fleet/` |
| `site/atlas/`       | The atlas book | `https://developing-today.github.io/code/atlas/` |
| `site/id/`          | This book      | `https://developing-today.github.io/code/id/`    |
| `site/code/`        | The Code Book  | `https://developing-today.github.io/code/code/`  |
| `site/lab/`         | The Lab Book   | `https://developing-today.github.io/code/lab/`   |
| `site/pm/`          | The PM book    | `https://developing-today.github.io/code/pm/`    |

Each book is built with its own `siteUrl` override — `/code/` for the root mcpx book, and `/code/fleet/`, `/code/atlas/`, `/code/id/`, `/code/code/`, `/code/lab/`, and `/code/pm/` for the staged books — the path prefix the rendered links and assets must assume, because those books do not live at the site root. The deploy then publishes the assembled `site/` tree once, through the Pages artifact flow: `actions/configure-pages`, `actions/upload-pages-artifact`, and `actions/deploy-pages` in a separate publish job, serialised so two deploys never interleave.

## The one-site rule

GitHub Pages serves **one site per repository**, and a Pages deployment replaces that site with the artifact it is given. The rule follows directly:

> **Never deploy the id book on its own.** A workflow that uploaded only the id build output as the Pages artifact would publish a site containing only id — and **wipe the mcpx book at the root and the other five staged books (`/code/fleet/`, `/code/atlas/`, `/code/code/`, `/code/lab/`, `/code/pm/`)** until the next combined deploy restored them.

Every id deploy therefore goes through `mcpx-docs.yml`'s combined staging, even when only id chapters changed. The same rule protects id in the other direction: no other book's change can deploy without staging id alongside it. If you find a draft workflow, a manual `gh` Pages call, or a helpful script that deploys `.#id-docs` output directly, that is the bug — do not run it.

## The writability fix when staging

Built book output arrives from the Nix store **read-only**, and a site tree assembled by copying store output inherits that. A later staging step that copies the next book into — or over — a read-only part of the tree then fails with permission errors, typically on the second or third book staged, which makes it look like that book's build is at fault. It is not: it is the tree.

The fix, applied in the workflow whenever a built book is copied into the copied site tree, is to make the staged tree writable before the next staging step touches it:

```text
chmod u+w site
cp -rL result-id-docs site/id
```

The workflow applies `chmod u+rwx site` and `install -d -m 0755 site/fleet` before copying `site/fleet/`, and `chmod u+w site` before each subsequent staged book (`site/atlas`, `site/id`, `site/code`, `site/lab`, `site/pm`) is copied in. Keep the `chmod` with the copy it belongs to. Removing it because one run happened to pass reintroduces an order-dependent failure that will return the first time the staging order or the store paths change. The id book's own build does the same thing internally for a different reason: `pkgs/id/docs.nix` copies its sources into a writable work directory (`chmod -R u+w work`) before running mdBook, because the store copy it starts from is read-only.

## Verification after a deploy

A green combined deploy is not the verification. Check all seven books, every time, because the failure this deploy shape risks is another book disappearing:

1. **id is live.** `https://developing-today.github.io/code/id/` returns the book's front page, and a chapter page under it (this chapter, for instance) renders with working links — which also proves the `/code/id/` site URL was staged correctly.
2. **The mcpx root still serves.** `https://developing-today.github.io/code/` returns the mcpx book, not a 404 and not the id book.
3. **The fleet book still serves.** `https://developing-today.github.io/code/fleet/` returns the fleet book.
4. **The atlas book still serves.** `https://developing-today.github.io/code/atlas/` returns the atlas book.
5. **The Code Book still serves.** `https://developing-today.github.io/code/code/` returns the Code Book.
6. **The Lab Book still serves.** `https://developing-today.github.io/code/lab/` returns the Lab Book.
7. **The PM book still serves.** `https://developing-today.github.io/code/pm/` returns the PM book.

If check 1 passes and any of checks 2 to 7 fails, the deploy was not combined — treat it as the one-site rule having been broken, and re-run the combined `mcpx-docs.yml` deploy to restore the full tree. If check 1 fails while 2 to 7 pass, the id staging step is the suspect: rebuild `.#id-docs` locally, confirm the output exists, and check the staging copy and the writability fix above before re-deploying.

## Custom domain: not wired

There is **no custom domain** for this book, or for the site it lives on. The canonical address is the `github.io` URL above; no `CNAME` is set, and no DNS record points a fleet domain at the Pages site.

A later DNS step — choosing a hostname, adding its DNS records, and configuring the domain on the Pages site — is documented as future work and is **not wired**. Until that step is deliberately done, do not add a `CNAME` file to any book's output, do not set a custom domain in the repository's Pages settings as part of a book change, and do not publish links under any domain other than `developing-today.github.io`. A half-wired domain would move all seven books at once, which is exactly the blast radius the one-site rule exists to keep visible. The standing rule for keeping the chapters themselves current as the system changes is in [Keeping this book current](../development/keeping-this-book-current.md).

## Canonical living specifications and CI

- Book configuration and Nix build: [`pkgs/id/book.toml`](../../book.toml), [`pkgs/id/docs.nix`](../../docs.nix), [`.github/workflows/id-docs.yml`](../../../../.github/workflows/id-docs.yml), and [`.github/workflows/mcpx-docs.yml`](../../../../.github/workflows/mcpx-docs.yml)
- Capability negotiation and wants protocol: [`pkgs/id/crates/id-caps/WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md)
- Plaza Host ABI v1 contract (`16` `plaza_*` exports + linear `memory`, `plaza_abi_version() -> 1`, paired startup getters `plaza_compiler_dialect_version() -> 1` (`roc-v1`) and `plaza_state_codec_version() -> 1` (`utf8-text-v1`)): [`pkgs/id/examples/roc-world/ABI.md`](../../examples/roc-world/ABI.md)
- Web Wasm ABI v1 (`14` `web_*` exports + linear `memory`, `web_abi_version() -> 1`, `12` required + `2` optional diagnostic exports `web_error_ptr`/`web_error_len`) and native `x64musl` and `arm64musl` 3-callback stdio platform (`roc_init`, `roc_update`, `roc_view`): [`pkgs/id/examples/roc-web-wasm/ABI.md`](../../examples/roc-web-wasm/ABI.md), [`pkgs/id/examples/roc-stdio/platform.roc`](../../examples/roc-stdio/platform.roc)
- Scheduled workflow registry and CI gates: [`doc/fleet-schedule-registry.md`](../../../../doc/fleet-schedule-registry.md), [`.github/workflows/id-check.yml`](../../../../.github/workflows/id-check.yml) (`41 8 * * *` UTC daily + `workflow_dispatch`, `5`-`60` minute per-job timeouts), and [`.github/workflows/id-roc-game.yml`](../../../../.github/workflows/id-roc-game.yml) (`17 7 * * *` UTC daily + `workflow_dispatch`)
- Patch-series exchange: [`doc/living/patch-series-exchange.md`](../../../../doc/living/patch-series-exchange.md)
