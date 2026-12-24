# R8 Configuration Analyzer & Keep-Rule Hygiene Gates in Android CI

- **Slug**: `r8-configuration-analyzer-android-ci`
- **Category**: `software-tools`
- **Lane**: `lane-3 (languages-apps-runtimes)`
- **Status**: `r1` (Starter Draft — Queued for Deep Research)
- **Last Researched**: `2026-12-21`
- **Next Refresh**: `2027-01-21`
- **Related Items**:
  - [Android Startup & ANR Engineering: R8 Full Mode & Baseline Profiles](../topics-concepts/android-r8-full-mode-baseline-startup-profiles-2026.md)
  - [Testing Doctrine: PBT & MBT](../crosscutting/testing-doctrine-pbt-mbt.md)

## Overview

Overly broad ProGuard/R8 `-keep` rules (especially from third-party SDK consumer rules) silently disable dead-code elimination, class merging, and method inlining in Android release builds. As demonstrated in Grab's October 2026 engineering case study (which reclaimed an additional ~3.6% APK size on top of R8 Full Mode), tracking **R8 Configuration Analyzer** scores in CI as a pre-merge gate prevents keep-rule rot across releases.

## Open Questions for Deep Research (`r2`)

1. Document how to invoke the R8 Configuration Analyzer headlessly in Gradle/Nix CI and fail PRs that introduce broad wildcard `-keep class **` rules.
2. Audit minimal JNI / UniFFI keep rules required so Rust-backed Android apps stay 100% compatible with R8 Full Mode.

## Primary Links

- [How Grab Cut ANRs by 32%: R8 Full Mode & Configuration Analyzer (Nov 2026)](https://medium.com/@androidlab/how-grab-cut-anrs-by-32-an-r8-and-baseline-profiles-checklist-for-faster-app-startup-a596d37568a2)
