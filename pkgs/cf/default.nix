{
  lib,
  buildNpmPackage,
  fetchurl,
  nodejs,
}:

# Cloudflare `cf` CLI -- Wrangler's successor.
#   https://blog.cloudflare.com/cloudflare-cf-cli-launch/
#   Source: https://github.com/cloudflare/cf (packages/cli)
#
# Why this exists rather than using pkgs.cf / nixpkgs:
#   `cf` entered open beta 2026-09-28 and is not in nixpkgs. It covers the
#   whole Cloudflare API (2,900+ commands generated from the API's OpenAPI
#   schema, vs Wrangler's ~280 hand-written ones), prints JSON by default,
#   and uses a TypeScript config (cloudflare.config.ts); `cf migrate`
#   converts existing wrangler.jsonc projects. Cloudflare's stated plan:
#   when the beta ends, Wrangler gets one final major release pointing at
#   `cf`, then 18 months of maintenance.
#
# Standing direction (Drew, 2026-10-20): prefer `cf` for Cloudflare work;
# Wrangler (../wrangler) stays installed for existing wrangler.jsonc
# projects until they are migrated.
#
# Packaging notes (mirrors ../wrangler):
#   * npm is the only distribution channel (`npm i -g cf` upstream).
#   * The npm tarball ships no package-lock.json, so one is vendored here,
#     generated from the published package.json with devDependencies /
#     scripts stripped and `npm install --package-lock-only`. The same
#     strip is reapplied in postPatch so the lock matches package.json.
#   * Runtime deps are small: miniflare (which pulls the workerd binary),
#     @cloudflare/config, @cloudflare/runtime-types,
#     @cloudflare/build-output-utils, blake3-wasm.
#   * Upstream publishes two bin names -- cf and cloudflare -- both
#     pointing at ./bin/cf. npmInstallHook creates both.
#   * To update: bump version, update `hash`, regenerate package-lock.json
#     as above, then set npmDepsHash from the build failure message.
#
# Dependabot policy (#14164): this dir is excluded from Dependabot npm
# updates (see .github/dependabot.yml exclude-paths). The tarball `src`
# is fixed, so a lockfile-only bump cannot build -- update manually.

let
  version = "1.0.0-rc.6";
in
buildNpmPackage {
  pname = "cf";
  inherit version nodejs;

  src = fetchurl {
    url = "https://registry.npmjs.org/cf/-/cf-${version}.tgz";
    hash = "sha256-IHdDn1toqes0iRHCaO7GzkmuUp0RTJjj+r8caEtLTlA=";
  };

  postPatch = ''
    cp ${./package.json} package.json
    cp ${./package-lock.json} package-lock.json
    chmod +w package.json package-lock.json

    ${lib.getExe nodejs} -e '
      const fs = require("fs");
      const p = JSON.parse(fs.readFileSync("package.json", "utf8"));
      delete p.devDependencies;
      delete p.scripts;
      delete p.workspaces;
      fs.writeFileSync("package.json", JSON.stringify(p, null, 2));
    '
  '';

  # npmDepsFetcherVersion 2 caches packuments: required because the
  # undici override below forces `npm ci` to re-resolve metadata offline.
  # ws is overridden to 8.23.0 in ./package.json (security fix; miniflare
  # pins 8.21.0, #20538). The override reaches the build because postPatch
  # copies ./package.json over the tarball's; drop it once miniflare
  # depends on ws >= 8.23.0.
  npmDepsFetcherVersion = 2;
  npmDepsHash = "sha256-H4LP57wUzKSneBWJJ6Y+YLWPuyEYsJzd9AoEOlJOjNc=";

  npmFlags = [
    "--ignore-scripts"
    "--no-audit"
    "--no-fund"
  ];

  dontNpmBuild = true;

  meta = {
    description = "The Cloudflare CLI — manage your Cloudflare resources (Wrangler's successor, open beta)";
    homepage = "https://github.com/cloudflare/cf";
    downloadPage = "https://www.npmjs.com/package/cf";
    license = with lib.licenses; [
      mit
      asl20
    ];
    mainProgram = "cf";
    platforms = lib.platforms.all;
  };
}
