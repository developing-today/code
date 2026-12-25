//! Build script for `id`: composition metadata stamping (#14056 S5) and
//! frontend asset setup (#6377, #7152).

use std::collections::BTreeMap;
use std::env;
use std::fmt::Write as _;
use std::fs;
use std::path::Path;
use std::process;

// =============================================================================
// Pure-std BLAKE3-256 (standard unkeyed mode, arbitrary multi-chunk Merkle tree)
// =============================================================================

const BLAKE3_BLOCK_LEN: usize = 64;
const BLAKE3_CHUNK_LEN: usize = 1024;

const BLAKE3_CHUNK_START: u32 = 1 << 0;
const BLAKE3_CHUNK_END: u32 = 1 << 1;
const BLAKE3_PARENT: u32 = 1 << 2;
const BLAKE3_ROOT: u32 = 1 << 3;

const BLAKE3_IV: [u32; 8] = [
    0x6A09_E667,
    0xBB67_AE85,
    0x3C6E_F372,
    0xA54F_F53A,
    0x510E_527F,
    0x9B05_688C,
    0x1F83_D9AB,
    0x5BE0_CD19,
];

const BLAKE3_MSG_PERMUTATION: [usize; 16] = [2, 6, 3, 10, 7, 0, 4, 13, 1, 11, 12, 5, 9, 14, 15, 8];

const fn blake3_g(state: &mut [u32; 16], a: usize, b: usize, c: usize, d: usize, mx: u32, my: u32) {
    state[a] = state[a].wrapping_add(state[b]).wrapping_add(mx);
    state[d] = (state[d] ^ state[a]).rotate_right(16);
    state[c] = state[c].wrapping_add(state[d]);
    state[b] = (state[b] ^ state[c]).rotate_right(12);
    state[a] = state[a].wrapping_add(state[b]).wrapping_add(my);
    state[d] = (state[d] ^ state[a]).rotate_right(8);
    state[c] = state[c].wrapping_add(state[d]);
    state[b] = (state[b] ^ state[c]).rotate_right(7);
}

const fn blake3_round(state: &mut [u32; 16], m: &[u32; 16]) {
    // Mix columns.
    blake3_g(state, 0, 4, 8, 12, m[0], m[1]);
    blake3_g(state, 1, 5, 9, 13, m[2], m[3]);
    blake3_g(state, 2, 6, 10, 14, m[4], m[5]);
    blake3_g(state, 3, 7, 11, 15, m[6], m[7]);
    // Mix diagonals.
    blake3_g(state, 0, 5, 10, 15, m[8], m[9]);
    blake3_g(state, 1, 6, 11, 12, m[10], m[11]);
    blake3_g(state, 2, 7, 8, 13, m[12], m[13]);
    blake3_g(state, 3, 4, 9, 14, m[14], m[15]);
}

fn blake3_permute(m: &mut [u32; 16]) {
    let mut permuted = [0u32; 16];
    for (dst, &src_idx) in permuted.iter_mut().zip(BLAKE3_MSG_PERMUTATION.iter()) {
        *dst = m[src_idx];
    }
    *m = permuted;
}

#[allow(clippy::cast_possible_truncation)]
fn blake3_compress(
    chaining_value: &[u32; 8],
    block_words: &[u32; 16],
    counter: u64,
    block_len: u32,
    flags: u32,
) -> [u32; 16] {
    let mut state = [
        chaining_value[0],
        chaining_value[1],
        chaining_value[2],
        chaining_value[3],
        chaining_value[4],
        chaining_value[5],
        chaining_value[6],
        chaining_value[7],
        BLAKE3_IV[0],
        BLAKE3_IV[1],
        BLAKE3_IV[2],
        BLAKE3_IV[3],
        counter as u32,
        (counter >> 32) as u32,
        block_len,
        flags,
    ];
    let mut block = *block_words;
    for round in 0..7 {
        blake3_round(&mut state, &block);
        if round < 6 {
            blake3_permute(&mut block);
        }
    }
    for i in 0..8 {
        state[i] ^= state[i + 8];
        state[i + 8] ^= chaining_value[i];
    }
    state
}

