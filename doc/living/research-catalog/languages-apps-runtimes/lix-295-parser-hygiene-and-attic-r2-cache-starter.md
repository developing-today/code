# Starter Draft: Lix 2.95 Parser Hygiene & Attic/R2 Chunked Binary Cache for developing-today/code

- **Slug**: `lix-295-parser-hygiene-and-attic-r2-cache-starter`
- **Lane**: `languages-apps-runtimes` (Lane 3)
- **Batch**: `lane3-b053`
- **Status**: `r1` (starter draft)
- **Last Researched**: `2026-12-24`
- **Next Refresh**: `2027-03-24`
- **Tracking**: `Refs #20785`
- **Parent Deep-Dive**: [Nix 2.30 vs. Lix 2.95 ("Kakigōri") & Cloudflare R2 Binary Caching with Attic (2026)](./nix-lix-and-cloudflare-r2-binary-cache-2026.md)

## Open Questions to Verify in Next Pass

1. **Flake Portability Check**: Run `lix 2.95` evaluation over `developing-today/code` Nix expressions to catch any `broken-string-indentation`, `rec-set-merges`, or `ancient-let` warnings/errors.
2. **Attic Chunk Size Tuning on R2**: Measure deduplication ratio and cold-pull speed on `developing-today/code` Rust + Zig + Roc closures using Attic's 16 KB–256 KB chunking + `zstd` over Cloudflare R2.
