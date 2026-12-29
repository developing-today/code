<picture>
    <source srcset="https://raw.githubusercontent.com/leptos-rs/leptos/main/docs/logos/Leptos_logo_Solid_White.svg" media="(prefers-color-scheme: dark)">
    <img src="https://raw.githubusercontent.com/leptos-rs/leptos/main/docs/logos/Leptos_logo_RGB.svg" alt="Leptos Logo">
</picture>

# Leptos Axum Starter Template

This is a template for use with the [Leptos](https://github.com/leptos-rs/leptos) web framework and the [cargo-leptos](https://github.com/akesson/cargo-leptos) tool using [Axum](https://github.com/tokio-rs/axum).

## Creating your template repo

If you don't have `cargo-leptos` installed you can install it with

```bash
cargo install cargo-leptos
```

Then run

```bash
cargo leptos new --git leptos-rs/start-axum
```

to generate a new project template.

```bash
cd {projectname}
```

to go to your newly created project.
Feel free to explore the project structure, but the best place to start with your application code is in `src/app.rs`.
Addtionally, Cargo.toml may need updating as new versions of the dependencies are released, especially if things are not working after a `cargo update`.

## Running your project

```bash
cargo leptos watch
```

## Installing Additional Tools

This package builds on stable Rust with Leptos 0.4.10. If you use `cargo-leptos`, you may also need `cargo-generate` and `sass`.

The stable build was verified with Rust 1.99.0 and Leptos, leptos_axum, leptos_meta, and leptos_router 0.4.10.

1. `rustup toolchain install stable` - make sure you have the stable Rust toolchain
2. `rustup target add wasm32-unknown-unknown` - add the ability to compile Rust to WebAssembly
3. `cargo install cargo-generate` - install `cargo-generate` binary (should be installed automatically in future)
4. `npm install -g sass` - install `dart-sass` (should be optional in future

## Compiling for Release

```bash
cargo leptos build --release
```

Will generate your server binary in target/server/release and your site package in target/site

## Testing Your Project

```bash
cargo leptos end-to-end
```

```bash
cargo leptos end-to-end --release
```

Cargo-leptos uses Playwright as the end-to-end test tool.
Tests are located in end2end/tests directory.

## Executing a Server on a Remote Machine Without the Toolchain

After running a `cargo leptos build --release` the minimum files needed are:

1. The server binary located in `target/server/release`
2. The `site` directory and all files within located in `target/site`

Copy these files to your remote server. The directory structure should be:

```text
start-axum
site/
```

Set the following environment variables (updating for your project as needed):

```text
LEPTOS_OUTPUT_NAME="start-axum"
LEPTOS_SITE_ROOT="site"
LEPTOS_SITE_PKG_DIR="pkg"
LEPTOS_SITE_ADDR="127.0.0.1:3000"
LEPTOS_RELOAD_PORT="3001"
```

Finally, run the server binary.

## Scheduled CI Verification

This crate is audited on a recurring schedule by
[`.github/workflows/cargo-fresh-resolution.yml`](../../.github/workflows/cargo-fresh-resolution.yml) (`cargo fresh-resolution drift`,
cron `23 5 * * 1` — Mondays at 05:23 UTC, plus `workflow_dispatch`; tracked in
#24809 and catalogued in [`doc/fleet-schedule-registry.md`](../../doc/fleet-schedule-registry.md)):

- `basic: committed Cargo locks match manifests (frozen)` fetches the exact
  committed dependency graph for [`pkgs/web-gen-api-axum/Cargo.toml`](Cargo.toml) and
  verifies the committed lockfile without network access or writes.
- `basic: fresh cargo resolution matches committed locks` re-resolves
  [`pkgs/web-gen-api-axum/Cargo.toml`](Cargo.toml) and diffs the result against its committed
  lockfile to surface SemVer drift.