const fn blake3_first_8_words(compression_output: [u32; 16]) -> [u32; 8] {
    [
        compression_output[0],
        compression_output[1],
        compression_output[2],
        compression_output[3],
        compression_output[4],
        compression_output[5],
        compression_output[6],
        compression_output[7],
    ]
}

fn blake3_words_from_le_block(block: &[u8; BLAKE3_BLOCK_LEN]) -> [u32; 16] {
    let mut words = [0u32; 16];
    for (idx, word) in words.iter_mut().enumerate() {
        let off = idx * 4;
        *word = u32::from_le_bytes([block[off], block[off + 1], block[off + 2], block[off + 3]]);
    }
    words
}

struct Blake3Output {
    input_cv: [u32; 8],
    block_words: [u32; 16],
    counter: u64,
    block_len: u32,
    flags: u32,
}

impl Blake3Output {
    fn chaining_value(&self) -> [u32; 8] {
        blake3_first_8_words(blake3_compress(
            &self.input_cv,
            &self.block_words,
            self.counter,
            self.block_len,
            self.flags,
        ))
    }

    fn root_output_32(&self) -> [u8; 32] {
        let words = blake3_compress(
            &self.input_cv,
            &self.block_words,
            0,
            self.block_len,
            self.flags | BLAKE3_ROOT,
        );
        let mut out = [0u8; 32];
        for (i, &word) in words.iter().take(8).enumerate() {
            let bytes = word.to_le_bytes();
            let off = i * 4;
            out[off] = bytes[0];
            out[off + 1] = bytes[1];
            out[off + 2] = bytes[2];
            out[off + 3] = bytes[3];
        }
        out
    }
}

struct Blake3ChunkState {
    cv: [u32; 8],
    chunk_counter: u64,
    block: [u8; BLAKE3_BLOCK_LEN],
    block_len: u8,
    blocks_compressed: u8,
    flags: u32,
}

impl Blake3ChunkState {
    const fn new(key_words: [u32; 8], chunk_counter: u64, flags: u32) -> Self {
        Self {
            cv: key_words,
            chunk_counter,
            block: [0u8; BLAKE3_BLOCK_LEN],
            block_len: 0,
            blocks_compressed: 0,
            flags,
        }
    }

    const fn len(&self) -> usize {
        BLAKE3_BLOCK_LEN * (self.blocks_compressed as usize) + (self.block_len as usize)
    }

    const fn start_flag(&self) -> u32 {
        if self.blocks_compressed == 0 {
            BLAKE3_CHUNK_START
        } else {
            0
        }
    }

    #[allow(clippy::cast_possible_truncation)]
    fn update(&mut self, mut input: &[u8]) {
        while !input.is_empty() {
            if usize::from(self.block_len) == BLAKE3_BLOCK_LEN {
                let block_words = blake3_words_from_le_block(&self.block);
                self.cv = blake3_first_8_words(blake3_compress(
                    &self.cv,
                    &block_words,
                    self.chunk_counter,
                    BLAKE3_BLOCK_LEN as u32,
                    self.flags | self.start_flag(),
                ));
                self.blocks_compressed += 1;
                self.block = [0u8; BLAKE3_BLOCK_LEN];
                self.block_len = 0;
            }

            let want = BLAKE3_BLOCK_LEN - usize::from(self.block_len);
            let take = want.min(input.len());
            let start = usize::from(self.block_len);
            self.block[start..start + take].copy_from_slice(&input[..take]);
            self.block_len += take as u8;
            input = &input[take..];
        }
    }

    fn output(&self) -> Blake3Output {
        Blake3Output {
            input_cv: self.cv,
            block_words: blake3_words_from_le_block(&self.block),
            counter: self.chunk_counter,
            block_len: u32::from(self.block_len),
            flags: self.flags | self.start_flag() | BLAKE3_CHUNK_END,
        }
    }
}

