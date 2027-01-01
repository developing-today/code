# The id book (#13332): render pkgs/id/book with mdBook
# into static HTML, sandboxed, with the flake-pinned mdbook from
# nixpkgs and no network access. Exposed as the .#id-docs flake
# output, so CI builds it through the ordinary flake-check path like
# every other output. Mirrors pkgs/atlas-search/docs.nix (#13251),
# which mirrors pkgs/fleet/docs.nix (#13165), which mirrors
# pkgs/mcpx/docs.nix (#1939, Approach C) minus the
# mcpx-specific Go preprocessors, which the id book does not use.
#
# The base URL is a derivation argument (the #1941 pattern): `siteUrl`
# is baked into the rendered book as mdBook's output.html.site-url, so
# a local build, the CI build, and a deployed build differ only in
# that one value. The flake output uses the default "/"; the GitHub
# Pages deploy overrides it with "/code/id/" (the id book's
# path inside the repository's project site — mdBook needs the real
# hosting path or its generated 404 page points assets at the domain
# root), e.g. `idDocs.override { siteUrl = "/code/id/"; }`.
{
  lib,
  runCommand,
  mdbook,
  rustPlatform,
  writeText,
  siteUrl ? "/",
}:
let
  # mdBook 0.5.4 indexes body terms again in the breadcrumb field.
  # Use the upstream per-field fix for this book only. Remove the pin
  # once nixpkgs ships mdBook with elasticlunr-rs >= 3.1.0.
  searchPatch = writeText "mdbook-0.5.4-search.patch" ''
    --- a/Cargo.lock
    +++ b/Cargo.lock
    @@ -446,7 +446,7 @@
     [[package]]
     name = "elasticlunr-rs"
    -version = "3.0.2"
    +version = "3.1.0"
     source = "registry+https://github.com/rust-lang/crates.io-index"
    -checksum = "41e83863a500656dfa214fee6682de9c5b9f03de6860fec531235ed2ae9f6571"
    +checksum = "2b40e20979244f65741f32baab82c0f12953b13ce78b15d644764556be123f09"
     dependencies = [
      "regex",
  '';
  compactSearch = writeText "mdbook-search-numbers.patch" ''
    --- a/crates/mdbook-html/src/html_handlebars/search.rs
    +++ b/crates/mdbook-html/src/html_handlebars/search.rs
    @@ -266,3 +266,17 @@
         // BTreeMap internally and can force a stable ordering of map keys.
    -    let json_contents = serde_json::to_value(&json_contents)?;
    +    // Keep heading links. Unit term frequencies need two fewer bytes
    +    // as JSON integers, with the same value after JSON.parse.
    +    fn compact_frequencies(value: &mut serde_json::Value) {
    +        if let Some(node) = value.as_object_mut() {
    +            for (key, child) in node {
    +                if key == "tf" && child.as_f64() == Some(1.0) {
    +                    *child = 1.into();
    +                } else {
    +                    compact_frequencies(child);
    +                }
    +            }
    +        }
    +    }
    +    let mut json_contents = serde_json::to_value(&json_contents)?;
    +    compact_frequencies(&mut json_contents["index"]["index"]);
         let json_contents = serde_json::to_string(&json_contents)?;
  '';
  bookRenderer =
    if mdbook.version == "0.5.4" then
      mdbook.overrideAttrs (old: {
        patches = (old.patches or [ ]) ++ [
          searchPatch
          compactSearch
        ];
        # Only two bodies contain "text" in this upstream fixture.
        # The other three occurrences are in headings with empty bodies.
        postPatch = (old.postPatch or "") + ''
          substituteInPlace tests/testsuite/search.rs \
            --replace-fail 'assert_eq!(textidx["df"], 5);' 'assert_eq!(textidx["df"], 2);'
        '';
        # Keep the upstream byte comparison. Verify the corrected snapshot
        # against its reviewed digest before supplying it to the test.
        preCheck = (old.preCheck or "") + ''
          fixture=tests/testsuite/search/reasonable_search_index
          target/*/release/mdbook build "$fixture" --dest-dir "$TMPDIR/sample"
          index=("$TMPDIR"/sample/searchindex*.js)
          echo "f24fd04efb713cda77db45f23d09672fe68d22333203f6bae15e27f53cabad75  $index" | sha256sum -c -
          cp "$index" "$fixture/expected_index.js"
        '';
        cargoDeps = rustPlatform.fetchCargoVendor {
          inherit (old) src pname version;
          patches = [ searchPatch ];
          hash = "sha256-dAPFu/aENwYNSq60inoYluhBtlTRNLnCpDEdSNmWstw=";
        };
      })
    else
      mdbook;

  # Only the book inputs enter the store: book.toml plus the book
  # tree. The Rust sources next to them are not book content and stay
  # out.
  src = lib.fileset.toSource {
    root = ./.;
    fileset = lib.fileset.unions [
      ./book.toml
      ./book
    ];
  };
in
runCommand "id-docs"
  {
    nativeBuildInputs = [
      bookRenderer
    ];
    meta = {
      description = "id documentation book (mdBook rendering of pkgs/id/book)";
      homepage = "https://github.com/developing-today/code";
      license = with lib.licenses; [
        mit
        asl20
      ];
    };
  }
  ''
    cp -r ${src} work
    chmod -R u+w work
    cd work
    # Links that escape the book source tree would 404 in the rendered
    # book: from book/, ../README.md means pkgs/id/README.md,
    # which is not part of the artifact. Rewrite those links — in the
    # copied pages only, the sources keep their relative links for
    # GitHub — to the file's repository URL, at the depth where the
    # link escapes: ../ from a top-level page, ../../ from a page one
    # directory down. Links that stay inside book/ are left for
    # mdBook to resolve. (Same treatment as pkgs/atlas-search/docs.nix.)
    repoURL="https://github.com/developing-today/code/blob/main/pkgs/id/"
    find book -maxdepth 1 -name '*.md' -exec sed -i \
      "s|](\\.\\./|](''${repoURL}|g" {} +
    find book -mindepth 2 -maxdepth 2 -name '*.md' -exec sed -i \
      "s|](\\.\\./\\.\\./|](''${repoURL}|g" {} +
    # Bake the base URL into the book (see the siteUrl argument above).
    export MDBOOK_OUTPUT__HTML__SITE_URL="${siteUrl}"
    mdbook build --dest-dir $out
    # Enforce the download size for local and Pages builds, including
    # the JavaScript wrapper. A missing index would make search unusable.
    indexes=("$out"/searchindex*.js)
    [[ ''${#indexes[@]} -eq 1 && -s "''${indexes[0]}" ]]
    bytes=$(wc -c < "''${indexes[0]}")
    echo "ID search index is $bytes bytes"
    ((bytes < 10000000))
  ''
