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
        import-tree.follows = "import-tree";
        nixpkgs.follows = "nixpkgs";
        systems.follows = "systems";
      };
    };
  };

  outputs =
    args@{
      self,
      nixpkgs,
      rust-overlay,
      flake-utils,
      bun2nix,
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
      # builds; standalone ID flakes keep their existing package builder.
      craneInput = args.crane or null;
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
          buildWasmHost
          testSslCertFile
          ;
        inherit (nixCommon) nativeBuildInputs;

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
          if craneInput == null then
            null
          else
            (craneInput.mkLib pkgs).overrideToolchain rustToolchain;

        # Pre-fetch cargo dependencies for sandbox builds (no network access)
        cargoDeps = pkgs.rustPlatform.importCargoLock {
          lockFile = ./Cargo.lock;
          # Keyed by crate name-version, not rev: a p2panda rev bump keeps the
          # key, so these hashes (and default.nix's) must be updated by hand (#643).
          outputHashes = {
            "p2panda-core-0.7.1" = "sha256-9QbbXbjFMwsGKCYV6BIPOnOqLegGFexDvoph79yNpOQ=";
          };
        };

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
              inherit cargoArtifacts buildInputs nativeBuildInputs meta;
            }
            // buildArgs
          );

        # Pre-fetch bun dependencies for sandbox builds (no network access)
        bun2nixPkg = bun2nix.packages.${system}.default;
        bunDeps = bun2nixPkg.fetchBunDeps {
          bunNix = ./web/bun.nix;
        };
        e2eBunDeps = bun2nixPkg.fetchBunDeps {
          bunNix = ./e2e/bun.nix;
        };

        # Pre-built integration test binary for NixOS VM tests.
        # Compiles `cargo test --test cli_integration --no-run` in the sandbox,
        # producing a standalone test binary that can be executed inside a VM
        # where networking is available (serve_tests need bind/listen).
        integrationTestRunner = pkgs.stdenv.mkDerivation {
          name = "id-integration-test-runner";
          src = ./.;
          inherit buildInputs;
          nativeBuildInputs = [
            rustToolchain
            pkgs.pkg-config
            pkgs.cmake
            pkgs.bun
            bun2nixPkg.hook
            pkgs.rustPlatform.cargoSetupHook
          ];
          inherit cargoDeps;
          inherit (opensslEnv) OPENSSL_DIR;
          inherit (opensslEnv) OPENSSL_LIB_DIR;
          inherit (opensslEnv) OPENSSL_INCLUDE_DIR;
          inherit (opensslEnv) PKG_CONFIG_PATH;

          # bun2nix hook: install web deps offline via pre-fetched cache
          inherit bunDeps;
          bunRoot = "web";
          bunInstallFlags = [ "--linker=hoisted" ];
          dontUseBunBuild = true;
          dontUseBunCheck = true;
          dontUseBunInstall = true;
          dontUseCmakeConfigure = true;

          buildPhase = ''
            export HOME=$(mktemp -d)
            export CARGO_HOME=$HOME/.cargo

            # @tailwindcss/cli uses @parcel/watcher (native module) which needs libstdc++
            export LD_LIBRARY_PATH="${pkgs.stdenv.cc.cc.lib}/lib''${LD_LIBRARY_PATH:+:$LD_LIBRARY_PATH}"

            # Build web assets (bun2nix hook already installed node_modules via bunNodeModulesInstallPhase)
            (cd web && bun run build)

            # Build the integration test binary (--no-run: compile only, don't execute)
            # --all-features includes web feature for serve web port tests
            cargo test --all-features --test cli_integration --no-run 2>&1
          '';
          installPhase = ''
            mkdir -p $out/bin $out/share/id-test
            # The test binary is in target/debug/deps/cli_integration-<hash>
            TEST_BIN=$(find target/debug/deps -name 'cli_integration-*' -executable -type f | head -1)
            if [ -z "$TEST_BIN" ]; then
              echo "ERROR: Could not find cli_integration test binary"
              exit 1
            fi
            cp "$TEST_BIN" $out/bin/cli_integration_test
            cp -r examples $out/share/id-test/examples
            cp -r apps $out/share/id-test/apps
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
            mkdir -p $out
            cp -r . $out/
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
        mkCheckWebOnly =
          name: justCmd:
          mkCheckWith {
            inherit name justCmd;
            needsCargoSetup = false;
            needsRustToolchain = false;
            needsBuildInputs = false;
            buildWebAssets = false;
            compileRocWorldHost = false;
          };

        mkCheckWith =
          {
            name,
            justCmd ? null,
            checkCommand ? null,
            extraNativeBuildInputs ? [ ],
            beforeCheck ? "",
            needsCargoSetup ? true,
            needsRustToolchain ? true,
            needsBuildInputs ? true,
            installWebDeps ? true,
            buildWebAssets ? true,
            compileRocWorldHost ? true,
          }:
          pkgs.stdenv.mkDerivation ({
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
            buildInputs = if needsBuildInputs then buildInputs else [ ];
            nativeBuildInputs =
              checkBaseNativeBuildInputs
              ++ pkgs.lib.optionals needsRustToolchain [ rustToolchain ]
              ++ pkgs.lib.optionals needsCargoSetup (
                checkCargoNativeBuildInputs ++ [ pkgs.rustPlatform.cargoSetupHook ]
              )
              ++ pkgs.lib.optionals installWebDeps (
                checkWebNativeBuildInputs ++ [ bun2nixPkg.hook ]
              )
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
              export CARGO_HOME=$HOME/.cargo

              ${if buildWebAssets then ''
                # @tailwindcss/cli uses @parcel/watcher (native module) which needs libstdc++
                export LD_LIBRARY_PATH="${pkgs.stdenv.cc.cc.lib}/lib''${LD_LIBRARY_PATH:+:$LD_LIBRARY_PATH}"

                # Build web assets (bun2nix hook installed node_modules).
                (cd web && bun run build)
              '' else ""}

              ${if compileRocWorldHost then buildWasmHost else ""}

              ${beforeCheck}

              ${if checkCommand != null then checkCommand else "just ${justCmd}"}
            '';
            installPhase = ''
              mkdir -p $out
              echo "${name} passed at $(date)" > $out/result.txt
            '';
          }
          // pkgs.lib.optionalAttrs needsCargoSetup { inherit cargoDeps; }
          // pkgs.lib.optionalAttrs installWebDeps {
            inherit bunDeps;
            bunRoot = "web";
            bunInstallFlags = [ "--linker=hoisted" ];
          });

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

        # Common metadata for all apps and packages
        commonMeta = {
          homepage = "https://github.com/developing-today/code";
          license = with pkgs.lib.licenses; [
            mit
            asl20
          ];
        };

        # Native shell (F13.6, #12819 slice 1): the installable Bevy client,
        # Linux first per the Q1 platform order on #6297. A separate output
        # so the default `id` packages never acquire Bevy. Tests stay in the
        # test-native-shell check; this derivation only builds and wraps.
        nativeShellPackages = pkgs.lib.optionalAttrs pkgs.stdenv.hostPlatform.isLinux {
          id-native-shell = pkgs.rustPlatform.buildRustPackage {
            pname = "id-native-shell";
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

            # nix-common's buildInputs carry the GUI system libraries the
            # Bevy window/render features link (wayland, X11, xkbcommon,
            # Vulkan) next to OpenSSL.
            inherit buildInputs;
            nativeBuildInputs = [
              pkgs.pkg-config
              pkgs.cmake
              pkgs.makeWrapper
              rustToolchain
            ];

            inherit (opensslEnv) OPENSSL_DIR;
            inherit (opensslEnv) OPENSSL_LIB_DIR;
            inherit (opensslEnv) OPENSSL_INCLUDE_DIR;

            # winit and wgpu dlopen these at runtime; the dev shell sets the
            # same LD_LIBRARY_PATH in nix-common's shellHook.
            postFixup = ''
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
              platforms = pkgs.lib.platforms.linux;
            };
          };
        };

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
<<<<<<< Updated upstream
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
            ciBuildChecks = {
              # python3 via variantFeaturesNativeBuildInputs: just build /
              # just release run scripts/build.sh, which resolves the
              # variant feature set with scripts/variant-features.sh
              # (`python3 -I`, tomllib). The lean sandbox has no python3
              # otherwise (id-release exit 127, #16350).
              build = mkCheckWith {
                name = "build";
                justCmd = "build";
                extraNativeBuildInputs = variantFeaturesNativeBuildInputs;
||||||| Stash base
        checks = {
          # CI-safe checks (read-only): cargo-fmt-check web-fmt-check clippy-lint web-lint test-sandbox test-crate-integration test-web-unit test-web-typecheck roc-test roc-examples doc build release
          # NixOS VM integration tests (Linux only): nixos-serve nixos-e2e
          default = mkCheck "ci" "ci";

          # Individual checks
          cargo-fmt-check = mkCheck "cargo-fmt-check" "cargo-fmt-check";
          web-fmt-check = mkCheck "web-fmt-check" "web-fmt-check";
          clippy-lint = mkCheck "clippy-lint" "clippy-lint";
          # id-native-shell gate (#5582): the crate is a non-default
          # workspace member, invisible to the default-member checks.
          clippy-native-shell = mkCheck "clippy-native-shell" "clippy-native-shell";
          web-lint = mkCheck "web-lint" "web-lint";
          test = mkCheck "test" "test-sandbox";
          test-unit = mkCheck "test-unit" "test-unit";
          test-crate-integration = mkCheck "test-crate-integration" "test-crate-integration";
          test-native-shell = mkCheck "test-native-shell" "test-native-shell";
          test-hw-shell = mkCheck "test-hw-shell" "test-hw-shell";
          # Rust example guests (#7904): plaza-sdk (examples/rust-world)
          # and rust-counter (examples/rust-counter) are standalone
          # crates outside the pkgs/id workspace, so no workspace test
          # check ever ran their unit tests (9 + 2).
          test-rust-examples = mkCheck "test-rust-examples" "test-rust-examples";
          # Rebuild the Rust counter guest from source and run the
          # sandbox tests against the rebuilt module (#7904) -- the
          # roc-examples pattern. Wasm bytes are not reproducible
          # across rustc builds or build paths (the producers/code
          # sections differ between the rustup and rust-overlay
          # builds of the same pinned 1.99.1), so a byte drift gate
          # would be permanently red; what CI must prove is that the
          # module built from current source passes the conformance
          # tests that load it (src/sandbox.rs include_bytes!).
          rust-counter-wasm = mkCheckWith {
            name = "rust-counter-wasm";
            beforeCheck = ''
              export PATH="${rustToolchainWasm}/bin:$PATH"
              bash examples/rust-counter/build.sh
            '';
            checkCommand = ''
              cargo test --no-default-features --features sandbox,world --lib sandbox
            '';
          };
          test-int = mkCheck "test-int" "test-int-sandbox";
          # PR-gate shards of the integration suite (#869): the four
          # shards together run every target test-sandbox runs, in
          # parallel jobs instead of one serial ~25-minute check.
          # (3 → 4 shards in #551: the 3-way shards had drifted to
          # ~12.5 min, close to the fast-lane exit.)
          # Keep the shard argument/empty-selection regression in the PR
          # gate once, alongside shard 0, before running its real partition.
          test-shard-0 = mkCheckWith {
            name = "test-shard-0";
            checkCommand = ''
              bash scripts/test-shard-sandbox-test.sh
              just test-shard-sandbox 0 4
            '';
          };
          test-shard-1 = mkCheck "test-shard-1" "test-shard-sandbox 1 4";
          test-shard-2 = mkCheck "test-shard-2" "test-shard-sandbox 2 4";
          test-shard-3 = mkCheck "test-shard-3" "test-shard-sandbox 3 4";
          test-web = mkCheck "test-web" "test-web-sandbox";
          test-web-unit = mkCheck "test-web-unit" "test-web-unit";
          test-web-typecheck = mkCheck "test-web-typecheck" "test-web-typecheck";
          # Roc library expect() tests (#813): runs the roc-test just
          # recipe with the pinned nightly from nix/roc.nix (already in
          # nativeBuildInputs); fails on a missing compiler or a failing
          # expect — the world_compile.rs skip path is not reused here.
          roc-test = mkCheck "roc-test" "roc-test";
          # Rebuild all checked-in Roc examples with the pinned compiler, then
          # run the sandbox behavior and fuel-budget tests against them.
          roc-examples = mkCheckWith {
            name = "roc-examples";
            checkCommand = ''
              cargo test --no-default-features --features sandbox,world --lib sandbox
              cargo test --test toolchain_pin
            '';
            extraNativeBuildInputs = [
              pkgs.binaryen
              pkgs.wasm-tools
            ];
            beforeCheck = ''
              ROC=${rocCompiler}/bin/roc \
                WASM_TOOLS=${pkgs.wasm-tools}/bin/wasm-tools \
                WASM_OPT=${pkgs.binaryen}/bin/wasm-opt \
                bash scripts/rebuild-roc-examples.sh
            '';
          };
          doc = mkCheck "doc" "doc";
          cargo-check = mkCheck "cargo-check" "cargo-check";
          # Production module-size guard (#1411): fails when any
          # production .rs file exceeds 2,500 production lines.
          # src/web/markdown.rs was the last id grandfather entry; its
          # split into web/markdown/ submodules landed under #4704 and
          # the entry was removed there, completing #1438.
          prod-lines-check = mkCheck "prod-lines-check" "prod-lines-check";
          crash-gate = mkCheck "crash-gate" "crash-gate";
          # PR-gate splits of crash-gate (#551): the aggregate above runs
          # every heavy full sweep serially (~15 min, the slowest PR
          # check). These four checks partition the same tests by name
          # filter and run in parallel on PRs; crash-gate itself stays
          # for local use and the nightly full flake check, and is
          # excluded from the PR list in check-id-pr-checks.sh.
          crash-gate-sampled = mkCheck "crash-gate-sampled" "crash-gate-sampled";
          crash-gate-sweep = mkCheck "crash-gate-sweep" "crash-gate-sweep";
          crash-gate-control = mkCheck "crash-gate-control" "crash-gate-control";
          crash-gate-ingest = mkCheck "crash-gate-ingest" "crash-gate-ingest";
          # Drift guard for the generated just-recipes.json (#2729): fails
          # when the checked-in JSON disagrees with the justfile on the
          # semantic recipe fields. The recipe projects out generation
          # noise (absolute source path, body serialisation), so this is
          # green on any correctly regenerated file.
          just-recipes-drift = mkCheck "just-recipes-drift" "just-recipes-check && bash scripts/just-recipes-check-test.sh";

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
=======
        checks = {
          # CI-safe checks (read-only): cargo-fmt-check web-fmt-check clippy-lint web-lint test-sandbox test-crate-integration test-web-unit test-web-typecheck roc-test roc-examples doc build release
          # NixOS VM integration tests (Linux only): nixos-serve nixos-e2e
          default = mkCheck "ci" "ci";

          # Individual checks
          cargo-fmt-check = mkCheck "cargo-fmt-check" "cargo-fmt-check";
          web-fmt-check = mkCheck "web-fmt-check" "web-fmt-check";
          clippy-lint = mkCheck "clippy-lint" "clippy-lint";
          # id-native-shell gate (#5582): the crate is a non-default
          # workspace member, invisible to the default-member checks.
          clippy-native-shell = mkCheck "clippy-native-shell" "clippy-native-shell";
          web-lint = mkCheck "web-lint" "web-lint";
          test = mkCheck "test" "test-sandbox";
          test-unit = mkCheck "test-unit" "test-unit";
          test-crate-integration = mkCheck "test-crate-integration" "test-crate-integration";
          test-native-shell = mkCheck "test-native-shell" "test-native-shell";
          test-tui-shell = mkCheck "test-tui-shell" "test-tui-shell";
          test-hw-shell = mkCheck "test-hw-shell" "test-hw-shell";
          # Rust example guests (#7904): plaza-sdk (examples/rust-world)
          # and rust-counter (examples/rust-counter) are standalone
          # crates outside the pkgs/id workspace, so no workspace test
          # check ever ran their unit tests (9 + 2).
          test-rust-examples = mkCheck "test-rust-examples" "test-rust-examples";
          # Rebuild the Rust counter guest from source and run the
          # sandbox tests against the rebuilt module (#7904) -- the
          # roc-examples pattern. Wasm bytes are not reproducible
          # across rustc builds or build paths (the producers/code
          # sections differ between the rustup and rust-overlay
          # builds of the same pinned 1.99.1), so a byte drift gate
          # would be permanently red; what CI must prove is that the
          # module built from current source passes the conformance
          # tests that load it (src/sandbox.rs include_bytes!).
          rust-counter-wasm = mkCheckWith {
            name = "rust-counter-wasm";
            beforeCheck = ''
              export PATH="${rustToolchainWasm}/bin:$PATH"
              bash examples/rust-counter/build.sh
            '';
            checkCommand = ''
              cargo test --no-default-features --features sandbox,world --lib sandbox
            '';
          };
          test-int = mkCheck "test-int" "test-int-sandbox";
          # PR-gate shards of the integration suite (#869): the four
          # shards together run every target test-sandbox runs, in
          # parallel jobs instead of one serial ~25-minute check.
          # (3 → 4 shards in #551: the 3-way shards had drifted to
          # ~12.5 min, close to the fast-lane exit.)
          # Keep the shard argument/empty-selection regression in the PR
          # gate once, alongside shard 0, before running its real partition.
          test-shard-0 = mkCheckWith {
            name = "test-shard-0";
            checkCommand = ''
              bash scripts/test-shard-sandbox-test.sh
              just test-shard-sandbox 0 4
            '';
          };
          test-shard-1 = mkCheck "test-shard-1" "test-shard-sandbox 1 4";
          test-shard-2 = mkCheck "test-shard-2" "test-shard-sandbox 2 4";
          test-shard-3 = mkCheck "test-shard-3" "test-shard-sandbox 3 4";
          test-web = mkCheck "test-web" "test-web-sandbox";
          test-web-unit = mkCheck "test-web-unit" "test-web-unit";
          test-web-typecheck = mkCheck "test-web-typecheck" "test-web-typecheck";
          # Roc library expect() tests (#813): runs the roc-test just
          # recipe with the pinned nightly from nix/roc.nix (already in
          # nativeBuildInputs); fails on a missing compiler or a failing
          # expect — the world_compile.rs skip path is not reused here.
          roc-test = mkCheck "roc-test" "roc-test";
          # Rebuild all checked-in Roc examples with the pinned compiler, then
          # run the sandbox behavior and fuel-budget tests against them.
          roc-examples = mkCheckWith {
            name = "roc-examples";
            checkCommand = ''
              cargo test --no-default-features --features sandbox,world --lib sandbox
              cargo test --test toolchain_pin
            '';
            extraNativeBuildInputs = [
              pkgs.binaryen
              pkgs.wasm-tools
            ];
            beforeCheck = ''
              ROC=${rocCompiler}/bin/roc \
                WASM_TOOLS=${pkgs.wasm-tools}/bin/wasm-tools \
                WASM_OPT=${pkgs.binaryen}/bin/wasm-opt \
                bash scripts/rebuild-roc-examples.sh
            '';
          };
          doc = mkCheck "doc" "doc";
          cargo-check = mkCheck "cargo-check" "cargo-check";
          # Production module-size guard (#1411): fails when any
          # production .rs file exceeds 2,500 production lines.
          # src/web/markdown.rs was the last id grandfather entry; its
          # split into web/markdown/ submodules landed under #4704 and
          # the entry was removed there, completing #1438.
          prod-lines-check = mkCheck "prod-lines-check" "prod-lines-check";
          crash-gate = mkCheck "crash-gate" "crash-gate";
          # PR-gate splits of crash-gate (#551): the aggregate above runs
          # every heavy full sweep serially (~15 min, the slowest PR
          # check). These four checks partition the same tests by name
          # filter and run in parallel on PRs; crash-gate itself stays
          # for local use and the nightly full flake check, and is
          # excluded from the PR list in check-id-pr-checks.sh.
          crash-gate-sampled = mkCheck "crash-gate-sampled" "crash-gate-sampled";
          crash-gate-sweep = mkCheck "crash-gate-sweep" "crash-gate-sweep";
          crash-gate-control = mkCheck "crash-gate-control" "crash-gate-control";
          crash-gate-ingest = mkCheck "crash-gate-ingest" "crash-gate-ingest";
          # Drift guard for the generated just-recipes.json (#2729): fails
          # when the checked-in JSON disagrees with the justfile on the
          # semantic recipe fields. The recipe projects out generation
          # noise (absolute source path, body serialisation), so this is
          # green on any correctly regenerated file.
          just-recipes-drift = mkCheck "just-recipes-drift" "just-recipes-check && bash scripts/just-recipes-check-test.sh";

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
>>>>>>> Stashed changes
              };
              release = mkCheckWith {
                name = "release";
                justCmd = "release";
                extraNativeBuildInputs = variantFeaturesNativeBuildInputs;
              };
            };
            individualChecks =
              {
                # CI-safe checks (read-only): cargo-fmt-check web-fmt-check clippy-lint web-lint test-sandbox test-crate-integration test-web-unit test-web-typecheck roc-test roc-examples doc build release
                # NixOS VM integration tests (Linux only): nixos-serve nixos-world-host nixos-e2e
                # Nix flake check builds all named checks as well as default.
                # Use a link farm so the aggregate depends on those same results
                # instead of rerunning the full CI recipe in a second derivation.

                # Individual checks
                cargo-fmt-check = mkCheckRustOnly "cargo-fmt-check" "cargo-fmt-check";
                web-fmt-check = mkCheckBiome "web-fmt-check" "web-fmt-check";
                clippy-lint = mkCheck "clippy-lint" "clippy-lint";
                # id-native-shell gate (#5582): the crate is a non-default
                # workspace member, invisible to the default-member checks.
                clippy-native-shell = mkCheckCargoOnly "clippy-native-shell" "clippy-native-shell";
                # id-bevy-bridge gate (#13704): also a non-default member.
                # test-bevy-bridge runs the replay oracle, the acceptance
                # gate for a bump of the bridge's pinned bevy_ecs.
                clippy-bevy-bridge = mkCheckCargoOnly "clippy-bevy-bridge" "clippy-bevy-bridge";
                # id-bevy-presenter gate (#13705): the Bevy slice 4
                # presenter-client app, another non-default member.
                clippy-bevy-presenter = mkCheckCargoOnly "clippy-bevy-presenter" "clippy-bevy-presenter";
                web-lint = mkCheckBiome "web-lint" "web-lint";
                # test-unit plus the four shards cover the same root suite
                # as test-sandbox, without building and running that suite twice.
                test = mkCheckAggregate "id-test" [
                  "test-unit"
                  "test-shard-0"
                  "test-shard-1"
                  "test-shard-2"
                  "test-shard-3"
                ];
                test-unit = mkCheck "test-unit" "test-unit";
                test-crate-integration = mkCheck "test-crate-integration" "test-crate-integration";
                test-native-shell = mkCheckCargoOnly "test-native-shell" "test-native-shell";
                test-android-remote = mkCheckCargoOnly "test-android-remote" "test-android-remote";
                test-tui-shell = mkCheck "test-tui-shell" "test-tui-shell";
                test-hw-shell = mkCheck "test-hw-shell" "test-hw-shell";
                test-bevy-bridge = mkCheckCargoOnly "test-bevy-bridge" "test-bevy-bridge";
                test-bevy-presenter = mkCheckCargoOnly "test-bevy-presenter" "test-bevy-presenter";
                # Rust example guests (#7904): plaza-sdk (examples/rust-world)
                # and rust-counter (examples/rust-counter) are standalone
                # crates outside the pkgs/id workspace, so no workspace test
                # check ever ran their unit tests (9 + 2).
                test-rust-examples = mkCheckCargoOnly "test-rust-examples" "test-rust-examples";
                # Rebuild the Rust counter guest from source and run the
                # sandbox tests against the rebuilt module (#7904) -- the
                # roc-examples pattern. Wasm bytes are not reproducible
                # across rustc builds or build paths (the producers/code
                # sections differ between the rustup and rust-overlay
                # builds of the same pinned 1.99.1), so a byte drift gate
                # would be permanently red; what CI must prove is that the
                # module built from current source passes the conformance
                # tests that load it (src/sandbox.rs include_bytes!).
                rust-counter-wasm = mkCheckWith {
                  name = "rust-counter-wasm";
                  installWebDeps = false;
                  buildWebAssets = false;
                  beforeCheck = ''
                    export PATH="${rustToolchainWasm}/bin:$PATH"
                    bash examples/rust-counter/build.sh
                  '';
                  checkCommand = ''
                    cargo test --no-default-features --features sandbox,world --lib sandbox
                  '';
                };
                # The shards cover the integration target as well as
                # the unit/bin/doc tests assigned to shard zero.
                test-int = mkCheckAggregate "id-test-int" [
                  "test-shard-0"
                  "test-shard-1"
                  "test-shard-2"
                  "test-shard-3"
                ];
                # PR-gate shards of the integration suite (#869): the four
                # shards together run every target test-sandbox runs, in
                # parallel jobs instead of one serial ~25-minute check.
                # (3 → 4 shards in #551: the 3-way shards had drifted to
                # ~12.5 min, close to the fast-lane exit.)
                # Keep the shard argument/empty-selection regression in the PR
                # gate once, alongside shard 0, before running its real partition.
                test-shard-0 = mkCheckWith {
                  name = "test-shard-0";
                  checkCommand = ''
                    bash scripts/test-shard-sandbox-test.sh
                    just test-shard-sandbox 0 4
                  '';
                };
                test-shard-1 = mkCheck "test-shard-1" "test-shard-sandbox 1 4";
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
                  buildWebAssets = false;
                  compileRocWorldHost = false;
                  beforeCheck = ''
                    rm doc
                    mkdir doc
                    cp ${../../doc/kitty-disambiguate-v1-fixtures.json} doc/kitty-disambiguate-v1-fixtures.json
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
                roc-examples = mkCheckWith {
                  name = "roc-examples";
                  installWebDeps = false;
                  buildWebAssets = false;
                  checkCommand = ''
                    cargo test --no-default-features --features sandbox,world --lib sandbox
                    cargo test --test toolchain_pin
                  '';
                  extraNativeBuildInputs = [
                    pkgs.binaryen
                    pkgs.wasm-tools
                  ];
                  beforeCheck = ''
                    ROC=${rocCompiler}/bin/roc \
                      WASM_TOOLS=${pkgs.wasm-tools}/bin/wasm-tools \
                      WASM_OPT=${pkgs.binaryen}/bin/wasm-opt \
                      bash scripts/rebuild-roc-examples.sh
                  '';
                };
                doc = mkCheckCargoOnly "doc" "doc";
                cargo-check = mkCheck "cargo-check" "cargo-check";
                # Production module-size guard (#1411): fails when any
                # production .rs file exceeds 2,500 production lines.
                # src/web/markdown.rs was the last id grandfather entry; its
                # split into web/markdown/ submodules landed under #4704 and
                # the entry was removed there, completing #1438.
                prod-lines-check = mkCheckLean "prod-lines-check" "prod-lines-check";
                crash-gate = mkCheck "crash-gate" "crash-gate";
                # PR-gate splits of crash-gate (#551): the aggregate above runs
                # every heavy full sweep serially (~15 min, the slowest PR
                # check). These four checks partition the same tests by name
                # filter and run in parallel on PRs; crash-gate itself stays
                # for local use and the nightly full flake check, and is
                # excluded from the PR list in check-id-pr-checks.sh.
                crash-gate-sampled = mkCheck "crash-gate-sampled" "crash-gate-sampled";
                crash-gate-sweep = mkCheck "crash-gate-sweep" "crash-gate-sweep";
                crash-gate-control = mkCheck "crash-gate-control" "crash-gate-control";
                crash-gate-ingest = mkCheck "crash-gate-ingest" "crash-gate-ingest";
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

                # Playwright E2E tests (requires building the binary + browser binaries)
                test-e2e = pkgs.stdenv.mkDerivation {
                  name = "id-test-e2e";
                  src = ./.;
                  inherit buildInputs;
                  nativeBuildInputs = [
                    rustToolchain
                    pkgs.pkg-config
                    pkgs.cmake
                    pkgs.bun
                    bun2nixPkg.hook
                    pkgs.rustPlatform.cargoSetupHook
                    # TODO: Switch back to `bunx playwright test` once Bun supports Playwright's
                    # ESM config loader (.esm.preflight virtual imports). Bun's runtime doesn't handle
                    # the Node.js-specific ESM hooks that Playwright uses for TypeScript config loading.
                    # Tracking: https://github.com/oven-sh/bun/pull/28610
                    pkgs.nodejs
                  ];
                  inherit cargoDeps;
                  inherit (opensslEnv) OPENSSL_DIR;
                  inherit (opensslEnv) OPENSSL_LIB_DIR;
                  inherit (opensslEnv) OPENSSL_INCLUDE_DIR;
                  inherit (opensslEnv) PKG_CONFIG_PATH;

                  # bun2nix hook: install web deps offline via pre-fetched cache
                  inherit bunDeps;
                  bunRoot = "web";
                  bunInstallFlags = [ "--linker=hoisted" ];
                  dontUseBunBuild = true;
                  dontUseBunCheck = true;
                  dontUseBunInstall = true;
                  dontUseCmakeConfigure = true;

                  buildPhase = ''
                    export HOME=$(mktemp -d)
                    export CARGO_HOME=$HOME/.cargo

                    # @tailwindcss/cli uses @parcel/watcher (native module) which needs libstdc++
                    export LD_LIBRARY_PATH="${pkgs.stdenv.cc.cc.lib}/lib''${LD_LIBRARY_PATH:+:$LD_LIBRARY_PATH}"

                    # Build web assets (bun2nix hook already installed node_modules via bunNodeModulesInstallPhase)
                    (cd web && bun run build)

                    # Build the binary with web feature
                    cargo build --features web

                    # Install e2e deps from pre-fetched cache (separate from web deps)
                    E2E_CACHE_DIR=$(mktemp -d)
                    cp -r "${e2eBunDeps}"/share/bun-cache/. "$E2E_CACHE_DIR"
                    (cd e2e && BUN_INSTALL_CACHE_DIR="$E2E_CACHE_DIR" \
                      bun install --frozen-lockfile --linker=hoisted)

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
                      exit $e2e_status
                    )
                  '';
                  installPhase = ''
                    mkdir -p $out
                    echo "test-e2e passed at $(date)" > $out/result.txt
                  '';
                };

                nix-fmt-check = pkgs.stdenv.mkDerivation {
                  name = "id-nix-fmt-check";
                  src = ./.;
                  nativeBuildInputs = [ pkgs.nixfmt ];
                  buildPhase = ''
                    find . -name '*.nix' -not -path './web/bun.nix' -not -path './e2e/bun.nix' | xargs nixfmt --check
                  '';
                  installPhase = ''
                    mkdir -p $out
                    echo "nix-fmt-check passed at $(date)" > $out/result.txt
                  '';
                };
                treefmt-check = pkgs.stdenv.mkDerivation {
                  name = "id-treefmt-check";
                  src = ./.;
                  nativeBuildInputs = fmtBins;
                  buildPhase = ''
                    treefmt --config-file ./treefmt.toml --tree-root "$(pwd)" --ci 2>&1
                  '';
                  installPhase = ''
                    mkdir -p $out
                    echo "treefmt-check passed at $(date)" > $out/result.txt
                  '';
                };

                # Per-formatter checks (read-only validation)
                biome-check = pkgs.stdenv.mkDerivation {
                  name = "id-biome-check";
                  src = ./.;
                  nativeBuildInputs = [ pkgs.biome ];
                  buildPhase = ''
                    biome format \
                      --files-ignore-unknown=true \
                      $(find . \( -name '*.js' -o -name '*.jsx' -o -name '*.ts' -o -name '*.tsx' \
                        -o -name '*.css' -o -name '*.json' -o -name '*.graphql' \) \
                        -not -path '*/node_modules/*' -not -path '*/target/*' \
                        -not -path '*/dist/*')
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
                    find . -name '*.rs' -not -path '*/target/*' -not -path './vendor/*' \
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
                  nativeBuildInputs = [ pkgs.shfmt ];
                  buildPhase = ''
                    find . -name '*.sh' -not -path '*/node_modules/*' \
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
                      -not -path '*/dist/*' \
                      -exec prettier --check {} +
                  '';
                  installPhase = ''
                    mkdir -p $out
                    echo "prettier-check passed at $(date)" > $out/result.txt
                  '';
                };
              }
              // (
                # NixOS VM integration tests (Linux only — VMs require KVM)
                pkgs.lib.optionalAttrs pkgs.stdenv.hostPlatform.isLinux {
                  nixos-serve = pkgs.testers.runNixOSTest (
                    import ./nix/tests/serve-test.nix { idPackage = self.packages.${system}.id-web; }
                  );
                  nixos-world-host = pkgs.testers.runNixOSTest (
                    import ./nix/tests/world-host-test.nix { idPackage = self.packages.${system}.id-web; }
                  );
                  nixos-e2e = pkgs.testers.runNixOSTest (
                    import ./nix/tests/e2e-test.nix { idPackage = self.packages.${system}.id-web; }
                  );
                  nixos-playwright-e2e = pkgs.testers.runNixOSTest (
                    import ./nix/tests/playwright-e2e-test.nix {
                      idPackage = self.packages.${system}.id-web;
                      inherit e2eTestRunner;
                      playwrightBrowsers = pkgs.playwright-driver.browsers;
                    }
                  );
                  nixos-integration = pkgs.testers.runNixOSTest (
                    import ./nix/tests/integration-test.nix {
                      idPackage = self.packages.${system}.id-web;
                      inherit integrationTestRunner;
                    }
                  );
                }
              );
            ciChecks = individualChecks // ciBuildChecks;
          in
          individualChecks
          // {
            default = pkgs.linkFarm "id-ci" (
              map (name: {
                inherit name;
                path = ciChecks.${name};
              }) [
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
          # Web-enabled package (primary product)
          id-web =
            if craneLib != null && !checkRuntimePackages then
              mkCraneRuntime {
                pname = "id";
                cargoExtraArgs = "--locked -p id --features " + builtins.concatStringsSep "," variantsConfig.variant.web.features;
                nativeBuildInputs = [
                  pkgs.pkg-config
                  pkgs.cmake
                  rustToolchain
                  pkgs.bun
                  bun2nixPkg.hook
                  rocCompiler
                ];
                buildArgs = {
                  inherit bunDeps;
                  bunRoot = "web";
                  bunInstallFlags = [ "--linker=hoisted" ];
                  dontUseBunBuild = true;
                  dontUseBunCheck = true;
                  dontUseBunInstall = true;
                  dontUseCmakeConfigure = true;
                  preBuild = ''
                    # @tailwindcss/cli uses @parcel/watcher (native module) and needs libstdc++.
                    export LD_LIBRARY_PATH="${pkgs.stdenv.cc.cc.lib}/lib''${LD_LIBRARY_PATH:+:$LD_LIBRARY_PATH}"
                    cd web
                    bun run build
                    cd ..
                    ${buildWasmHost}
                  '';
                };
                meta = commonMeta // {
                  description = "A peer-to-peer file sharing CLI built with Iroh (with web UI)";
                };
              }
            else
              pkgs.rustPlatform.buildRustPackage {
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
              pkgs.bun
              bun2nixPkg.hook
              # The tests compile roc worlds. zig is not listed: its setup hook would
              # replace this derivation's build phase (buildWasmHost finds it by path).
              rocCompiler
            ];

            # bun2nix: offline web dependency installation
            inherit bunDeps;
            bunRoot = "web";
            bunInstallFlags = [ "--linker=hoisted" ];
            dontUseBunBuild = true;
            dontUseBunCheck = true;
            dontUseBunInstall = true;
            dontUseCmakeConfigure = true;

            inherit (opensslEnv) OPENSSL_DIR;
            inherit (opensslEnv) OPENSSL_LIB_DIR;
            inherit (opensslEnv) OPENSSL_INCLUDE_DIR;

            preBuild = ''
              # Build web assets (bun2nix hook already installed node_modules)
              # @tailwindcss/cli uses @parcel/watcher (native module) which needs libstdc++
              export LD_LIBRARY_PATH="${pkgs.stdenv.cc.cc.lib}/lib''${LD_LIBRARY_PATH:+:$LD_LIBRARY_PATH}"
              cd web
              bun run build
              cd ..

              ${buildWasmHost}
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
            '';

            meta = commonMeta // {
              description = "A peer-to-peer file sharing CLI built with Iroh (with web UI)";
            };
          };

          # Library-only package (no web UI, no bun required)
          id-lib =
            if craneLib != null && !checkRuntimePackages then
              mkCraneRuntime {
                pname = "id-lib";
                cargoExtraArgs = "--locked -p id --no-default-features --features " + builtins.concatStringsSep "," variantsConfig.variant.lib.features;
                nativeBuildInputs = [
                  pkgs.pkg-config
                  pkgs.cmake
                  rustToolchain
                  rocCompiler
                ];
                buildArgs = {
                  dontUseCmakeConfigure = true;
                  preBuild = buildWasmHost;
                };
                meta = commonMeta // {
                  description = "A peer-to-peer file sharing CLI built with Iroh";
                };
              }
            else
              pkgs.rustPlatform.buildRustPackage {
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
              rustToolchain
              rocCompiler
            ];

            inherit (opensslEnv) OPENSSL_DIR;
            inherit (opensslEnv) OPENSSL_LIB_DIR;
            inherit (opensslEnv) OPENSSL_INCLUDE_DIR;

            preBuild = buildWasmHost;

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