#[allow(clippy::cast_possible_truncation)]
fn blake3_parent_output(
    left_cv: [u32; 8],
    right_cv: [u32; 8],
    key_words: [u32; 8],
    flags: u32,
) -> Blake3Output {
    let mut block_words = [0u32; 16];
    block_words[..8].copy_from_slice(&left_cv);
    block_words[8..].copy_from_slice(&right_cv);
    Blake3Output {
        input_cv: key_words,
        block_words,
        counter: 0,
        block_len: BLAKE3_BLOCK_LEN as u32,
        flags: BLAKE3_PARENT | flags,
    }
}

fn blake3_parent_cv(
    left_cv: [u32; 8],
    right_cv: [u32; 8],
    key_words: [u32; 8],
    flags: u32,
) -> [u32; 8] {
    blake3_parent_output(left_cv, right_cv, key_words, flags).chaining_value()
}

struct Blake3Hasher {
    chunk_state: Blake3ChunkState,
    key_words: [u32; 8],
    cv_stack: [[u32; 8]; 54],
    cv_stack_len: usize,
    flags: u32,
}

impl Blake3Hasher {
    const fn new() -> Self {
        Self {
            chunk_state: Blake3ChunkState::new(BLAKE3_IV, 0, 0),
            key_words: BLAKE3_IV,
            cv_stack: [[0u32; 8]; 54],
            cv_stack_len: 0,
            flags: 0,
        }
    }

    const fn push_stack(&mut self, cv: [u32; 8]) {
        if self.cv_stack_len < self.cv_stack.len() {
            self.cv_stack[self.cv_stack_len] = cv;
            self.cv_stack_len += 1;
        }
    }

    const fn pop_stack(&mut self) -> [u32; 8] {
        self.cv_stack_len = self.cv_stack_len.saturating_sub(1);
        self.cv_stack[self.cv_stack_len]
    }

    fn add_chunk_chaining_value(&mut self, mut new_cv: [u32; 8], mut total_chunks: u64) {
        while total_chunks & 1 == 0 {
            let left_cv = self.pop_stack();
            new_cv = blake3_parent_cv(left_cv, new_cv, self.key_words, self.flags);
            total_chunks >>= 1;
        }
        self.push_stack(new_cv);
    }

    fn update(&mut self, mut input: &[u8]) {
        while !input.is_empty() {
            if self.chunk_state.len() == BLAKE3_CHUNK_LEN {
                let chunk_cv = self.chunk_state.output().chaining_value();
                let total_chunks = self.chunk_state.chunk_counter + 1;
                self.add_chunk_chaining_value(chunk_cv, total_chunks);
                self.chunk_state = Blake3ChunkState::new(self.key_words, total_chunks, self.flags);
            }
            let want = BLAKE3_CHUNK_LEN - self.chunk_state.len();
            let take = want.min(input.len());
            self.chunk_state.update(&input[..take]);
            input = &input[take..];
        }
    }

    fn finalize(&self) -> [u8; 32] {
        let mut output = self.chunk_state.output();
        let mut parent_nodes_remaining = self.cv_stack_len;
        while parent_nodes_remaining > 0 {
            parent_nodes_remaining -= 1;
            output = blake3_parent_output(
                self.cv_stack[parent_nodes_remaining],
                output.chaining_value(),
                self.key_words,
                self.flags,
            );
        }
        output.root_output_32()
    }
}

fn blake3_hex(input: &[u8]) -> String {
    let mut hasher = Blake3Hasher::new();
    hasher.update(input);
    let digest = hasher.finalize();
    let mut hex = String::with_capacity(64);
    for byte in digest {
        let _ = write!(hex, "{byte:02x}");
    }
    hex
}

// =============================================================================
// Minimal panic-free TOML [package] extractor for workspace crates
// =============================================================================

