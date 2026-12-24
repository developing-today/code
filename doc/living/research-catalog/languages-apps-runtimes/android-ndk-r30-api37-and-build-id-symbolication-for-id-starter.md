# Android NDK r30 (API 37) & Build-ID Crash Symbolication for id Android (Starter Draft)

- **Slug**: `android-ndk-r30-api37-and-build-id-symbolication-for-id-starter`
- **Category**: Android Toolchains & Crash Triage
- **Lane**: `languages-apps-runtimes` (Lane 3)
- **Status**: `r1` (starter)
- **Last Researched**: `2026-12-24`
- **Next Refresh**: `2027-03-24`
- **Related Items**:
  - [Android NDK r29 → r30 (API 37) & r31 Beta 1: clang-r574158c, Build-ID ndk-stack & LLDB APK Fixes (Late 2026 Refresh)](./android-ndk-r29-to-r31-beta1-api37-clang-r574158c-ndk-stack-and-lldb-apk-fixes-2026.md)
- **Tracking**: `Refs #20785`

## Seed Scope

Upgrade `id` and ROC Arcade Android CI toolchains to **`NDK r30`** (`clang-r574158c`, API 37):

1. **Build-ID Symbol Pipeline**: Verify `--build-id` is preserved in all Rust/Zig `.so` targets and test `ndk-stack --sym native-debug-symbols.zip`.
2. **LLDB & LTO Verification**: Confirm `Issue 2073` (LTO exceptions) and `Issue 2234` (last-entry APK `.so` debugging) are resolved on `r30`.
