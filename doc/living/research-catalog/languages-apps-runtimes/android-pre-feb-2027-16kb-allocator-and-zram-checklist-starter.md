# Starter Draft: Pre-Feb-2027 Android 16 KB Allocator & ZRAM Verification Checklist for id & ROC Arcade

- **Slug**: `android-pre-feb-2027-16kb-allocator-and-zram-checklist-starter`
- **Lane**: `languages-apps-runtimes` (Lane 3)
- **Batch**: `lane3-b053`
- **Status**: `r1` (starter draft)
- **Last Researched**: `2026-12-24`
- **Next Refresh**: `2027-03-24`
- **Tracking**: `Refs #20785`
- **Parent Deep-Dive**: [Android 16 KB Page-Size Enforcement (Feb 1, 2027 Deadline) & Custom Allocator / ZRAM Rules for Rust & Zig Native Apps (Late-2026 Refresh)](./android-17-art-16kb-page-size-and-rust-jni-abi-2026.md)

## Open Questions to Verify in Next Pass

1. **Automated 16 KB CI Gate**: Confirm every `.so` inside `id` and ROC Arcade APKs/AABs passes 16 KB `PT_LOAD` and zip-boundary verification ahead of **February 1, 2027**.
2. **Allocator Audit**: Check `mimalloc` / custom Rust & Zig buffer pools for hard-coded `4096` page constants, dense-first slab behavior, immediate `madvise(MADV_DONTNEED)` on large buffers, and ZRAM-friendly zero-on-free options.