fn strip_toml_comment(line: &str) -> &str {
    let mut in_double = false;
    let mut in_single = false;
    let mut escaped = false;
    for (idx, ch) in line.char_indices() {
        if escaped {
            escaped = false;
            continue;
        }
        match ch {
            '\\' if in_double => escaped = true,
            '"' if !in_single => in_double = !in_double,
            '\'' if !in_double => in_single = !in_single,
            '#' if !in_double && !in_single => return &line[..idx],
            _ => {}
        }
    }
    line
}

fn parse_toml_string_literal(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if let Some(rest) = trimmed.strip_prefix('"').and_then(|s| s.strip_suffix('"')) {
        return Some(rest.to_owned());
    }
    if let Some(rest) = trimmed
        .strip_prefix('\'')
        .and_then(|s| s.strip_suffix('\''))
    {
        return Some(rest.to_owned());
    }
    None
}

fn extract_section_string(toml_content: &str, target_section: &str, key: &str) -> Option<String> {
    let mut current_section = String::new();
    for raw_line in toml_content.lines() {
        let line = strip_toml_comment(raw_line).trim();
        if line.is_empty() {
            continue;
        }
        if line.starts_with('[') && line.ends_with(']') && !line.starts_with("[[") {
            line[1..line.len() - 1]
                .trim()
                .clone_into(&mut current_section);
            continue;
        }
        if current_section == target_section
            && let Some((lhs, rhs)) = line.split_once('=')
            && lhs.trim() == key
            && let Some(val) = parse_toml_string_literal(rhs)
        {
            return Some(val);
        }
    }
    None
}

fn package_uses_workspace_version(toml_content: &str) -> bool {
    let mut current_section = String::new();
    for raw_line in toml_content.lines() {
        let line = strip_toml_comment(raw_line).trim();
        if line.is_empty() {
            continue;
        }
        if line.starts_with('[') && line.ends_with(']') && !line.starts_with("[[") {
            line[1..line.len() - 1]
                .trim()
                .clone_into(&mut current_section);
            continue;
        }
        if current_section == "package"
            && let Some((lhs, rhs)) = line.split_once('=')
        {
            let lhs = lhs.trim();
            let rhs = rhs.trim();
            if lhs == "version.workspace" && rhs == "true" {
                return true;
            }
            if lhs == "version"
                && rhs.starts_with('{')
                && rhs.contains("workspace")
                && rhs.contains("true")
            {
                return true;
            }
        }
    }
    false
}

fn collect_workspace_crate_versions(
    manifest_dir: &Path,
) -> Result<(BTreeMap<String, String>, Vec<String>), String> {
    let root_cargo_path = manifest_dir.join("Cargo.toml");
    let root_cargo = fs::read_to_string(&root_cargo_path)
        .map_err(|err| format!("failed to read {}: {err}", root_cargo_path.display()))?;
    let workspace_version = extract_section_string(&root_cargo, "workspace.package", "version")
        .or_else(|| extract_section_string(&root_cargo, "package", "version"));

    let crates_dir = manifest_dir.join("crates");
    let entries = fs::read_dir(&crates_dir)
        .map_err(|err| format!("failed to read {}: {err}", crates_dir.display()))?;

    let mut member_dirs = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() && path.join("Cargo.toml").is_file() {
            member_dirs.push(path);
        }
    }
    member_dirs.sort();

    let mut versions = BTreeMap::new();
    let mut rerun_paths = Vec::new();

    for member_dir in member_dirs {
        let cargo_path = member_dir.join("Cargo.toml");
        if let Ok(rel) = cargo_path.strip_prefix(manifest_dir) {
            rerun_paths.push(rel.display().to_string());
        }
        let content = fs::read_to_string(&cargo_path)
            .map_err(|err| format!("failed to read {}: {err}", cargo_path.display()))?;
        let Some(name) = extract_section_string(&content, "package", "name") else {
            return Err(format!(
                "missing [package] name in {}",
                cargo_path.display()
            ));
        };
        let version = match extract_section_string(&content, "package", "version") {
            Some(v) => v,
            None if package_uses_workspace_version(&content) => workspace_version
                .clone()
                .ok_or_else(|| {
                    format!(
                        "{} uses workspace version, but root Cargo.toml has no workspace/package version",
                        cargo_path.display()
                    )
                })?,
            None => {
                return Err(format!(
                    "missing [package] version in {}",
                    cargo_path.display()
                ));
            }
        };
        versions.insert(name, version);
    }

    Ok((versions, rerun_paths))
}

