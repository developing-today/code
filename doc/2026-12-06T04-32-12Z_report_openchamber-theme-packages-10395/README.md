# Pass 6 OpenChamber theme package gap (#10395)

**Snapshot:** 2026-12-06 04:32 UTC

**Scope:** one feature gap in portable custom theme packages. This does not cover the full theme redesign, fork synchronization, or build verification.

## Compared refs and method

- OpenChamber upstream `main`: `39cf77d17420b616cf9fee059589be1653231b8f`.
- Developing-today OpenChamber fork `main`: `109e00478023cbed1d756bca39c5bf063c2817f8`.
- Verified both heads with `git ls-remote`; compared their committed GitHub trees and read the relevant source at those refs. The theme package feature was introduced by upstream commit [`0f9e46eff837`](https://github.com/openchamber/openchamber/commit/0f9e46eff837029a25aa2f42e01884f6869bb407).
- Existing reports cover the sidebar section manager, lead identity and tracks, mobile gaps, window lifecycle, and transcript activity changes. This report covers package-based themes and their assets, a separate feature from catalog search and importing a VS Code theme JSON file.

## Feature decision

| Feature | Upstream state and evidence | Fork state at `109e00478023` | Verdict |
|---|---|---|---|
| Export, inspect, and install a portable `.octheme` theme package with its image and font assets; support an explicit `openchamber://themes/install` handoff | Upstream adds [`useThemePackageInstaller.tsx`](https://github.com/openchamber/openchamber/blob/39cf77d17420b616cf9fee059589be1653231b8f/packages/ui/src/components/sections/openchamber/useThemePackageInstaller.tsx), [`themePackage.ts`](https://github.com/openchamber/openchamber/blob/39cf77d17420b616cf9fee059589be1653231b8f/packages/ui/src/lib/theme/themePackage.ts), and server package handling in [`theme-package.ts`](https://github.com/openchamber/openchamber/blob/39cf77d17420b616cf9fee059589be1653231b8f/packages/web/server/lib/appearance/theme-package.ts). Installation is a two-step inspect then commit flow. The preview digest binds the committed bytes; replacement confirmation is bound to the installed revision. Server validation restricts archive entries and assets, serializes writes, uses atomic writes with rollback, and allows remote downloads only over HTTPS from `openchamber.dev` or its subdomains, revalidating each redirect. The upstream tests include conflict, revision-change, malformed-package, and download-host cases in [`theme-package.test.js`](https://github.com/openchamber/openchamber/blob/39cf77d17420b616cf9fee059589be1653231b8f/packages/web/server/lib/appearance/theme-package.test.js). | The fork's [`ThemeImportButton.tsx`](https://github.com/developing-today-forks/openchamber/blob/109e00478023cbed1d756bca39c5bf063c2817f8/packages/ui/src/components/sections/openchamber/ThemeImportButton.tsx) imports VS Code `.json`/`.jsonc` themes and opens the existing catalog. The current fork tree has neither the package installer hook nor the package API/helper/server paths. Existing catalog and VS Code import are useful and should remain. | **Take, adapted to the fork.** Portable bundles carry the assets with the theme and give users an explicit way to move themes between installs. Preserve the fork's current catalog and VS Code import. Reuse the inspect/digest/revision-conflict model, but keep the remote source allowlist and archive limits as explicit security requirements during implementation; do not treat the upstream package as safe just because it is a theme. |

## Verification and remaining work

The source-tree presence checks and focused source reads above are the oracle for this gap report. `git diff --check` is the documentation slice's done check. No fork files were edited, and no build or product test is claimed.

This is one feature decision, not completion of #10395. Remaining work includes the other upstream-only and removed-feature groups, current upstream merges into both forks, conflict resolution, build checks, and flake-pin verification.
