{
  description = "id - A peer-to-peer file sharing CLI built with Iroh";

  inputs = {
    # Track nixos-unstable (cached on cache.nixos.org) so the id devshell and
    # the root devshell/system all resolve the same tree.
    nixpkgs.url = "github:NixOS/nixpkgs/nixos-unstable";
    systems = {
      url = "github:nix-systems/default";
    };
    rust-overlay = {
      url = "github:oxalica/rust-overlay";
      inputs.nixpkgs.follows = "nixpkgs";
    };
    flake-utils = {
      url = "github:numtide/flake-utils";
      inputs.systems.follows = "systems";
    };
    import-tree.url = "github:vic/import-tree";
    flake-parts = {
      url = "github:hercules-ci/flake-parts";
      inputs.nixpkgs-lib.follows = "nixpkgs";
    };
    bun2nix = {
      url = "github:nix-community/bun2nix";
      inputs = {
        flake-parts.follows = "flake-parts";
        nixpkgs.follows = "nixpkgs";
        systems.follows = "systems";
      };
    };
    # Splits Rust dependency compilation out of check derivations
    # (craneLib.buildDepsOnly -> cargoArtifacts) so parallel Rust checks reuse
    # compiled third-party crates instead of recompiling them on every runner.
    crane = {
      url = "github:ipetkov/crane/01bc1d404a51a0a07e9d8759cd50a7903e218c82";
    };
  };

  outputs =
    args@{
      self,
      nixpkgs,
      rust-overlay,
      flake-utils,
      bun2nix,
      crane,
      # TODO: consider use systems here?
      ...
    }:
    let
      # Root runtime packages can skip duplicate tests; named flake checks
      # keep the same coverage. Standalone builds remain checked by default.
      checkRuntimePackages = args.checkRuntimePackages or true;
      # Single profile source for build-variant feature sets (S2 of
      # #14056): the id-web / id-lib package definitions below take
      # their feature sets from composition/variants.toml, never inline.
      variantsConfig = builtins.fromTOML (builtins.readFile ./composition/variants.toml);
      # The root flake injects its pinned Crane input for NixOS runtime
      # builds; standalone ID flakes use their own pinned Crane input.
      craneInput = args.crane or crane;
    in
    flake-utils.lib.eachDefaultSystem (
      system:
      let
        overlays = [ (import rust-overlay) ];
        pkgs = import nixpkgs { inherit system overlays; };

        # Import shared configuration (includes rustToolchain from rust-overlay)
        nixCommon = import ./nix-common.nix {
          inherit pkgs;
          extraFmtBins = [ bun2nixPkg ];
        };

        # Inherit from shared config
        inherit (nixCommon)
          buildInputs
          opensslEnv
          rustToolchain
          fmtBins
          rocCompiler
          testSslCertFile
          ;

        # Check derivations use focused tool closures instead of the full
        # development shell (which includes Playwright browsers, deployment
        # tools, and unrelated Cargo utilities).
        checkBaseNativeBuildInputs = with pkgs; [
          bash
          coreutils
          diffutils
          findutils
          gnugrep
          gnused
          gawk
          git
          jq
          just
          python3 # variant-features.sh parses composition/variants.toml with tomllib.
        ];
        checkCargoNativeBuildInputs = [
          pkgs.pkg-config
          pkgs.cmake
          pkgs.cargo-nextest
        ];
        checkWebNativeBuildInputs = [ pkgs.bun ];
        checkRocNativeBuildInputs = [
          rocCompiler
          pkgs.zig_0_16
        ];
        # python3 for scripts/variant-features.sh: scripts/build.sh and its
        # fixture suite (scripts/build-sh-test.sh) resolve the variant
        # feature set from composition/variants.toml via `python3 -I`
        # (tomllib). Without it the sandbox fails with
        # "python3: command not found" (id-release exit 127, #16350).
        # Kept per-check (same pattern as roc-test) so checks that never
        # run a Python script keep the lean closure.
        variantFeaturesNativeBuildInputs = [ pkgs.python3 ];

        craneLib =
          if craneInput == null then null else (craneInput.mkLib pkgs).overrideToolchain rustToolchain;

        # Use mold on Linux via Nixpkgs' stdenvAdapter so ld-wrapper (NIX_LDFLAGS /
        # rpath) is preserved and NIX_CFLAGS_LINK = -fuse-ld=mold applies
        # identically across Crane buildDepsOnly, mkCheckWith, and runtime builds
        # without modifying RUSTFLAGS or touching wasm32-unknown-unknown.
        checkStdenvSelector =
          p: if p.stdenv.hostPlatform.isLinux then p.stdenvAdapters.useMoldLinker p.stdenv else p.stdenv;
        checkStdenv = checkStdenvSelector pkgs;

        # Single shared Crane vendor directory so checkCargoArtifacts and every
        # mkCheckWith derivation resolve the exact same /nix/store/...-vendor-cargo-deps
        # paths and epoch mtimes (preventing Cargo from recompiling ~735 crates).
        checkCargoVendorDir = craneLib.vendorCargoDeps {
          cargoLock = ./Cargo.lock;
          outputHashes = {
            "git+https://github.com/dezren39/p2panda?rev=4a8a7ea4b6e0da187108fba9a0085e0f9679aded#4a8a7ea4b6e0da187108fba9a0085e0f9679aded" =
              "sha256-9QbbXbjFMwsGKCYV6BIPOnOqLegGFexDvoph79yNpOQ=";
          };
        };

        # Shared compiled Cargo dependency artifacts (dev/test profile with
        # --all-features) so parallel Rust checks unpack precompiled third-party
        # crates instead of recompiling ~735 crates on every runner.
        checkCargoArtifacts = craneLib.buildDepsOnly {
          pname = "id-check-deps";
          version = "0.1.0";
          src = ./.;
          strictDeps = true;
          stdenv = checkStdenvSelector;
          cargoLock = ./Cargo.lock;
          cargoVendorDir = checkCargoVendorDir;
          CARGO_PROFILE = "";
          CARGO_INCREMENTAL = "0";
          CARGO_PROFILE_TEST_DEBUG = "line-tables-only";
          CARGO_PROFILE_DEV_DEBUG = "line-tables-only";
          cargoExtraArgs = "--locked --all-features";
          doCheck = true;
          dontUseCmakeConfigure = true;
          buildInputs = if pkgs.stdenv.hostPlatform.isDarwin then [ pkgs.openssl ] else buildInputs;
          nativeBuildInputs = [
            pkgs.pkg-config
            pkgs.cmake
            rustToolchain
          ];
          inherit (opensslEnv)
            OPENSSL_DIR
            OPENSSL_LIB_DIR
            OPENSSL_INCLUDE_DIR
            PKG_CONFIG_PATH
            ;
        };

        # Shared Crane ci-check profile (opt-level = 3, lto = false,
        # codegen-units = 256) dependencies for id-web-unchecked and
        # signedWorldFixture in id-e2e-nightly.yml so E2E/VM builds skip
        # release LTO and cache compiled third-party crates across runs.
        idWebUncheckedCommonArgs = {
          pname = "id";
          version = "0.1.0";
          src = ./.;
          strictDeps = true;
          stdenv = checkStdenvSelector;
          cargoLock = ./Cargo.lock;
          cargoVendorDir = checkCargoVendorDir;
          CARGO_PROFILE = "ci-check";
          CARGO_INCREMENTAL = "0";
          cargoExtraArgs =
            "--locked -p id --features " + builtins.concatStringsSep "," variantsConfig.variant.web.features;
          buildInputs = [ pkgs.openssl ];
          nativeBuildInputs = [
            pkgs.pkg-config
            pkgs.cmake
            rustToolchain
          ];
          env = {
            inherit (opensslEnv)
              OPENSSL_DIR
              OPENSSL_LIB_DIR
              OPENSSL_INCLUDE_DIR
              PKG_CONFIG_PATH
              ;
          };
          doCheck = false;
          dontUseCmakeConfigure = true;
        };
        idWebUncheckedCargoArtifacts =
          if craneLib != null then craneLib.buildDepsOnly idWebUncheckedCommonArgs else null;

        # Root runtime packages use Crane's separate dependency derivation so
        # source-only changes rebuild the ID workspace without recompiling its
        # registry/git dependencies. Standalone checked packages keep the
        # established buildRustPackage path below.
        mkCraneRuntime =
          {
            pname,
            cargoExtraArgs,
            nativeBuildInputs,
            buildInputs ? [ pkgs.openssl ],
            meta,
            buildArgs ? { },
          }:
          let
            commonArgs = {
              inherit pname cargoExtraArgs;
              version = "0.1.0";
              src = ./.;
              strictDeps = true;
              stdenv = checkStdenvSelector;
              cargoLock = ./Cargo.lock;
              cargoVendorDir = checkCargoVendorDir;
              inherit buildInputs;
              # The dependency derivation needs the same native tools and
              # OpenSSL metadata as the runtime compile, but not web assets.
              nativeBuildInputs = [
                pkgs.pkg-config
                pkgs.cmake
                rustToolchain
              ];
              env = {
                inherit (opensslEnv)
                  OPENSSL_DIR
                  OPENSSL_LIB_DIR
                  OPENSSL_INCLUDE_DIR
                  PKG_CONFIG_PATH
                  ;
              };
              # Runtime builds deliberately omit test artifacts; named checks
              # below continue to compile and run their own test targets.
              doCheck = false;
              # buildDepsOnly must not run the CMake configure hook: the
              # dependency derivation only compiles Cargo deps (cmake is a
              # native tool for downstream crates, not a configure step here).
              dontUseCmakeConfigure = true;
            };
            cargoArtifacts = craneLib.buildDepsOnly commonArgs;
          in
          craneLib.buildPackage (
            commonArgs
            // {
              inherit
                cargoArtifacts
                buildInputs
                nativeBuildInputs
                meta
                ;
            }
            // buildArgs
          );

        # Pre-fetch bun dependencies for sandbox builds (no network access)
        bun2nixPkg = bun2nix.packages.${system}.default;
        bunDeps = bun2nixPkg.fetchBunDeps {
          bunNix = ./web/bun.nix;
        };
        # The pinned hook copies the cache out of the Nix store but keeps
        # read-only directory modes. Bun needs to rename extracted entries
        # inside scope directories (for example @shikijs) during installation.
        # Change only copied directories, not the store or package files.
        postBunSetInstallCacheDirPhase = ''
          find "$BUN_INSTALL_CACHE_DIR" -type d -exec chmod u+w {} +
        '';
        e2eBunDeps = bun2nixPkg.fetchBunDeps {
          bunNix = ./e2e/bun.nix;
        };

        # Shared prebuilt web/dist and roc-world host.wasm derivations so
        # checks and runtime builds stage cached artifacts instead of
        # re-running Bun/Tailwind and Zig/Roc compilation inline.
        # Sandboxed derivations must use the patchelf'd nixpkgs pkgs.bun,
        # never bunPinned (#13751): bunPinned requires /lib64/ld-linux.
        webDist = pkgs.stdenv.mkDerivation {
          name = "id-web-dist";
          # Reuse the existing web dependencies. The test entrypoint must
          # never enter web/dist, the production manifest or the Rust embed.
          outputs = [
            "out"
            "measureTests"
          ];
          src = pkgs.lib.fileset.toSource {
            root = ./.;
            fileset = pkgs.lib.fileset.unions [
              ./web
              ./browser/src/indexeddb_store.ts
              ./contract/shell-contract.v1.json
              ./crates/id-web/src/templates.rs
            ];
          };
          nativeBuildInputs = [
            pkgs.bun
            bun2nixPkg.hook
          ];
          inherit bunDeps postBunSetInstallCacheDirPhase;
          bunRoot = "web";
          bunInstallFlags = [ "--linker=hoisted" ];
          dontUseBunBuild = true;
          dontUseBunCheck = true;
          dontUseBunInstall = true;
          buildPhase = ''
            runHook preBuild
            export HOME=$(mktemp -d)
            # @tailwindcss/cli uses @parcel/watcher (native module) which needs libstdc++
            export LD_LIBRARY_PATH="${pkgs.stdenv.cc.cc.lib}/lib''${LD_LIBRARY_PATH:+:$LD_LIBRARY_PATH}"
            (cd web && bun run build)
            bun build --target=browser --format=esm web/src/wrap.ts --outfile="$TMPDIR/wrap-measurement.mjs"
            runHook postBuild
          '';
          installPhase = ''
            runHook preInstall
            cp -r web/dist "$out"
            install -Dm644 "$TMPDIR/wrap-measurement.mjs" "$measureTests/wrap-measurement.mjs"
            runHook postInstall
          '';
        };
        stageWebDist = ''
          rm -rf web/dist
          cp -r --no-preserve=mode,timestamps "${webDist}" web/dist
          find web/dist -exec touch {} +
        '';

        # zig is named by path (not in nativeBuildInputs) because its setup
        # hook replaces the default buildPhase (see nix-common.nix).
        rocWasmHost = pkgs.stdenv.mkDerivation {
          name = "id-roc-world-host-wasm";
          src = ./examples/roc-world;
          nativeBuildInputs = [ rocCompiler ];
          buildPhase = ''
            runHook preBuild
            export HOME=$(mktemp -d)
            export ZIG_GLOBAL_CACHE_DIR="$TMPDIR/zig-global-cache"
            ROC=${rocCompiler}/bin/roc ZIG=${pkgs.zig_0_16}/bin/zig bash ./build-host.sh
            runHook postBuild
          '';
          installPhase = ''
            runHook preInstall
            install -Dm644 targets/wasm32/host.wasm "$out/host.wasm"
            runHook postInstall
          '';
        };
        stageRocWasmHost = ''
          # rocWasmHost builds only examples/roc-world. Its sibling mirror
          # cannot see the other platforms until the whole tree is staged.
          for platform in world html gopher gemini telnet ssh; do
            install -Dm644 "${rocWasmHost}/host.wasm" "examples/roc-$platform/targets/wasm32/host.wasm"
          done
        '';

        # Pre-built integration test binary for NixOS VM tests.
        # Compiles `cargo test --test cli_integration --no-run` in the sandbox,
        # producing a standalone test binary that can be executed inside a VM
        # where networking is available (serve_tests need bind/listen).
        integrationTestRunner = checkStdenv.mkDerivation {
          name = "id-integration-test-runner";
          src = ./.;
          inherit buildInputs;
          nativeBuildInputs = [
            rustToolchain
            pkgs.pkg-config
            pkgs.cmake
            pkgs.jq
            craneLib.configureCargoCommonVarsHook
            craneLib.configureCargoVendoredDepsHook
            craneLib.inheritCargoArtifactsHook
            (pkgs.lib.getBin pkgs.zstd)
            pkgs.gnutar
          ];
          # Match the check runner's linker, vendor paths and Cargo profile
          # so the same all-features dependency artifacts are reusable.
          cargoVendorDir = checkCargoVendorDir;
          cargoArtifacts = checkCargoArtifacts;
          CARGO_INCREMENTAL = "0";
          CARGO_PROFILE_TEST_DEBUG = "line-tables-only";
          CARGO_PROFILE_DEV_DEBUG = "line-tables-only";
          inherit (opensslEnv) OPENSSL_DIR;
          inherit (opensslEnv) OPENSSL_LIB_DIR;
          inherit (opensslEnv) OPENSSL_INCLUDE_DIR;
          inherit (opensslEnv) PKG_CONFIG_PATH;
          dontUseCmakeConfigure = true;

          buildPhase = ''
            runHook preBuild
            export HOME=$(mktemp -d)
            export CARGO_HOME="''${CARGO_HOME:-$HOME/.cargo}"
            export CARGO_TARGET_DIR="''${CARGO_TARGET_DIR:-$PWD/target}"

            ${stageWebDist}

            # Build only the root `id` package's integration test binary (--no-run:
            # compile only, don't execute). Other workspace members (e.g. id-store)
            # also define a `cli_integration` test target, so capture the exact
            # executable emitted by cargo instead of globbing target/debug/deps.
            # --all-features includes web feature for serve web port tests.
            cargo test --locked -p id --all-features --test cli_integration --no-run \
              --message-format=json-render-diagnostics > "$TMPDIR/cargo-messages.jsonl"
            TEST_BIN=$(jq -r 'select(.reason == "compiler-artifact" and .target.name == "cli_integration" and .executable != null) | .executable' "$TMPDIR/cargo-messages.jsonl")
            if [ -z "$TEST_BIN" ]; then
              echo "ERROR: Could not find cli_integration executable in cargo JSON output"
              exit 1
            fi
            if [ "$(printf '%s\n' "$TEST_BIN" | wc -l)" -ne 1 ]; then
              echo "ERROR: Expected exactly one cli_integration executable, got:"
              printf '%s\n' "$TEST_BIN"
              exit 1
            fi
            printf '%s\n' "$TEST_BIN" > "$TMPDIR/cli_integration_test_bin"
            runHook postBuild
          '';
          installPhase = ''
            mkdir -p $out/bin $out/share/id-test
            TEST_BIN=$(cat "$TMPDIR/cli_integration_test_bin")
            if [ -z "$TEST_BIN" ] || [ ! -x "$TEST_BIN" ]; then
              echo "ERROR: cli_integration test binary missing or not executable: '$TEST_BIN'"
              exit 1
            fi
            cp "$TEST_BIN" $out/bin/cli_integration_test
            cp -r examples $out/share/id-test/examples
            cp -r apps $out/share/id-test/apps
          '';
        };

        # Test-only signed example, built but never started in the Nix sandbox.
        # Explicit installation is required: Cargo examples are not normal bins.
        signedWorldFixture = checkStdenv.mkDerivation {
          name = "id-signed-world-e2e-fixture";
          src = ./.;
          CARGO_INCREMENTAL = "0";
          buildInputs = [ pkgs.openssl ];
          cargoVendorDir = checkCargoVendorDir;
          cargoArtifacts = idWebUncheckedCargoArtifacts;
          nativeBuildInputs = [
            rustToolchain
            pkgs.pkg-config
            pkgs.cmake
            craneLib.configureCargoCommonVarsHook
            craneLib.configureCargoVendoredDepsHook
            craneLib.inheritCargoArtifactsHook
            (pkgs.lib.getBin pkgs.zstd)
            pkgs.gnutar
          ];
          inherit (opensslEnv)
            OPENSSL_DIR
            OPENSSL_LIB_DIR
            OPENSSL_INCLUDE_DIR
            PKG_CONFIG_PATH
            ;
          dontUseCmakeConfigure = true;
          buildPhase = ''
            runHook preBuild
            export HOME=$(mktemp -d)
            export CARGO_HOME="''${CARGO_HOME:-$HOME/.cargo}"
            export CARGO_TARGET_DIR="''${CARGO_TARGET_DIR:-$PWD/target}"
            ${stageWebDist}
            cargo build --locked -p id-web --example signed_world_e2e --profile ci-check
            runHook postBuild
          '';
          installPhase = ''
            runHook preInstall
            install -Dm755 "''${CARGO_TARGET_DIR:-target}/ci-check/examples/signed_world_e2e" $out/bin/signed_world_e2e
            runHook postInstall
          '';
        };

        # Pre-built e2e test directory with all dependencies installed.
        # Used by the NixOS VM Playwright test (nixos-playwright-e2e) where
        # the test runner needs to be a self-contained nix store path that
        # gets copied into a writable directory inside the VM.
        e2eTestRunner = pkgs.stdenv.mkDerivation {
          name = "id-e2e-runner";
          src = ./e2e;
          nativeBuildInputs = [ pkgs.bun ];
          buildPhase = ''
            E2E_CACHE_DIR=$(mktemp -d)
            cp -r "${e2eBunDeps}"/share/bun-cache/. "$E2E_CACHE_DIR"
            BUN_INSTALL_CACHE_DIR="$E2E_CACHE_DIR" \
              bun install --frozen-lockfile --linker=hoisted
          '';
          installPhase = ''
            mkdir -p $out/web/src
            cp ${webDist.measureTests}/wrap-measurement.mjs "$out/"
            cp -r . $out/
            # offline-service-worker.spec.ts imports ../../web/src/sw-policy (pure, zero imports).
            # Bundle it into $out/web/src so id-e2e-runner stays self-contained inside NixOS VMs.
            cp ${./web/src/sw-policy.ts} $out/web/src/sw-policy.ts
            substituteInPlace $out/tests/offline-service-worker.spec.ts \
              --replace-fail '"../../web/src/sw-policy"' '"../web/src/sw-policy"'
          '';
        };

        # Same pinned toolchain plus the wasm32-unknown-unknown target
        # (#7904): rust-toolchain.toml carries no targets, so the stock
        # toolchain cannot rebuild examples/rust-counter/counter.wasm;
        # the rebuild check below needs this override.
        rustToolchainWasm = rustToolchain.override {
          targets = [ "wasm32-unknown-unknown" ];
        };

        # Helpers keep each check's derivation focused on the tools and
        # generated assets it actually consumes. Full CI checks retain the
        # defaults; static, native-shell, and web-only checks avoid building
        # unrelated Cargo, Bun, and Roc artifacts.
        mkCheck = name: justCmd: mkCheckWith { inherit name justCmd; };
        mkCheckLean =
          name: justCmd:
          mkCheckWith {
            inherit name justCmd;
            needsCargoSetup = false;
            needsRustToolchain = false;
            needsBuildInputs = false;
            installWebDeps = false;
            buildWebAssets = false;
            compileRocWorldHost = false;
          };
        mkCheckRustOnly =
          name: justCmd:
          mkCheckWith {
            inherit name justCmd;
            needsCargoSetup = false;
            needsBuildInputs = false;
            installWebDeps = false;
            buildWebAssets = false;
            compileRocWorldHost = false;
          };
        mkCheckBiome =
          name: justCmd:
          mkCheckWith {
            inherit name justCmd;
            needsCargoSetup = false;
            needsRustToolchain = false;
            needsBuildInputs = false;
            installWebDeps = false;
            buildWebAssets = false;
            compileRocWorldHost = false;
            extraNativeBuildInputs = [ pkgs.biome ];
          };
        mkCheckCargoOnly =
          name: justCmd:
          mkCheckWith {
            inherit name justCmd;
            installWebDeps = false;
            buildWebAssets = false;
            compileRocWorldHost = false;
          };
        # rust-embed requires its directory at compile time. These debug
        # checks never serve the bundled UI. Real asset consumers, including
        # integrationTestRunner and test-unit, keep the webDist derivation.
        mkCheckWithoutWebBundle =
          name:
          mkCheckWith {
            inherit name;
            justCmd = name;
            buildWebAssets = false;
            compileRocWorldHost = false;
            beforeCheck = "mkdir -p web/dist";
          };
        mkCheckWebOnly =
          name: justCmd:
          mkCheckWith {
            inherit name justCmd;
            needsCargoSetup = false;
            needsRustToolchain = false;
            needsBuildInputs = false;
            installWebDeps = true;
            buildWebAssets = false;
            compileRocWorldHost = false;
          };

        # Shard membership changes with test weights. Supply just the design
        # inputs used by the member tests, independent of their assigned lane.
        # The fixtures live outside this subflake's source root, so embed their
        # contents in store files while evaluating the flake. This keeps the
        # shard derivations' inputs self-contained in Nix sandboxes.
        testDesignFixtures = pkgs.runCommand "id-test-design-fixtures" { } ''
          mkdir -p $out/d5 $out/vfs $out/relay/iroh-relay.service.d
          cp ${pkgs.writeText "id-d5-graph.json" (builtins.readFile ../../doc/2026-11-25T02-40-00Z_design_id-apps_d5_link-display/fixtures/graph.json)} $out/d5/graph.json
          cp ${pkgs.writeText "id-d5-expected.json" (builtins.readFile ../../doc/2026-11-25T02-40-00Z_design_id-apps_d5_link-display/fixtures/expected.json)} $out/d5/expected.json
          cp ${pkgs.writeText "id-d5-floor-expected.json" (builtins.readFile ../../doc/2026-11-25T02-40-00Z_design_id-apps_d5_link-display/fixtures/floor_expected.json)} $out/d5/floor_expected.json
          cp ${pkgs.writeText "id-vfs-location-v1.json" (builtins.readFile ../../doc/2026-11-25T01-14-10Z_design_atlas_vfs_h1_location_profile_14177/fixtures/vfs-location-v1.json)} $out/vfs/vfs-location-v1.json
          cp ${pkgs.writeText "id-relay-vps-conf" (builtins.readFile ../../doc/2026-10-11T03-44-33Z_design_groups_events_delegation/connectivity/relay/iroh-relay.service.d/vps.conf)} $out/relay/iroh-relay.service.d/vps.conf
          cp ${pkgs.writeText "id-relay-vps-toml" (builtins.readFile ../../doc/2026-10-11T03-44-33Z_design_groups_events_delegation/connectivity/relay/vps.toml)} $out/relay/vps.toml
          cp ${pkgs.writeText "id-relay-service" (builtins.readFile ../../doc/2026-10-11T03-44-33Z_design_groups_events_delegation/connectivity/relay/iroh-relay.service)} $out/relay/iroh-relay.service
          cp ${pkgs.writeText "id-relay-tunnel-toml" (builtins.readFile ../../doc/2026-10-11T03-44-33Z_design_groups_events_delegation/connectivity/relay/tunnel.toml)} $out/relay/tunnel.toml
          cp ${pkgs.writeText "id-relay-kit-toml" (builtins.readFile ../../doc/2026-10-11T03-44-33Z_design_groups_events_delegation/connectivity/relay/relay.kit.toml)} $out/relay/relay.kit.toml
        '';
        stageDesignFixtures = ''
          # The D5 graph tests read golden JSON files through
          # pkgs/id/doc, which dangles in this package-only source.
          # Materialize the canonical fixtures before cargo test.
          if [ -L doc ]; then rm doc; fi
          mkdir -p doc/2026-11-25T02-40-00Z_design_id-apps_d5_link-display/fixtures
          cp ${testDesignFixtures}/d5/graph.json \
            doc/2026-11-25T02-40-00Z_design_id-apps_d5_link-display/fixtures/graph.json
          cp ${testDesignFixtures}/d5/expected.json \
            doc/2026-11-25T02-40-00Z_design_id-apps_d5_link-display/fixtures/expected.json
          cp ${testDesignFixtures}/d5/floor_expected.json \
            doc/2026-11-25T02-40-00Z_design_id-apps_d5_link-display/fixtures/floor_expected.json
          export ID_TEST_VFS_DESIGN=${testDesignFixtures}/vfs/vfs-location-v1.json
          export ID_TEST_RELAY_DESIGN=${testDesignFixtures}/relay
        '';

        mkCheckWith =
          {
            name,
            justCmd ? null,
            checkCommand ? null,
            extraNativeBuildInputs ? [ ],
            beforeCheck ? "",
            needsCargoSetup ? true,
            useSharedCargoArtifacts ? needsCargoSetup,
            needsRustToolchain ? true,
            needsBuildInputs ? true,
            installWebDeps ? false,
            buildWebAssets ? true,
            compileRocWorldHost ? true,
          }:
          (if needsCargoSetup then checkStdenv else pkgs.stdenv).mkDerivation (
            {
              name = "id-${name}";
              # Every check builds its own debug test binaries in parallel on a
              # runner with limited disk. Full debuginfo and the incremental cache
              # filled the disk (ENOSPC, then a linker bus error). Line tables keep
              # file:line in panics and backtraces.
              CARGO_INCREMENTAL = "0";
              CARGO_PROFILE_TEST_DEBUG = "line-tables-only";
              CARGO_PROFILE_DEV_DEBUG = "line-tables-only";
              # Fake-compiler probe tests need a real interpreter for their
              # shebang in the sandbox, where /bin/sh does not exist (#5926).
              ID_TEST_FAKE_SH = "${pkgs.stdenv.shell}";
              # The sandbox has no system CA store, so a reqwest client
              # constructed by a test loads zero root certificates and
              # the http_fetch schedule tests panic (#12608);
              # rustls-native-certs honours SSL_CERT_FILE.
              SSL_CERT_FILE = testSslCertFile;
              src = ./.;
              buildInputs =
                if !needsBuildInputs then
                  [ ]
                else if pkgs.stdenv.hostPlatform.isDarwin then
                  [ pkgs.openssl ]
                else
                  buildInputs;
              nativeBuildInputs =
                checkBaseNativeBuildInputs
                ++ pkgs.lib.optionals needsRustToolchain [ rustToolchain ]
                ++ pkgs.lib.optionals needsCargoSetup (
                  checkCargoNativeBuildInputs
                  ++ [
                    craneLib.configureCargoCommonVarsHook
                    craneLib.configureCargoVendoredDepsHook
                  ]
                )
                ++ pkgs.lib.optionals useSharedCargoArtifacts [
                  # Standalone stdenv checks supply the tools Crane normally
                  # adds in mkCargoDerivation for target.tar.zst extraction.
                  craneLib.inheritCargoArtifactsHook
                  (pkgs.lib.getBin pkgs.zstd)
                  pkgs.gnutar
                ]
                ++ pkgs.lib.optionals installWebDeps (checkWebNativeBuildInputs ++ [ bun2nixPkg.hook ])
                ++ pkgs.lib.optionals compileRocWorldHost checkRocNativeBuildInputs
                ++ extraNativeBuildInputs;
              inherit (opensslEnv) OPENSSL_DIR;
              inherit (opensslEnv) OPENSSL_LIB_DIR;
              inherit (opensslEnv) OPENSSL_INCLUDE_DIR;
              inherit (opensslEnv) PKG_CONFIG_PATH;

              dontUseBunBuild = true;
              dontUseBunCheck = true;
              dontUseBunInstall = true;
              dontUseCmakeConfigure = true;

              buildPhase = ''
                export HOME=$(mktemp -d)
                export CARGO_HOME="''${CARGO_HOME:-$HOME/.cargo}"
                ${pkgs.lib.optionalString useSharedCargoArtifacts ''export CARGO_TARGET_DIR="''${CARGO_TARGET_DIR:-$PWD/target}"''}

                ${if buildWebAssets then stageWebDist else ""}

                ${if compileRocWorldHost then stageRocWasmHost else ""}

                ${pkgs.lib.optionalString (pkgs.lib.hasPrefix "test-shard-" name) stageDesignFixtures}

                ${beforeCheck}

                ${if checkCommand != null then checkCommand else "just ${justCmd}"}
              '';
              installPhase = ''
                mkdir -p $out
                echo "${name} passed at $(date)" > $out/result.txt
              '';
            }
            // pkgs.lib.optionalAttrs (name == "native-shell-suite" || name == "test-tui-shell") {
              # Exercise the same file closure and host as the packaged binary.
              ID_CARTRIDGE_ROOT = cartridgeAssets;
              ID_CARTRIDGE_NODE = "${pkgs.nodejs_24}/bin/node";
            }
            // pkgs.lib.optionalAttrs needsCargoSetup { cargoVendorDir = checkCargoVendorDir; }
            // pkgs.lib.optionalAttrs useSharedCargoArtifacts { cargoArtifacts = checkCargoArtifacts; }
            // pkgs.lib.optionalAttrs installWebDeps {
              inherit bunDeps;
              bunRoot = "web";
              bunInstallFlags = [ "--linker=hoisted" ];
            }
          );

        # Helper to create a script that runs in the project directory
        mkScript =
          name: script:
          pkgs.writeShellScriptBin name ''
            cd ${self}
            export OPENSSL_DIR="${opensslEnv.OPENSSL_DIR}"
            export OPENSSL_LIB_DIR="${opensslEnv.OPENSSL_LIB_DIR}"
            export OPENSSL_INCLUDE_DIR="${opensslEnv.OPENSSL_INCLUDE_DIR}"
            export PKG_CONFIG_PATH="${opensslEnv.PKG_CONFIG_PATH}"
            ${script}
          '';

        # Helper to create a runnable app with metadata
        mkApp =
          drv:
          {
            description ? drv.name,
          }:
          {
            type = "app";
            program = "${drv}/bin/${drv.name}";
            meta = commonMeta // {
              inherit description;
            };
          };

        # The standard Cargo hook copies the whole release tree before
        # checking, exhausting CI disk on deps/*.rlib (#29822). Tests use
        # ci-check, so the release outputs are still intact at install time.
        buildIdRuntime =
          args:
          pkgs.rustPlatform.buildRustPackage (
            args
            // pkgs.lib.optionalAttrs pkgs.stdenv.hostPlatform.isLinux {
              idCargoTarget = pkgs.stdenv.targetPlatform.rust.cargoShortTarget;
              installPhase = builtins.readFile ./nix/install-runtime.sh;
              # #29822: a single cargo test held thousands of integration
              # executables until the end of the build. Limit their lifetime
              # without changing the release build or the ci-check profile.
              idCheckFeatures = pkgs.lib.concatStringsSep "," args.buildFeatures;
              idCheckDefaults = if args.buildNoDefaultFeatures or false then "no" else "yes";
              idCheckFlags = builtins.toJSON args.checkFlags;
              checkPhase = ''
                runHook preCheck
                ${pkgs.python3}/bin/python3 -I ${./nix/check-runtime.py}
                runHook postCheck
              '';
            }
          );

        # Common metadata for all apps and packages
        commonMeta = {
          homepage = "https://github.com/developing-today/code";
          license = with pkgs.lib.licenses; [
            mit
            asl20
          ];
        };

        # Native shell (F13.6, #12819): the installable Bevy client. Keep
        # Linux first in the platform order, and add the Apple-Silicon Darwin
        # package as the next desktop leg. A separate output means the default
        # `id` packages never acquire Bevy; tests stay in test-native-shell.
        cartridgeAssets = pkgs.lib.fileset.toSource {
          root = ../id-explorer;
          fileset = pkgs.lib.fileset.unions (
            map (file: ../id-explorer + "/${file}") (
              pkgs.lib.filter (file: file != "") (
                pkgs.lib.splitString "\n" (builtins.readFile ./cartridges/assets.txt)
              )
            )
          );
        };
        nativeShellPackages =
          (pkgs.lib.optionalAttrs (pkgs.stdenv.hostPlatform.isLinux || system == "aarch64-darwin") {
            id-native-shell = pkgs.rustPlatform.buildRustPackage {
              pname = "id-native-shell";
              ID_CARTRIDGE_ROOT = cartridgeAssets;
              ID_CARTRIDGE_NODE = "${pkgs.nodejs_24}/bin/node";
              version = "0.1.0";
              src = ./.;

              cargoLock = {
                lockFile = ./Cargo.lock;
                outputHashes = {
                  "p2panda-core-0.7.1" = "sha256-9QbbXbjFMwsGKCYV6BIPOnOqLegGFexDvoph79yNpOQ=";
                };
              };

              cargoBuildFlags = [
                "-p"
                "id-native-shell"
              ];
              doCheck = false;
              dontUseCmakeConfigure = true;

              # The Bevy window/render system libraries and runtime loader are
              # Linux-only. Darwin uses its native frameworks and only needs
              # OpenSSL from this package's explicit build inputs.
              buildInputs = if pkgs.stdenv.hostPlatform.isLinux then buildInputs else [ pkgs.openssl ];
              nativeBuildInputs = [
                pkgs.pkg-config
                pkgs.cmake
                pkgs.makeWrapper
                rustToolchain
              ];

              inherit (opensslEnv) OPENSSL_DIR;
              inherit (opensslEnv) OPENSSL_LIB_DIR;
              inherit (opensslEnv) OPENSSL_INCLUDE_DIR;

              # winit and wgpu dlopen these at runtime on Linux. Darwin links
              # against its native windowing and Metal frameworks instead.
              postFixup = pkgs.lib.optionalString pkgs.stdenv.hostPlatform.isLinux ''
                wrapProgram $out/bin/id-native-shell \
                  --prefix LD_LIBRARY_PATH : ${
                    pkgs.lib.makeLibraryPath [
                      pkgs.wayland
                      pkgs.libxkbcommon
                      pkgs.xorg.libX11
                      pkgs.xorg.libXcursor
                      pkgs.xorg.libXrandr
                      pkgs.xorg.libXi
                      pkgs.vulkan-loader
                    ]
                  }
              '';

              meta = commonMeta // {
                description = "Native reference shell for id: a Bevy client speaking the F13.1 shell contract";
                mainProgram = "id-native-shell";
                platforms =
                  if pkgs.stdenv.hostPlatform.isLinux then pkgs.lib.platforms.linux else [ "aarch64-darwin" ];
              };
            };
          })
          // (pkgs.lib.optionalAttrs pkgs.stdenv.hostPlatform.isLinux {
            # TUI shell (phase-14, #12819 slice 4): a separate terminal
            # client package. Keep it outside the default id package, just
            # like the native Bevy shell; its own gate runs test-tui-shell.
            id-tui-shell = pkgs.rustPlatform.buildRustPackage {
              pname = "id-tui-shell";
              ID_CARTRIDGE_ROOT = cartridgeAssets;
              ID_CARTRIDGE_NODE = "${pkgs.nodejs_24}/bin/node";
              version = "0.1.0";
              src = ./.;

              cargoLock = {
                lockFile = ./Cargo.lock;
                outputHashes = {
                  "p2panda-core-0.7.1" = "sha256-9QbbXbjFMwsGKCYV6BIPOnOqLegGFexDvoph79yNpOQ=";
                };
              };

              cargoBuildFlags = [
                "-p"
                "id-tui-shell"
              ];
              doCheck = false;
              dontUseCmakeConfigure = true;
              inherit buildInputs;
              nativeBuildInputs = [
                pkgs.pkg-config
                pkgs.cmake
                rustToolchain
              ];

              inherit (opensslEnv) OPENSSL_DIR;
              inherit (opensslEnv) OPENSSL_LIB_DIR;
              inherit (opensslEnv) OPENSSL_INCLUDE_DIR;

              meta = commonMeta // {
                description = "Terminal UI reference shell for id, packaged separately from the server";
                mainProgram = "id-tui-shell";
                platforms = pkgs.lib.platforms.linux;
              };
            };
          });

        # ─── Dynamic app generation from justfile ──────────────────────────
        #
        # Apps are generated from just-recipes.json (produced by `just just-recipes`).
        # To add a new nix app: add a recipe to the justfile, run `just lockfiles`,
        # and the app appears automatically as `nix run .#<recipe-name>`.
        #
        justRecipes = builtins.fromJSON (builtins.readFile ./just-recipes.json);

        # Build a nix app from a just recipe
        mkRecipeApp =
          name: recipe:
          let
            hasParams = (builtins.length (recipe.parameters or [ ])) > 0;
            script = if hasParams then ''just ${name} "$@"'' else "just ${name}";
            # The or-default catches a missing doc attr but not an explicit null
            # (just-recipes.json emits "doc": null) -- coalesce both (#5651).
            description = if (recipe.doc or null) == null then name else recipe.doc;
          in
          mkApp (mkScript name script) { inherit description; };

        # Build a nix app from a just alias (uses target recipe's doc and params)
        mkAliasApp =
          name: alias:
          let
            targetRecipe = justRecipes.recipes.${alias.target};
          in
          mkRecipeApp name targetRecipe;

        # Filter: exclude private recipes and 'default' (handled separately)
        filterPublicRecipes =
          recipes:
          pkgs.lib.filterAttrs (name: recipe: !(recipe.private or false) && name != "default") recipes;

        publicRecipes = filterPublicRecipes justRecipes.recipes;

        # Admit aliases only when their target is a public recipe and their
        # name cannot shadow a recipe or a manually defined app.
        filterAliasApps =
          recipes: aliases: reservedNames:
          let
            publicTargets = filterPublicRecipes recipes;
          in
          pkgs.lib.filterAttrs (
            name: alias:
            builtins.hasAttr (alias.target or "") publicTargets
            && !(builtins.hasAttr name recipes)
            && !(builtins.elem name reservedNames)
          ) aliases;

        publicAliases = filterAliasApps justRecipes.recipes (justRecipes.aliases or { }) [
          "default"
          "just"
        ];

      in
      {
        # Development shell: nix develop
        devShells.default = pkgs.mkShell {
          inherit buildInputs;
          # Pristine bun for the shell (#13337); the shared set carries
          # the patchelf'd nixpkgs bun for the sandbox (#13751).
          nativeBuildInputs = nixCommon.shellNativeBuildInputs;
          inherit (nixCommon) shellHook TREEFMT_TREE_ROOT_CMD;

          inherit (opensslEnv) OPENSSL_DIR;
          inherit (opensslEnv) OPENSSL_LIB_DIR;
          inherit (opensslEnv) OPENSSL_INCLUDE_DIR;
          inherit (opensslEnv) PKG_CONFIG_PATH;
        };

        # =======================================================================
        # Formatter: nix fmt
        # Uses treefmt to orchestrate rustfmt + biome + prettier + nixfmt + statix + shfmt + taplo + just
        # =======================================================================
        formatter = pkgs.writeShellScriptBin "formatter" ''
          export PATH="${pkgs.lib.makeBinPath fmtBins}:$PATH"
          # fix = strip-whitespace + lockfiles + fmt (treefmt with --config-file/--tree-root)
          just fix "$@"
        '';

        # =======================================================================
        # Checks: nix flake check -L
        # Uses 'ci' command (read-only, no auto-fix modifications)
        # =======================================================================
        checks =
          let
            mkCheckAggregate =
              name: members:
              pkgs.linkFarm name (
                map (member: {
                  name = member;
                  path = individualChecks.${member};
                }) members
              );
            # #29822: the full check compiled the identical release crash
            # binary five times. Keep all five recipes and their filters in
            # one build directory. A failure still runs the other recipes
            # for diagnostics and fails the entire derivation.
            crashGateSuite = mkCheckWith {
              name = "crash-gate-suite";
              useSharedCargoArtifacts = false;
              compileRocWorldHost = false;
              checkCommand = ''
                failed=0
                for recipe in crash-gate crash-gate-sampled crash-gate-sweep crash-gate-control crash-gate-ingest; do
                  echo "Running $recipe"
                  just "$recipe" || failed=1
                done
                test "$failed" -eq 0
              '';
            };
            # Non-default Bevy/native-shell members compile ~400 extra crates.
            # Run clippy and tests together in one build directory so each
            # pair compiles those crates once instead of twice on separate VMs.
            mkPairSuite =
              name: clippyRecipe: testRecipe:
              mkCheckWith {
                inherit name;
                installWebDeps = false;
                buildWebAssets = false;
                compileRocWorldHost = false;
                checkCommand = ''
                  failed=0
                  for recipe in ${clippyRecipe} ${testRecipe}; do
                    echo "Running $recipe"
                    just "$recipe" || failed=1
                  done
                  test "$failed" -eq 0
                '';
              };
            nativeShellSuite = mkPairSuite "native-shell-suite" "clippy-native-shell" "test-native-shell";
            bevyBridgeSuite = mkPairSuite "bevy-bridge-suite" "clippy-bevy-bridge" "test-bevy-bridge";
            bevyPresenterSuite =
              mkPairSuite "bevy-presenter-suite" "clippy-bevy-presenter"
                "test-bevy-presenter";
            individualChecks = {
              # CI-safe checks (read-only): cargo-fmt-check web-fmt-check clippy-lint web-lint test-sandbox test-crate-integration test-web-unit test-web-typecheck roc-test roc-examples doc build release
              # NixOS VM integration tests (Linux only): nixos-serve nixos-world-host nixos-e2e
              # Nix flake check builds all named checks as well as default.
              # Use a link farm so the aggregate depends on those same results
              # instead of rerunning the full CI recipe in a second derivation.

              # Individual checks
              # python3 via variantFeaturesNativeBuildInputs: just build /
              # just release run scripts/build.sh, which resolves the
              # variant feature set with scripts/variant-features.sh
              # (`python3 -I`, tomllib). The lean sandbox has no python3
              # otherwise (id-release exit 127, #16350).
              build = mkCheckWith {
                name = "build";
                justCmd = "build";
                compileRocWorldHost = false;
                extraNativeBuildInputs = variantFeaturesNativeBuildInputs;
              };
              release = mkCheckWith {
                name = "release";
                justCmd = "release";
                useSharedCargoArtifacts = false;
                compileRocWorldHost = false;
                extraNativeBuildInputs = variantFeaturesNativeBuildInputs;
              };
              cargo-fmt-check = mkCheckRustOnly "cargo-fmt-check" "cargo-fmt-check";
              web-fmt-check = mkCheckBiome "web-fmt-check" "web-fmt-check";
              clippy-lint = mkCheckWithoutWebBundle "clippy-lint";
              # id-native-shell gate (#5582): the crate is a non-default
              # workspace member, invisible to the default-member checks.
              clippy-native-shell = nativeShellSuite;
              # id-bevy-bridge gate (#13704): also a non-default member.
              # test-bevy-bridge runs the replay oracle, the acceptance
              # gate for a bump of the bridge's pinned bevy_ecs.
              clippy-bevy-bridge = bevyBridgeSuite;
              # id-bevy-presenter gate (#13705): the Bevy slice 4
              # presenter-client app, another non-default member.
              clippy-bevy-presenter = bevyPresenterSuite;
              web-lint = mkCheckBiome "web-lint" "web-lint";
              # Reuse the matrix results for library units and the four
              # shard jobs. Dedicated crate checks run separately.
              test = mkCheckAggregate "id-test" [
                "test-unit"
                "test-shard-0"
                "test-shard-1"
                "test-shard-2"
                "test-shard-3"
              ];
              test-unit = mkCheck "test-unit" "test-unit";
              test-crate-integration = mkCheckWithoutWebBundle "test-crate-integration";
              test-native-shell = nativeShellSuite;
              # The release driver runs this focused contract check on
              # Darwin without entering the full dev shell, which imports
              # Roc and is not evaluable on that platform.
              shell-conformance = mkCheckWith {
                name = "shell-conformance";
                checkCommand = ''
                  cargo run --locked -q -p id --no-default-features --features world -- world contract --check-suite contract/shell-suite.v1.json
                '';
                installWebDeps = false;
                buildWebAssets = false;
                compileRocWorldHost = false;
              };
              test-android-remote = mkCheckCargoOnly "test-android-remote" "test-android-remote";
              test-tui-shell = mkCheckCargoOnly "test-tui-shell" "test-tui-shell";
              test-hw-shell = mkCheckCargoOnly "test-hw-shell" "test-hw-shell";
              test-bevy-bridge = bevyBridgeSuite;
              test-bevy-presenter = bevyPresenterSuite;
              # Independently built Rust example suites, including the
              # fixed-step Rapier replay slice for #22773.
              test-rust-examples = mkCheckWith {
                name = "test-rust-examples";
                justCmd = "test-rust-examples";
                useSharedCargoArtifacts = false;
                installWebDeps = false;
                buildWebAssets = false;
                compileRocWorldHost = false;
              };
              # Rebuild the Rust counter guest from source and run the
              # sandbox tests against the rebuilt module (#7904) -- the
              # roc-examples pattern. Wasm bytes are not reproducible
              # across rustc builds or build paths (the producers/code
              # sections differ between the rustup and rust-overlay
              # builds of the same pinned 1.99.1), so a byte drift gate
              # would be permanently red; what CI must prove is that the
              # module built from current source passes the conformance
              # tests that load it (src/sandbox.rs include_bytes!).
              # Sandbox unit tests share a process-wide compiled-module
              # cache; run serially so neighboring tests cannot evict an
              # entry between the paired profile compiles.
              rust-counter-wasm = mkCheckWith {
                name = "rust-counter-wasm";
                installWebDeps = false;
                buildWebAssets = false;
                compileRocWorldHost = false;
                beforeCheck = ''
                  export PATH="${rustToolchainWasm}/bin:$PATH"
                  bash examples/rust-counter/build.sh
                '';
                checkCommand = ''
                  cargo test --no-default-features --features sandbox,world --lib sandbox -- --test-threads=1
                '';
              };
              # Integration targets, binary tests and doctests. Library
              # unit tests belong to test-unit, outside this aggregate.
              test-int = mkCheckAggregate "id-test-int" [
                "test-shard-0"
                "test-shard-1"
                "test-shard-2"
                "test-shard-3"
              ];
              # The four parallel integration shards (#869, #551) split
              # Cargo targets by weight. Shard 0 runs --bins, shard 1
              # checks the shard runner and shard 3 runs --doc. Serve
              # tests run in the nightly nixos-integration VM.
              test-shard-0 = mkCheck "test-shard-0" "test-shard-sandbox 0 4";
              test-shard-1 = mkCheckWith {
                name = "test-shard-1";
                checkCommand = ''
                  bash scripts/test-shard-sandbox-test.sh
                  just test-shard-sandbox 1 4
                '';
              };
              test-shard-2 = mkCheck "test-shard-2" "test-shard-sandbox 2 4";
              test-shard-3 = mkCheck "test-shard-3" "test-shard-sandbox 3 4";
              # Compose the Rust and web checks already run separately
              # by nix flake check instead of rebuilding them in one derivation.
              test-web = mkCheckAggregate "id-test-web" [
                "test"
                "test-web-unit"
                "test-web-typecheck"
              ];
              # The keyboard parity test reads the kitty corpus from
              # doc/, a symlink to the repo-root doc/ that dangles in
              # the check sandbox; materialize that one file as
              # roc-test does (#14665).
              test-web-unit = mkCheckWith {
                name = "test-web-unit";
                justCmd = "test-web-unit";
                needsCargoSetup = false;
                needsRustToolchain = false;
                needsBuildInputs = false;
                installWebDeps = true;
                buildWebAssets = false;
                compileRocWorldHost = false;
                beforeCheck = ''
                  rm doc
                  mkdir doc
                  cp ${../../doc/kitty-disambiguate-v1-fixtures.json} doc/kitty-disambiguate-v1-fixtures.json
                  # Collab web tests and private fork review tests import the
                  # canonical sibling Explorer pack codec and signed catalog
                  # modules. Stage the exact import closure beside the ID source,
                  # keeping unrelated service files out.
                  mkdir -p ../id-explorer/graph ../id-explorer/player ../id-explorer/src
                  cp ${../id-explorer/graph/batch.mjs} ../id-explorer/graph/batch.mjs
                  cp ${../id-explorer/graph/blake3.mjs} ../id-explorer/graph/blake3.mjs
                  cp ${../id-explorer/graph/bundle-manifest.mjs} ../id-explorer/graph/bundle-manifest.mjs
                  cp ${../id-explorer/graph/cache-summary.mjs} ../id-explorer/graph/cache-summary.mjs
                  cp ${../id-explorer/graph/chunks.mjs} ../id-explorer/graph/chunks.mjs
                  cp ${../id-explorer/graph/pack.mjs} ../id-explorer/graph/pack.mjs
                  cp ${../id-explorer/graph/read-pull.mjs} ../id-explorer/graph/read-pull.mjs
                  cp ${../id-explorer/player/graph-read.mjs} ../id-explorer/player/graph-read.mjs
                  cp ${../id-explorer/player/graph-stream.mjs} ../id-explorer/player/graph-stream.mjs
                  cp ${../id-explorer/src/graph-forks.mjs} ../id-explorer/src/graph-forks.mjs
                  cp ${../id-explorer/src/graph-names.mjs} ../id-explorer/src/graph-names.mjs
                  cp ${../id-explorer/src/linked-ids.mjs} ../id-explorer/src/linked-ids.mjs
                  cp ${../id-explorer/src/namespace-control-signatures.mjs} ../id-explorer/src/namespace-control-signatures.mjs
                  cp ${../id-explorer/src/namespace-policy.mjs} ../id-explorer/src/namespace-policy.mjs
                  cp ${../id-explorer/src/namespace-ranking.mjs} ../id-explorer/src/namespace-ranking.mjs
                  cp ${../id-explorer/src/namespace-registry.mjs} ../id-explorer/src/namespace-registry.mjs
                  cp ${../id-explorer/src/namespace-state.mjs} ../id-explorer/src/namespace-state.mjs
                  cp ${../id-explorer/src/takedown-policy.mjs} ../id-explorer/src/takedown-policy.mjs
                '';
              };
              test-web-typecheck = mkCheckWebOnly "test-web-typecheck" "test-web-typecheck";
              # Roc library expect() tests (#813): runs the roc-test just
              # recipe with the pinned nightly from nix/roc.nix (already in
              # nativeBuildInputs); fails on a missing compiler or a failing
              # expect — the world_compile.rs skip path is not reused here.
              roc-test = mkCheckWith {
                name = "roc-test";
                needsCargoSetup = false;
                needsRustToolchain = false;
                needsBuildInputs = false;
                installWebDeps = false;
                buildWebAssets = false;
                compileRocWorldHost = false;
                # python3: scripts/key-parity-test.sh (run by the roc-test
                # recipe since #787 Slice D) hard-fails without it — the
                # corpus generator is a Python script.
                extraNativeBuildInputs = [
                  rocCompiler
                  pkgs.python3
                ];
                # pkgs/id/doc is a symlink to the repo-root doc/, which
                # dangles inside the check sandbox (src is pkgs/id
                # alone), so the key-parity corpus reads as missing.
                # Materialize just that file before the recipe runs.
                beforeCheck = ''
                  rm doc
                  mkdir doc
                  cp ${../../doc/kitty-disambiguate-v1-fixtures.json} doc/kitty-disambiguate-v1-fixtures.json
                '';
                justCmd = "roc-test";
              };
              # Rebuild all checked-in Roc examples with the pinned compiler, then
              # run the sandbox behavior and fuel-budget tests against them.
              # Sandbox unit tests share a process-wide compiled-module cache
              # and include timing-sensitive runtime tests; run serially to
              # avoid CPU contention and cache eviction (matching rust-counter-wasm).
              roc-examples = mkCheckWith {
                name = "roc-examples";
                installWebDeps = false;
                buildWebAssets = false;
                checkCommand = ''
                  cargo test --no-default-features --features sandbox,world --lib sandbox -- --test-threads=1
                  cargo test --test toolchain_pin
                  cargo test -p id-worlds --features sandbox-exec --lib host::host_recovery_tests -- --ignored --nocapture
                '';
                extraNativeBuildInputs = [
                  pkgs.binaryen
                  pkgs.wasm-tools
                ];
                beforeCheck = ''
                  # Reject a mismatched staged host rather than rebuilding
                  # over the evidence or accepting a nonempty placeholder.
                  printf 'wrong host' > "$TMPDIR/rejected-host.wasm"
                  if ID_ROC_STAGED_HOST="$TMPDIR/rejected-host.wasm" \
                    bash examples/roc-world/build-host.sh 2>"$TMPDIR/host-error"; then
                    echo "accepted a mismatched staged host" >&2
                    exit 1
                  fi
                  grep -Fq 'staged world host mismatch' "$TMPDIR/host-error"

                  ID_ROC_STAGED_HOST="${rocWasmHost}/host.wasm" \
                    ROC=${rocCompiler}/bin/roc \
                    WASM_TOOLS=${pkgs.wasm-tools}/bin/wasm-tools \
                    WASM_OPT=${pkgs.binaryen}/bin/wasm-opt \
                    bash scripts/rebuild-roc-examples.sh
                  cmp examples/roc-world/targets/wasm32/host.wasm "${rocWasmHost}/host.wasm"

                  # Oracle: each local platform links its real demo against
                  # the common host and emits a valid WebAssembly module.
                  for platform in html gopher gemini telnet ssh; do
                    (
                      cd "examples/roc-$platform"
                      cmp targets/wasm32/host.wasm "${rocWasmHost}/host.wasm"
                      ${rocCompiler}/bin/roc build demo.roc --target=wasm32 \
                        --wasm-memory=8454144 --output="$TMPDIR/$platform.wasm"
                      ${pkgs.wasm-tools}/bin/wasm-tools validate "$TMPDIR/$platform.wasm"
                    )
                  done
                '';
              };
              doc = mkCheckCargoOnly "doc" "doc";
              cargo-check = mkCheckWithoutWebBundle "cargo-check";
              # Production module-size guard (#1411): fails when any
              # production .rs file exceeds 2,500 production lines.
              # src/web/markdown.rs was the last id grandfather entry; its
              # split into web/markdown/ submodules landed under #4704 and
              # the entry was removed there, completing #1438.
              prod-lines-check = mkCheckLean "prod-lines-check" "prod-lines-check";
              # Any Nix entry point runs the complete suite. The individual
              # just recipes remain available for targeted investigation.
              crash-gate = crashGateSuite;
              crash-gate-sampled = crashGateSuite;
              crash-gate-sweep = crashGateSuite;
              crash-gate-control = crashGateSuite;
              crash-gate-ingest = crashGateSuite;
              # Drift guard for the generated just-recipes.json (#2729): fails
              # when the checked-in JSON disagrees with the justfile on the
              # semantic recipe fields. The recipe projects out generation
              # noise (absolute source path, body serialisation), so this is
              # green on any correctly regenerated file.
              just-recipes-drift = mkCheckLean "just-recipes-drift" "just-recipes-check && bash scripts/just-recipes-check-test.sh";

              # Planted-bug mutation proof (#8037, plan #1395): the script
              # plants one named mutation at a time and requires the
              # voiding/frontier suites to FAIL on each, after a green
              # unmutated baseline. It drives git (rev-parse / apply /
              # checkout) against repo-root-relative paths, and a flake
              # check's src is pkgs/id alone with no .git, so the check
              # stages a throwaway repo whose pkgs/id is this source tree,
              # commits it, and runs the script there; the cargo vendor
              # config the setup hook put in CARGO_HOME carries over, so
              # the staged suites build offline like every other check.
              # Nightly-only (full flake check): it runs the judged suites
              # five times over, so it is excluded from the fast PR list
              # in check-id-pr-checks.sh.
              planted-bug-check = mkCheckWith {
                name = "planted-bug-check";
                buildWebAssets = false;
                extraNativeBuildInputs = [ pkgs.git ];
                checkCommand = ''
                  stage=$(mktemp -d)
                  mkdir -p "$stage/pkgs/id"
                  tar --exclude=./target --exclude=./web/node_modules --exclude=./web/dist -cf - . | tar -xf - -C "$stage/pkgs/id"
                  git -C "$stage" init -q
                  git -C "$stage" add -A
                  git -C "$stage" -c user.email=ci@example.invalid -c user.name=ci commit -qm "stage pkgs/id for planted-bug-check"
                  bash "$stage/pkgs/id/tests/planted-bug-check.sh"
                '';
              };

              # Regression pins for scripts/build.sh variant handling (#6869):
              # the fixture suite stubs cargo and exercises every variant, so a
              # variant-specific regression fails here instead of in a just recipe.
              build-sh-test = mkCheckWith {
                name = "build-sh-test";
                needsRustToolchain = false;
                needsCargoSetup = false;
                needsBuildInputs = false;
                installWebDeps = false;
                buildWebAssets = false;
                compileRocWorldHost = false;
                # python3: the fixture suite runs the web-variant cases
                # through scripts/variant-features.sh (`python3 -I`,
                # tomllib) — same sandbox failure as id-release (#16350).
                extraNativeBuildInputs = variantFeaturesNativeBuildInputs;
                checkCommand = "bash scripts/build-sh-test.sh";
              };

              # Exercise the same alias-admission function used by apps against
              # synthetic recipes/aliases, including dangling targets and names
              # that would shadow recipe or manual apps.
              just-recipes-alias-admission =
                let
                  fixtureRecipes = {
                    public = { };
                    private = {
                      private = true;
                    };
                    default = { };
                    recipeCollision = { };
                    privateCollision = {
                      private = true;
                    };
                  };
                  fixtureAliases = {
                    valid = {
                      target = "public";
                    };
                    privateTarget = {
                      target = "private";
                    };
                    defaultTarget = {
                      target = "default";
                    };
                    missingTarget = {
                      target = "missing";
                    };
                    recipeCollision = {
                      target = "public";
                    };
                    privateCollision = {
                      target = "public";
                    };
                    default = {
                      target = "public";
                    };
                    just = {
                      target = "public";
                    };
                  };
                  admittedAliases = filterAliasApps fixtureRecipes fixtureAliases [
                    "default"
                    "just"
                  ];
                  fixtureRecipeApps = filterPublicRecipes fixtureRecipes;
                  fixtureApps =
                    (builtins.mapAttrs (_: _: "recipe") fixtureRecipeApps)
                    // (builtins.mapAttrs (_: _: "alias") admittedAliases)
                    // {
                      default = "manual";
                      just = "manual";
                    };
                in
                assert builtins.attrNames admittedAliases == [ "valid" ];
                assert fixtureApps.recipeCollision == "recipe";
                assert fixtureApps.default == "manual";
                assert fixtureApps.just == "manual";
                pkgs.runCommand "id-just-recipes-alias-admission" { } ''
                  touch "$out"
                '';

              # Playwright E2E tests — reuse prebuilt id-web-unchecked and
              # signedWorldFixture instead of compiling both from scratch.
              test-e2e = pkgs.stdenv.mkDerivation {
                name = "id-test-e2e";
                src = ./.;
                nativeBuildInputs = [
                  rustToolchain
                  # TODO: Switch back to `bunx playwright test` once Bun supports Playwright's
                  # ESM config loader (.esm.preflight virtual imports). Bun's runtime doesn't handle
                  # the Node.js-specific ESM hooks that Playwright uses for TypeScript config loading.
                  # Tracking: https://github.com/oven-sh/bun/pull/28610
                  pkgs.nodejs
                ];

                buildPhase = ''
                  export HOME=$(mktemp -d)

                  ${stageWebDist}

                  # Reuse the prebuilt web-enabled binary (matches playwright.config.ts).
                  mkdir -p target/debug
                  cp "${self.packages.${system}.id-web-unchecked}/bin/id" target/debug/id
                  chmod +x target/debug/id
                  # Pure test-only fixture CLI contract, independent of browser availability.
                  rustc --edition 2024 --test crates/id-web/examples/support/signed_world_args.rs -o "$TMPDIR/signed-world-args-tests"
                  "$TMPDIR/signed-world-args-tests"
                  # Reuse the prebuilt signed_world_e2e fixture binary.
                  export ID_SIGNED_WORLD_E2E_BIN="${signedWorldFixture}/bin/signed_world_e2e"
                  test -x "$ID_SIGNED_WORLD_E2E_BIN"

                  # Reuse pre-installed e2e node_modules from e2eTestRunner instead of
                  # running bun install a second time.
                  rm -rf e2e/node_modules
                  cp -r --no-preserve=mode,timestamps "${e2eTestRunner}/node_modules" e2e/node_modules
                  cp "${e2eTestRunner}/wrap-measurement.mjs" e2e/

                  # Configure Playwright to use nix-provided browsers
                  export PLAYWRIGHT_SKIP_BROWSER_DOWNLOAD=1
                  export PLAYWRIGHT_BROWSERS_PATH="${pkgs.playwright-driver.browsers}"

                  # Unset LD_LIBRARY_PATH before running Playwright — nix-patched Chromium
                  # has its own RPATH and the extra libstdc++ path (needed for @parcel/watcher
                  # during web build above) can interfere with Chromium's library resolution,
                  # causing it to hang on launch in the nix sandbox.
                  unset LD_LIBRARY_PATH

                  # Run Playwright E2E tests — one invocation per spec file (#229).
                  # playwright.config.ts starts ONE ephemeral server per browser
                  # project for the whole invocation, so a single full-suite run
                  # lets every spec observe the files/state earlier specs created
                  # on that shared server (the Firefox shared-state failure
                  # cluster: e.g. basic.spec's "empty state" test ran after
                  # autosave.spec had already created files). A fresh invocation
                  # per spec file gives each file a fresh ephemeral server.
                  # All files run even if one fails, so one run reports every
                  # failing file; the check fails if any file failed.
                  # TODO: Switch to `bunx playwright test` once Bun's ESM loader supports
                  # Playwright's .esm.preflight virtual imports for TypeScript config loading.
                  # Tracking: https://github.com/oven-sh/bun/pull/28610
                  (
                    cd e2e
                    e2e_status=0
                    for spec in tests/*.spec.ts; do
                      echo "=== test-e2e isolated per-spec run: $spec ==="
                      node node_modules/@playwright/test/cli.js test "$spec" || e2e_status=1
                    done
                    # Use the existing scheduled build and Firefox, just as
                    # the default Nix suite does. Each signed spec has its
                    # own loopback fixture (Chromium and VM gaps: #19744).
                    for spec in signed-world/*.spec.ts; do
                      echo "=== test-e2e signed screen firefox: $spec ==="
                      ID_SIGNED_WORLD_E2E_PROGRAM=screen node node_modules/@playwright/test/cli.js test \
                        --config=signed-world.config.ts --project=firefox "$spec" || e2e_status=1
                    done
                    # Use the same compiled example and runner, with a fresh
                    # signed server for the shipped plain-text guest.
                    echo "=== test-e2e signed plain counter firefox ==="
                    ID_SIGNED_WORLD_E2E_PROGRAM=text-counter node node_modules/@playwright/test/cli.js test \
                      --config=signed-world.config.ts --project=firefox signed-world-text/plain-counter.spec.ts || e2e_status=1
                    exit $e2e_status
                  )
                '';
                installPhase = ''
                  mkdir -p $out
                  echo "test-e2e passed at $(date)" > $out/result.txt
                '';
              };

              # Per-formatter checks (read-only validation)
              biome-check = pkgs.stdenv.mkDerivation {
                name = "id-biome-check";
                src = ./.;
                nativeBuildInputs = [
                  pkgs.biome
                  pkgs.b3sum
                  pkgs.jq
                ];
                buildPhase = ''
                  # The public-shell report is byte-pinned checker output (#20320).
                  # Match treefmt.toml and check its exact bytes against the listing.
                  listing=./contract/examples/public-shell/listing
                  digest=$(b3sum --no-names "$listing/report.json")
                  jq -e --arg digest "blake3:$digest" \
                    '[.evidence[] | select(.kind == "conformance-report") | .digest] == [$digest]' \
                    "$listing/listing.json" > /dev/null
                  # Downloaded VM artifacts are immutable. Verify every JSON file
                  # against its archive manifest before skipping reformatting.
                  # Compare the complete set to catch missing or unlisted files.
                  (
                    cd benchmarks/vm/evidence/36101
                    export LC_ALL=C
                    set -o pipefail
                    test -s SHA256SUMS
                    {
                      cat SHA256SUMS
                      for manifest in */SHA256SUMS; do
                        [ -f "$manifest" ] || continue
                        sed "s|  |  $(dirname "$manifest")/|" "$manifest"
                      done
                    } | sort > "$TMPDIR/vm-expected"
                    find . -name '*.json' -printf '%P\0' |
                      xargs -0 -r sha256sum -- | sort > "$TMPDIR/vm-actual"
                    diff -u "$TMPDIR/vm-expected" "$TMPDIR/vm-actual"
                  )
                  # The offline snapshot has byte-pinned JSON, including
                  # the exact calculator save verified by shfmt-check (#23588).
                  biome format \
                    --files-ignore-unknown=true \
                    $(find . \( -name '*.js' -o -name '*.jsx' -o -name '*.ts' -o -name '*.tsx' \
                      -o -name '*.css' -o -name '*.json' -o -name '*.graphql' \) \
                      -not -path '*/node_modules/*' -not -path '*/target/*' \
                      -not -path '*/dist/*' -not -path './preservation/fixtures/offline-recovery-v1/*' \
                      -not -path "$listing/report.json" \
                      -not -path './benchmarks/vm/evidence/36101/*.json' \
                      -not -path './vendor/*')
                '';
                installPhase = ''
                  mkdir -p $out
                  echo "biome-check passed at $(date)" > $out/result.txt
                '';
              };
              rustfmt-check = pkgs.stdenv.mkDerivation {
                name = "id-rustfmt-check";
                src = ./.;
                nativeBuildInputs = [ rustToolchain ];
                buildPhase = ''
                  # Vendored upstream crates: do not reformat code we do not
                  # own (#702), matching the vendor/** exclude in treefmt.toml.
                  # Byte-preserved fixture snapshots: their manifest pins
                  # SHA-256s of the copied bytes (#23588) — reformatting
                  # them would corrupt the fixture by design.
                  find . -name '*.rs' -not -path '*/target/*' -not -path './vendor/*' \
                    -not -path './preservation/*' \
                    -exec rustfmt --check --edition 2024 {} +
                '';
                installPhase = ''
                  mkdir -p $out
                  echo "rustfmt-check passed at $(date)" > $out/result.txt
                '';
              };
              statix-check = pkgs.stdenv.mkDerivation {
                name = "id-statix-check";
                src = ./.;
                nativeBuildInputs = [ pkgs.statix ];
                buildPhase = ''
                  # Collect failures across files instead of swallowing each
                  # one: a pipe into `while` would run the loop in a subshell
                  # and lose the flag, so feed it via process substitution.
                  fail=0
                  while IFS= read -r -d "" f; do
                    statix check -- "$f" || fail=1
                  done < <(find . -name '*.nix' -print0)
                  if [ "$fail" -ne 0 ]; then
                    echo "statix-check: statix reported problems above" >&2
                    false
                  fi
                '';
                installPhase = ''
                  mkdir -p $out
                  echo "statix-check passed at $(date)" > $out/result.txt
                '';
              };
              shfmt-check = pkgs.stdenv.mkDerivation {
                name = "id-shfmt-check";
                src = ./.;
                nativeBuildInputs = [
                  pkgs.shfmt
                  pkgs.python3
                ];
                buildPhase = ''
                  # The recovery fixture preserves historical source bytes (#23588).
                  # Validate its manifest instead of reformatting the archived copy.
                  python3 -B scripts/preservation-fixture.py verify preservation/fixtures/offline-recovery-v1
                  find . -name '*.sh' -not -path '*/node_modules/*' \
                    -not -path './preservation/fixtures/offline-recovery-v1/source/*' \
                    -exec shfmt -d -i 2 -s {} +
                '';
                installPhase = ''
                  mkdir -p $out
                  echo "shfmt-check passed at $(date)" > $out/result.txt
                '';
              };
              shellcheck-check = pkgs.stdenv.mkDerivation {
                name = "id-shellcheck-check";
                src = ./.;
                nativeBuildInputs = [ pkgs.shellcheck ];
                buildPhase = ''
                  # Enforced at warning severity (#702): under sandbox
                  # conditions shellcheck reports only four info findings
                  # (SC2012, `ls` glob picks in the examples' build.sh
                  # files) and no warning-or-above findings, so warnings
                  # and errors fail the gate while those info findings
                  # are worked down separately.
                  find . -name '*.sh' -not -path '*/node_modules/*' \
                    -exec shellcheck --severity=warning {} +
                '';
                installPhase = ''
                  mkdir -p $out
                  echo "shellcheck-check passed at $(date)" > $out/result.txt
                '';
              };
              taplo-check = pkgs.stdenv.mkDerivation {
                name = "id-taplo-check";
                src = ./.;
                nativeBuildInputs = [ pkgs.taplo ];
                buildPhase = ''
                  find . -name '*.toml' -not -path '*/target/*' \
                    -exec taplo check {} +
                '';
                installPhase = ''
                  mkdir -p $out
                  echo "taplo-check passed at $(date)" > $out/result.txt
                '';
              };
              justfmt-check = pkgs.stdenv.mkDerivation {
                name = "id-justfmt-check";
                src = ./.;
                nativeBuildInputs = [ pkgs.just ];
                buildPhase = ''
                  just --fmt --check --justfile ./justfile
                '';
                installPhase = ''
                  mkdir -p $out
                  echo "justfmt-check passed at $(date)" > $out/result.txt
                '';
              };
              prettier-check = pkgs.stdenv.mkDerivation {
                name = "id-prettier-check";
                src = ./.;
                nativeBuildInputs = [ pkgs.prettier ]; # nodepackages remove 2026-04-03
                buildPhase = ''
                  find . \( -name '*.html' -o -name '*.md' -o -name '*.mdx' \
                    -o -name '*.scss' -o -name '*.yaml' \) \
                    -not -path '*/node_modules/*' -not -path '*/target/*' \
                    -not -path '*/dist/*' -not -path './vendor/*' \
                    -exec prettier --check {} +
                '';
                installPhase = ''
                  mkdir -p $out
                  echo "prettier-check passed at $(date)" > $out/result.txt
                '';
              };
            }
            // (
              let
                # The VM oracle is the test itself; don't rerun the package's
                # full Cargo suite as a prerequisite. Named Cargo checks cover
                # that suite independently, and a failing unrelated test must
                # not prevent these deployment scenarios from executing. Sharing
                # the exported id-web-unchecked derivation ensures warmup and
                # all 5 NixOS VM tests hit the exact same store path.
                idWebNoCheck = self.packages.${system}.id-web-unchecked;
              in
              # NixOS VM integration tests (Linux only — VMs require KVM)
              pkgs.lib.optionalAttrs pkgs.stdenv.hostPlatform.isLinux {
                nixos-serve = pkgs.testers.runNixOSTest (
                  import ./nix/tests/serve-test.nix { idPackage = idWebNoCheck; }
                );
                nixos-world-host = pkgs.testers.runNixOSTest (
                  import ./nix/tests/world-host-test.nix { idPackage = idWebNoCheck; }
                );
                nixos-e2e = pkgs.testers.runNixOSTest (
                  import ./nix/tests/e2e-test.nix { idPackage = idWebNoCheck; }
                );
                signed-world-services-contract =
                  assert (import ./nix/tests/signed-world-services-contract.nix).success;
                  pkgs.runCommand "id-signed-world-services-contract" { } "touch $out";
                nixos-playwright-e2e-chromium = pkgs.testers.runNixOSTest (
                  import ./nix/tests/playwright-e2e-test.nix {
                    idPackage = idWebNoCheck;
                    inherit e2eTestRunner signedWorldFixture;
                    playwrightBrowsers = pkgs.playwright-driver.browsers;
                    browser = "chromium";
                  }
                );
                nixos-playwright-e2e-firefox = pkgs.testers.runNixOSTest (
                  import ./nix/tests/playwright-e2e-test.nix {
                    idPackage = idWebNoCheck;
                    inherit e2eTestRunner signedWorldFixture;
                    playwrightBrowsers = pkgs.playwright-driver.browsers;
                    browser = "firefox";
                  }
                );
                nixos-playwright-e2e = mkCheckAggregate "id-nixos-playwright-e2e" [
                  "nixos-playwright-e2e-chromium"
                  "nixos-playwright-e2e-firefox"
                ];
                nixos-integration = pkgs.testers.runNixOSTest (
                  import ./nix/tests/integration-test.nix {
                    idPackage = idWebNoCheck;
                    inherit integrationTestRunner;
                  }
                );
              }
            );
            ciChecks = individualChecks;
          in
          individualChecks
          // {
            default = pkgs.linkFarm "id-ci" (
              map
                (name: {
                  inherit name;
                  path = ciChecks.${name};
                })
                [
                  "cargo-fmt-check"
                  "web-fmt-check"
                  "cargo-check"
                  "clippy-lint"
                  "clippy-native-shell"
                  "clippy-bevy-bridge"
                  "clippy-bevy-presenter"
                  "web-lint"
                  "test"
                  "test-native-shell"
                  "test-android-remote"
                  "test-bevy-bridge"
                  "test-bevy-presenter"
                  "test-rust-examples"
                  "test-web-unit"
                  "test-web-typecheck"
                  "roc-test"
                  "doc"
                  "build"
                  "release"
                ]
            );
          };

        # =======================================================================
        # Packages: nix build
        # =======================================================================
        packages = nativeShellPackages // {
          # GNU Bash and coreutils are required by the release driver on
          # macOS (mapfile, readlink -f, and sha256sum).
          id-shell-release-tools = pkgs.buildEnv {
            name = "id-shell-release-tools";
            paths = [
              pkgs.bash
              pkgs.coreutils
            ];
          };

          # Disposable test fixture only; not part of the production CLI.
          signed-world-e2e-fixture = signedWorldFixture;

          # Shared compiled dev/test Cargo dependencies and prebuilt assets
          # warmed once before id-check.yml fans out its parallel check matrix.
          check-cargo-artifacts = checkCargoArtifacts;
          check-cargo-vendor-dir = checkCargoVendorDir;
          id-web-bun-deps = bunDeps;
          id-web-dist = webDist;
          id-roc-world-host-wasm = rocWasmHost;

          # Shared compiled ci-check Cargo dependencies warmed once by
          # id-e2e-nightly.yml (actions/cache) for id-web-unchecked and
          # signed-world-e2e-fixture.
          id-web-unchecked-deps = idWebUncheckedCargoArtifacts;

          # Web-enabled package (primary product)
          id-web =
            if craneLib != null && !checkRuntimePackages then
              mkCraneRuntime {
                pname = "id";
                cargoExtraArgs =
                  "--locked -p id --features " + builtins.concatStringsSep "," variantsConfig.variant.web.features;
                nativeBuildInputs = [
                  pkgs.pkg-config
                  pkgs.cmake
                  rustToolchain
                  rocCompiler
                ];
                buildArgs = {
                  dontUseCmakeConfigure = true;
                  preBuild = ''
                    ${stageWebDist}
                    ${stageRocWasmHost}
                  '';
                };
                meta = commonMeta // {
                  description = "A peer-to-peer file sharing CLI built with Iroh (with web UI)";
                };
              }
            else
              buildIdRuntime {
                pname = "id";
                version = "0.1.0";
                src = ./.;

                # Variant feature set from the single profile source (S2).
                buildFeatures = variantsConfig.variant.web.features;

                cargoLock = {
                  lockFile = ./Cargo.lock;
                  outputHashes = {
                    "p2panda-core-0.7.1" = "sha256-9QbbXbjFMwsGKCYV6BIPOnOqLegGFexDvoph79yNpOQ=";
                  };
                };

                buildInputs = [ pkgs.openssl ];
                nativeBuildInputs = [
                  pkgs.pkg-config
                  pkgs.cmake
                  rustToolchain
                  # The tests compile roc worlds. zig is not listed: its setup hook would
                  # replace this derivation's build phase (rocWasmHost builds host.wasm).
                  rocCompiler
                ];
                dontUseCmakeConfigure = true;

                inherit (opensslEnv) OPENSSL_DIR;
                inherit (opensslEnv) OPENSSL_LIB_DIR;
                inherit (opensslEnv) OPENSSL_INCLUDE_DIR;

                preBuild = ''
                  ${stageWebDist}
                  ${stageRocWasmHost}
                '';

                doCheck = checkRuntimePackages;
                # Test phase under the ci-check profile (#3195), not release.
                checkType = "ci-check";
                # serve_tests require networking (bind/listen), unavailable in nix sandbox
                checkFlags = [
                  "--skip"
                  "serve_tests"
                ];
                preCheck = ''
                  export ID_TEST_FAKE_SH="${pkgs.stdenv.shell}"
                  # CA bundle for the check phase (#12608): the sandbox
                  # has no system CA store, so the reqwest client the
                  # http_fetch schedule tests construct loads zero root
                  # certificates and panics; rustls-native-certs honours
                  # SSL_CERT_FILE.
                  export SSL_CERT_FILE="${testSslCertFile}"

                  ${stageDesignFixtures}
                '';

                meta = commonMeta // {
                  description = "A peer-to-peer file sharing CLI built with Iroh (with web UI)";
                };
              };

          # Unchecked id-web build shared by all NixOS VM tests and the
          # id-e2e-nightly warmup job so every consumer hits the exact same
          # store path without re-running the Cargo suite as a prerequisite.
          # Uses Crane buildDepsOnly + ci-check profile (opt-level = 3,
          # lto = false, codegen-units = 256) so nightly E2E/VM builds skip
          # slow release thin-LTO and reuse cached third-party crate builds.
          id-web-unchecked =
            if craneLib != null then
              craneLib.buildPackage (
                idWebUncheckedCommonArgs
                // {
                  cargoArtifacts = idWebUncheckedCargoArtifacts;
                  nativeBuildInputs = [
                    pkgs.pkg-config
                    pkgs.cmake
                    rustToolchain
                    rocCompiler
                  ];
                  preBuild = ''
                    ${stageWebDist}
                    ${stageRocWasmHost}
                  '';
                  meta = commonMeta // {
                    description = "A peer-to-peer file sharing CLI built with Iroh (with web UI, unchecked ci-check build for E2E/VM tests)";
                  };
                }
              )
            else
              self.packages.${system}.id-web.overrideAttrs (_: {
                doCheck = false;
              });

          # Library-only package (no web UI, no bun required)
          id-lib =
            if craneLib != null && !checkRuntimePackages then
              mkCraneRuntime {
                pname = "id-lib";
                cargoExtraArgs =
                  "--locked -p id --no-default-features --features "
                  + builtins.concatStringsSep "," variantsConfig.variant.lib.features;
                nativeBuildInputs = [
                  pkgs.pkg-config
                  pkgs.cmake
                  rustToolchain
                  rocCompiler
                ];
                buildArgs = {
                  dontUseCmakeConfigure = true;
                  preBuild = stageRocWasmHost;
                };
                meta = commonMeta // {
                  description = "A peer-to-peer file sharing CLI built with Iroh";
                };
              }
            else
              buildIdRuntime {
                pname = "id-lib";
                version = "0.1.0";
                src = ./.;

                cargoLock = {
                  lockFile = ./Cargo.lock;
                  outputHashes = {
                    "p2panda-core-0.7.1" = "sha256-9QbbXbjFMwsGKCYV6BIPOnOqLegGFexDvoph79yNpOQ=";
                  };
                };

                # Disable default web feature for lib-only build
                buildNoDefaultFeatures = true;
                buildFeatures = variantsConfig.variant.lib.features;
                dontUseCmakeConfigure = true;

                buildInputs = [ pkgs.openssl ];
                nativeBuildInputs = [
                  pkgs.pkg-config
                  pkgs.cmake
                  pkgs.python3 # RSS self-test launches a Python child during checks.
                  rustToolchain
                  rocCompiler
                ];

                inherit (opensslEnv) OPENSSL_DIR;
                inherit (opensslEnv) OPENSSL_LIB_DIR;
                inherit (opensslEnv) OPENSSL_INCLUDE_DIR;

                preBuild = stageRocWasmHost;

                doCheck = checkRuntimePackages;
                # Test phase under the ci-check profile (#3195), not release.
                checkType = "ci-check";
                # serve_tests require networking (bind/listen), unavailable in nix sandbox
                checkFlags = [
                  "--skip"
                  "serve_tests"
                ];
                preCheck = ''
                  export ID_TEST_FAKE_SH="${pkgs.stdenv.shell}"
                  # CA bundle for the check phase (#12608): the sandbox
                  # has no system CA store, so the reqwest client the
                  # http_fetch schedule tests construct loads zero root
                  # certificates and panics; rustls-native-certs honours
                  # SSL_CERT_FILE.
                  export SSL_CERT_FILE="${testSslCertFile}"
                '';

                meta = commonMeta // {
                  description = "A peer-to-peer file sharing CLI built with Iroh";
                };
              };

          # Default = web
          default = self.packages.${system}.id-web;
        };

        # =======================================================================
        # Apps: nix run .#<name>
        # Dynamically generated from just-recipes.json (recipes + aliases).
        # Only 'default' and 'just' are manually defined.
        # =======================================================================
        apps =
          pkgs.lib.mapAttrs mkRecipeApp publicRecipes
          // pkgs.lib.mapAttrs mkAliasApp publicAliases
          // {
            # Default: run the web-enabled CLI binary
            default = {
              type = "app";
              program = "${self.packages.${system}.default}/bin/id";
              meta = commonMeta // {
                description = "Run the id peer-to-peer file sharing CLI";
              };
            };

            # Run just with any arguments (fallback for commands not added as apps)
            just = mkApp (pkgs.writeShellScriptBin "just-runner" ''
              exec ${pkgs.just}/bin/just "$@"
            '') { description = "Run just with any arguments"; };
          };
      }
    );
}