fn emit_composition_env(manifest_dir: &Path) -> Result<(), String> {
    println!("cargo:rerun-if-changed=Cargo.lock");
    println!("cargo:rerun-if-changed=composition/catalogue.toml");
    println!("cargo:rerun-if-changed=rust-toolchain.toml");

    let target = env::var("TARGET")
        .or_else(|_| env::var("HOST"))
        .unwrap_or_else(|_| "unknown".to_owned());
    println!("cargo:rustc-env=ID_BUILD_TARGET={target}");

    let lockfile_path = manifest_dir.join("Cargo.lock");
    let lockfile_bytes = fs::read(&lockfile_path)
        .map_err(|err| format!("failed to read {}: {err}", lockfile_path.display()))?;
    let lockfile_hash = blake3_hex(&lockfile_bytes);
    println!("cargo:rustc-env=ID_LOCKFILE_BLAKE3={lockfile_hash}");

    let (versions, rerun_paths) = collect_workspace_crate_versions(manifest_dir)?;
    for rel in rerun_paths {
        println!("cargo:rerun-if-changed={rel}");
    }
    let mut encoded = String::new();
    for (idx, (name, version)) in versions.iter().enumerate() {
        if idx > 0 {
            encoded.push(',');
        }
        let _ = write!(encoded, "{name}@{version}");
    }
    println!("cargo:rustc-env=ID_WORKSPACE_CRATE_VERSIONS={encoded}");

    Ok(())
}

// =============================================================================
// Frontend web/dist asset checks (#6377, #7152)
// =============================================================================

fn dist_has_assets(web_dist: &Path) -> bool {
    match fs::read_dir(web_dist) {
        Ok(entries) => entries
            .flatten()
            .any(|entry| entry.file_name() != ".gitkeep"),
        Err(_) => false,
    }
}

/// The cargo directive declaring `web_dist` as a build-script input.
///
/// The built assets under `web/dist` are untracked build output (only
/// the `.gitkeep` placeholder is tracked), so without a declared input
/// cargo is not guaranteed to re-run this script when the frontend
/// output changes: a rebuilt frontend could be embedded stale, and a
/// release build could skip the asset assertion in `main` against a
/// changed dist. Emitting `cargo:rerun-if-changed` for the directory
/// makes the build system detect web-asset variant changes (#6377).
fn rerun_if_changed_directive(web_dist: &Path) -> String {
    format!("cargo:rerun-if-changed={}", web_dist.display())
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::{
        blake3_hex, dist_has_assets, extract_section_string, package_uses_workspace_version,
        rerun_if_changed_directive,
    };
    use std::fs;
    use std::path::{Path, PathBuf};
    use std::time::{SystemTime, UNIX_EPOCH};

    fn temp_dir(name: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("id-build-test-{name}-{nanos}"));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn official_input(len: usize) -> Vec<u8> {
        (0..len).map(|i| (i % 251) as u8).collect()
    }

    #[test]
    fn blake3_matches_official_test_vectors_across_chunk_boundaries() {
        // Official BLAKE3 test vectors (test_vectors.json) for input byte i % 251:
        assert_eq!(
            blake3_hex(&official_input(0)),
            "af1349b9f5f9a1a6a0404dea36dcc9499bcb25c9adc112b7cc9a93cae41f3262"
        );
        assert_eq!(
            blake3_hex(&official_input(1)),
            "2d3adedff11b61f14c886e35afa036736dcd87a74d27b5c1510225d0f592e213"
        );
        assert_eq!(
            blake3_hex(&official_input(64)),
            "4eed7141ea4a5cd4b788606bd23f46e212af9cacebacdc7d1f4c6dc7f2511b98"
        );
        assert_eq!(
            blake3_hex(&official_input(1024)),
            "42214739f095a406f3fc83deb889744ac00df831c10daa55189b5d121c855af7"
        );
        assert_eq!(
            blake3_hex(&official_input(1025)),
            "d00278ae47eb27b34faecf67b4fe263f82d5412916c1ffd97c8cb7fb814b8444"
        );
        assert_eq!(
            blake3_hex(&official_input(2048)),
            "e776b6028c7cd22a4d0ba182a8bf62205d2ef576467e838ed6f2529b85fba24a"
        );
        assert_eq!(
            blake3_hex(&official_input(2049)),
            "5f4d72f40d7a5f82b15ca2b2e44b1de3c2ef86c426c95c1af0b6879522563030"
        );
    }

    #[test]
    fn toml_package_parser_handles_versions_and_comments() {
        let sample = r#"
[package]
name = "id-core" # inline comment
version = "0.1.0"

[dependencies]
serde = { version = "1.0" }
"#;
        assert_eq!(
            extract_section_string(sample, "package", "name").as_deref(),
            Some("id-core")
        );
        assert_eq!(
            extract_section_string(sample, "package", "version").as_deref(),
            Some("0.1.0")
        );
        assert!(!package_uses_workspace_version(sample));

        let ws_sample = r#"
[package]
name = "id-demo"
version.workspace = true
"#;
        assert!(package_uses_workspace_version(ws_sample));
    }

    #[test]
    fn empty_or_gitkeep_only_is_false() {
        let dir = temp_dir("empty");
        assert!(!dist_has_assets(&dir));

        fs::write(dir.join(".gitkeep"), "").unwrap();
        assert!(!dist_has_assets(&dir));

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn real_asset_is_true() {
        let dir = temp_dir("assets");
        fs::write(dir.join(".gitkeep"), "").unwrap();
        fs::write(dir.join("index.html"), "<html></html>").unwrap();
        assert!(dist_has_assets(&dir));

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn rerun_directive_declares_the_dist_dir() {
        let dir = Path::new("/pkg/web/dist");
        assert_eq!(
            rerun_if_changed_directive(dir),
            "cargo:rerun-if-changed=/pkg/web/dist"
        );
    }
}

fn main() {
    let manifest_dir_str = env::var("CARGO_MANIFEST_DIR").unwrap_or_else(|_| ".".to_owned());
    let manifest_dir = Path::new(&manifest_dir_str);

    // Always emit composition stamping inputs BEFORE the `web` early return (#14056 S5).
    if let Err(err) = emit_composition_env(manifest_dir) {
        eprintln!("id build.rs composition error: {err}");
        process::exit(1);
    }

    let web_dist = manifest_dir.join("web").join("dist");

    if env::var("CARGO_FEATURE_WEB").is_err() {
        return;
    }

    // Release builds embed whatever `web/dist` holds. Substituting an
    // empty directory there would ship an executable whose web UI
    // 404s every asset (AGENTS.md: the web variant requires the
    // frontend built first), so a release build with missing or
    // empty assets fails explicitly instead (#7152, Codex P1). Dev
    // builds keep the convenience this script exists for: a dummy
    // dist lets `cargo check` / `cargo test` compile on a clean
    // checkout where the frontend has not been built.
    let profile = env::var("PROFILE").unwrap_or_default();
    if profile == "release" {
        if !dist_has_assets(&web_dist) {
            eprintln!(
                "release build with the `web` feature requires built frontend assets in {}, \
                 but it is missing or empty — build them first: \
                 cd web && bun install && bun run build",
                web_dist.display()
            );
            process::exit(1);
        }
        println!("{}", rerun_if_changed_directive(&web_dist));
        return;
    }

    if !web_dist.exists() {
        let _ = fs::create_dir_all(&web_dist);
    }
    println!("{}", rerun_if_changed_directive(&web_dist));
}
