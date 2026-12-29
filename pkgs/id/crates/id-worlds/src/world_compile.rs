//! On-the-fly compilation of Roc world programs.
//!
//! An admin sends `.roc` files (`id world compile`); the server lays them out
//! in a private job directory beside a copy of the world platform, runs the
//! configured `roc` binary under limits, validates the result with the same
//! import-free policy as an upload, and installs it through the normal
//! journaled path. Diagnostics are returned to the caller.
//!
//! Compilation is **admin-only**: it runs a compiler on attacker-chosen
//! text, and the defense is limits (CPU, memory, file size, wall clock,
//! bounded output), not trust. The compiler itself is a trusted binary
//! configured by the operator (`--roc-bin`); packages are not fetched (the
//! world platform declares none), and the cache lives inside the job
//! directory so concurrent jobs cannot interfere.

use std::path::{Component, Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;

use anyhow::{Context, Result, bail, ensure};

/// Most files one compile request may carry (including `main.roc`).
pub const MAX_COMPILE_FILES: usize = 8;
/// Largest single file, in bytes.
pub const MAX_COMPILE_FILE_BYTES: usize = 128 * 1024;
/// Largest total request, in bytes.
pub const MAX_COMPILE_TOTAL_BYTES: usize = 256 * 1024;
/// Wall-clock budget per compilation.
pub const COMPILE_TIMEOUT: Duration = Duration::from_secs(120);
/// Largest captured compiler stderr, in bytes. Only this tail is ever
/// used for diagnostics, so the reader retains nothing more; compiler
/// stdout is not captured at all (it goes to /dev/null).
const MAX_CAPTURE_BYTES: usize = 64 * 1024;
/// Initial linear memory for Wasm apps: 129 pages, inside the sandbox's 16 MiB.
/// Roc's default (1024 pages) would trap when the module instantiates.
const WASM_MEMORY_BYTES: usize = 129 * 65536;

fn require_execution() -> Result<()> {
    #[cfg(feature = "sandbox-exec")]
    {
        Ok(())
    }
    #[cfg(not(feature = "sandbox-exec"))]
    {
        bail!("world execution is unavailable in this build; enable `sandbox-exec`")
    }
}

/// The files to compile, in order; the first must be `main.roc`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CompileSpec {
    /// `(file name, UTF-8 content)` pairs.
    pub files: Vec<(String, String)>,
    /// Seed for the compiled program's `init`.
    pub seed: u64,
    /// Compile a native worker (`x64musl`) instead of Wasm.
    pub native: bool,
}

/// How the server compiles: the platform tree and the compiler binary.
#[derive(Clone, Debug)]
pub struct Compiler {
    /// Directory containing `platform.roc` and `targets/`.
    pub platform_dir: PathBuf,
    /// The `roc` binary to run.
    pub roc_bin: String,
    modules: Vec<String>,
    /// The shared compiled-world cache (design #5965 §2, P1 in #6235),
    /// when the operator configured one. Without it, compiles always
    /// run the compiler, exactly as before the cache existed.
    cache: Option<std::sync::Arc<crate::world_cache::WorldCache>>,
}

/// The author key compiles are attributed to while every compile is
/// an admin compile (design #5965 §5.1: "admin compiles are metered
/// and logged"). Per-author keys arrive with the P3 gating matrix;
/// until then the house is the only author, entries are stored at
/// `author` scope under this key, and cross-author reuse can only
/// ever be exercised by the determinism-gated paths the cache unit
/// tests cover.
pub const ADMIN_CACHE_AUTHOR: &str = "server-admin";

/// True when `dir` holds a built world platform: `platform.roc` and the
/// compiled `targets/wasm32/host.wasm`.
#[must_use]
pub fn is_platform_dir(dir: &std::path::Path) -> bool {
    dir.join("platform.roc").is_file() && dir.join("targets/wasm32/host.wasm").is_file()
}

impl Compiler {
    /// # Errors
    ///
    /// Fails when the platform directory does not look like one.
    pub fn new(platform_dir: PathBuf, roc_bin: String) -> Result<Self> {
        require_execution()?;
        ensure!(
            is_platform_dir(&platform_dir),
            "{} is not a world platform directory (need platform.roc and targets/wasm32/host.wasm)",
            platform_dir.display()
        );
        let modules = platform_modules(&platform_dir)?;
        Ok(Self {
            platform_dir,
            roc_bin,
            modules,
            cache: None,
        })
    }

    /// Attach the shared compiled-world cache: compiles through this
    /// compiler consult it before running `roc` and store their
    /// artifacts in it afterwards (see [`compile_with_cache`]).
    #[must_use]
    pub fn with_cache(mut self, cache: std::sync::Arc<crate::world_cache::WorldCache>) -> Self {
        self.cache = Some(cache);
        self
    }

    /// The attached shared compiled-world cache, if any.
    #[must_use]
    pub fn cache(&self) -> Option<&std::sync::Arc<crate::world_cache::WorldCache>> {
        self.cache.as_ref()
    }
}

/// Where a compiler program runs from. A name with no slash is looked up on this
/// process's `PATH`, as a shell would. The compiler runs with a cleared environment,
/// so exec alone would search only the default path. A name that is not found is
/// kept as it is, and the spawn reports it.
fn resolve_program(program: &str) -> PathBuf {
    if program.contains('/') {
        return PathBuf::from(program);
    }
    std::env::split_paths(&std::env::var_os("PATH").unwrap_or_default())
        .map(|dir| dir.join(program))
        .find(|candidate| candidate.is_file())
        .unwrap_or_else(|| PathBuf::from(program))
}

/// The platform's modules, by name: every `.roc` file but `platform.roc`.
fn platform_modules(platform_dir: &Path) -> Result<Vec<String>> {
    let mut modules = Vec::new();
    for entry in std::fs::read_dir(platform_dir).context("read platform directory")? {
        let path = entry?.path();
        if path.extension().is_some_and(|ext| ext == "roc")
            && let Some(stem) = path
                .file_stem()
                .and_then(|stem| stem.to_str())
                .filter(|stem| *stem != "platform")
        {
            modules.push(stem.to_owned());
        }
    }
    modules.sort();
    Ok(modules)
}

/// Refuse source that imports a platform module the world does not grant.
/// Imports the platform does not provide are left to the compiler.
///
/// `granted` must be the effective list (granted and within the server and
/// world ceilings, with `*` expanded), not the raw grants.
///
/// # Errors
///
/// Names the file and the module of the first refused import.
pub fn check_imports(spec: &CompileSpec, modules: &[String], granted: &[String]) -> Result<()> {
    for (name, content) in &spec.files {
        for line in content.lines() {
            // Token-based recognition: any run of whitespace (spaces, tabs)
            // between the import keyword and the path is the same import to
            // Roc (roc fmt normalizes it), so a literal single-space prefix
            // would let ungranted imports through (#2095).
            let mut tokens = line.trim_start().split_whitespace();
            if tokens.next() != Some("import") {
                continue;
            }
            let Some(path_token) = tokens.next() else {
                continue;
            };
            let path = path_token
                .split(|c: char| matches!(c, '[' | '{' | '('))
                .next()
                .unwrap_or_default();
            for segment in path.split('.') {
                let is_platform_module = modules.iter().any(|module| module == segment);
                let is_granted = granted.iter().any(|grant| grant == "*" || grant == segment);
                ensure!(
                    !is_platform_module || is_granted,
                    "{name} imports {segment}, which this world does not allow (grant it with `id world caps --grant {segment}`; a capability ceiling may also exclude it)"
                );
            }
        }
    }
    Ok(())
}

/// Validate names, sizes and the `main.roc` requirement.
///
/// # Errors
///
/// Anything outside the bounds.
pub fn validate_spec(spec: &CompileSpec) -> Result<()> {
    ensure!(
        !spec.files.is_empty() && spec.files.len() <= MAX_COMPILE_FILES,
        "a compile request carries 1 to {MAX_COMPILE_FILES} files"
    );
    ensure!(
        spec.files
            .first()
            .is_some_and(|(name, _)| name == "main.roc"),
        "the first file must be main.roc"
    );
    let mut total = 0usize;
    let mut seen = std::collections::HashSet::new();
    for (name, content) in &spec.files {
        ensure!(
            seen.insert(name.as_str()),
            "file name {name:?} appears more than once in the compile request"
        );
        ensure!(
            !name.is_empty()
                && name.len() <= 64
                && name
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_'))
                && !name.starts_with('.'),
            "file name {name:?} is not a safe relative name"
        );
        ensure!(
            content.len() <= MAX_COMPILE_FILE_BYTES,
            "{name} exceeds {MAX_COMPILE_FILE_BYTES} bytes"
        );
        std::str::from_utf8(content.as_bytes()).context("files must be UTF-8")?;
        total = total.saturating_add(content.len());
    }
    ensure!(
        total <= MAX_COMPILE_TOTAL_BYTES,
        "the request exceeds {MAX_COMPILE_TOTAL_BYTES} bytes"
    );
    Ok(())
}

/// The target a spec compiles for, refusing a native compile the
/// platform cannot serve. Shared by the plain and cached paths so
/// both derive the same cache-key component.
fn target_of(spec: &CompileSpec, compiler: &Compiler) -> Result<&'static str> {
    if spec.native {
        ensure!(
            compiler
                .platform_dir
                .join("targets/x64musl/libhost.a")
                .is_file(),
            "this platform has no native targets (run examples/roc-world/build-native.sh)"
        );
        Ok("x64musl")
    } else {
        Ok("wasm32")
    }
}

/// The compiler arguments a build records in its provenance, minus
/// the per-job `--output` path: exactly the list [`compile_uncached`]
/// derives from its real argument vector, rebuilt here so a cache hit
/// reports the same provenance a fresh compile would.
fn stable_arguments(target: &str) -> Vec<String> {
    let mut arguments = vec![
        "build".to_owned(),
        "main.roc".to_owned(),
        format!("--target={target}"),
        "--debug".to_owned(),
    ];
    if target == "wasm32" {
        arguments.push(format!("--wasm-memory={WASM_MEMORY_BYTES}"));
    }
    arguments
}

/// Per-function compile scope (design #5964 §1.1 to §1.3, §2.2 steps 1–5).
///
/// A user function is a per-function core-Wasm module compiled against a
/// function platform the world declares — the narrowing of the
/// whole-world [`compile`] pipeline to function scope. The request carries
/// the capability set the world author granted *this function*, so an
/// import outside the granted set is a compile/install rejection here,
/// never a runtime surprise (§1.1).
///
/// Identity is the binding name (§1.2) with the module hash, the compile
/// provenance triple, and the interface hash over the canonical interface
/// descriptor ([`FunctionInterface`]). The §1.3 activation verdict is the
/// pure [`check_activation`]: a candidate whose interface differs from the
/// binding's expectation is refused and the published version keeps
/// running. The persistent compile cache (§2.2 step 6) is
/// [`compile_function_cached`], keyed by the provenance triple, target and
/// interface hash. Version assignment and publish/swap bookkeeping are
/// placement concerns and live in [`crate::world_functions`]; per-function
/// instances arrive with the later slices.

/// The world-declared function platform a user function compiles against
/// (design #5964 §2.2 step 2): a platform tree in the same shape the world
/// pipeline requires — `platform.roc` plus a built `wasm32` host — so a
/// function module produced here instantiates under the same sandbox
/// posture as a world build.
#[derive(Clone, Debug)]
pub struct FunctionPlatform {
    dir: PathBuf,
    modules: Vec<String>,
}

impl FunctionPlatform {
    /// # Errors
    ///
    /// Fails when `dir` is not a function platform directory.
    pub fn new(dir: PathBuf) -> Result<Self> {
        ensure!(
            dir.join("platform.roc").is_file() && dir.join("targets/wasm32/host.wasm").is_file(),
            "{} is not a function platform directory (need platform.roc and targets/wasm32/host.wasm)",
            dir.display()
        );
        let modules = platform_modules(&dir)?;
        Ok(Self { dir, modules })
    }

    /// The platform's modules, by name: every `.roc` file but `platform.roc`.
    #[must_use]
    pub fn modules(&self) -> &[String] {
        &self.modules
    }
}

/// A per-function compile request: one function, its sources, and the
/// capability set the world author granted this function (design #5964
/// §1.1). Functions are Wasm modules on the tracked compiler (§2.1);
/// native workers stay whole-world, so there is no `native` flag.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FunctionSpec {
    /// Binding name in the per-user function mapping (#5967).
    pub function: String,
    /// `(file name, UTF-8 content)` pairs; the first must be `main.roc`.
    pub files: Vec<(String, String)>,
    /// Seed for the compiled function's `init`.
    pub seed: u64,
    /// Platform capabilities the world author granted this function.
    pub granted: Vec<String>,
    /// The call signature and state schema the function declares.
    pub shape: FunctionShape,
}

impl FunctionSpec {
    /// The canonical interface descriptor this request declares (design
    /// #5964 §1.2): its binding name, shape, and granted capability set.
    #[must_use]
    pub fn interface(&self) -> FunctionInterface {
        FunctionInterface::new(
            self.function.clone(),
            self.shape.clone(),
            self.granted.clone(),
        )
    }
}

/// The call signature and state schema a function declares (design #5964
/// §1.2): the shapes of its call input and output in the platform's
/// canonical encoding, and the identifier of its state-blob schema. Each is
/// an identifier the world's function platform defines; this layer compares
/// them byte for byte and never interprets them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FunctionShape {
    /// Shape identifier of the call input.
    pub input: String,
    /// Shape identifier of the call output.
    pub output: String,
    /// Identifier of the state-blob schema the host snapshots and restores.
    pub state_schema: String,
}

/// Longest shape or state-schema identifier, in bytes.
pub const MAX_FUNCTION_SHAPE_BYTES: usize = 256;

/// A shape identifier is 1 to [`MAX_FUNCTION_SHAPE_BYTES`] bytes with no
/// control characters, so it reads back the way it was declared.
fn validate_function_shape(function: &str, shape: &FunctionShape) -> Result<()> {
    for (part, value) in [
        ("input shape", shape.input.as_str()),
        ("output shape", shape.output.as_str()),
        ("state schema", shape.state_schema.as_str()),
    ] {
        ensure!(
            !value.is_empty()
                && value.len() <= MAX_FUNCTION_SHAPE_BYTES
                && !value.chars().any(char::is_control),
            "function {function:?}: {part} {value:?} is not a valid identifier (1 to {MAX_FUNCTION_SHAPE_BYTES} bytes, no control characters)"
        );
    }
    Ok(())
}

/// Domain tag that opens a canonical interface descriptor. A change to the
/// encoding is a new tag, never a silent re-meaning of recorded hashes.
pub const FUNCTION_INTERFACE_DOMAIN: &[u8] = b"id-function-interface-v1\0";

/// The canonical interface descriptor of a user function (design #5964
/// §1.2): its binding name, its signature (call input and output shapes),
/// its state-blob schema identifier, and the capability set the world
/// author granted it. The grant is part of the descriptor (§5 point 3), so
/// widening or narrowing it is a visible interface change, never a silent
/// privilege drift.
///
/// # Canonical form
///
/// [`FunctionInterface::canonical_bytes`] is the one byte form, and the
/// interface hash is BLAKE3 over it, as lowercase hex like the crate's
/// other digests:
///
/// 1. the domain tag [`FUNCTION_INTERFACE_DOMAIN`]
///    (`id-function-interface-v1` and a NUL byte);
/// 2. the binding name, the input shape, the output shape and the
///    state-schema identifier, in that order, each as its byte length
///    (`u64`, little-endian) followed by its UTF-8 bytes;
/// 3. the number of granted capabilities (`u64`, little-endian), then each
///    capability in ascending byte order, each as its byte length (`u64`,
///    little-endian) followed by its UTF-8 bytes.
///
/// The granted set is sorted and deduplicated when the descriptor is built,
/// so the order in which grants were listed, and any repeats, never reach
/// the bytes. Every field is length-prefixed, so two different descriptors
/// never share a byte form. The grant is the effective list (with `*`
/// expanded), the same list the import check uses.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FunctionInterface {
    function: String,
    shape: FunctionShape,
    granted: Vec<String>,
}

impl FunctionInterface {
    /// Build the descriptor, sorting and deduplicating the granted set.
    #[must_use]
    pub fn new(function: String, shape: FunctionShape, mut granted: Vec<String>) -> Self {
        granted.sort_unstable();
        granted.dedup();
        Self {
            function,
            shape,
            granted,
        }
    }

    /// The binding name.
    #[must_use]
    pub fn function(&self) -> &str {
        &self.function
    }

    /// The call signature and state schema.
    #[must_use]
    pub const fn shape(&self) -> &FunctionShape {
        &self.shape
    }

    /// The granted capability set, sorted and deduplicated.
    #[must_use]
    pub fn granted(&self) -> &[String] {
        &self.granted
    }

    /// The canonical byte form described on [`FunctionInterface`].
    #[must_use]
    pub fn canonical_bytes(&self) -> Vec<u8> {
        fn push_field(bytes: &mut Vec<u8>, field: &str) {
            bytes.extend_from_slice(&(field.len() as u64).to_le_bytes());
            bytes.extend_from_slice(field.as_bytes());
        }
        let mut bytes = FUNCTION_INTERFACE_DOMAIN.to_vec();
        for field in [
            self.function.as_str(),
            self.shape.input.as_str(),
            self.shape.output.as_str(),
            self.shape.state_schema.as_str(),
        ] {
            push_field(&mut bytes, field);
        }
        bytes.extend_from_slice(&(self.granted.len() as u64).to_le_bytes());
        for capability in &self.granted {
            push_field(&mut bytes, capability);
        }
        bytes
    }

    /// The interface hash (§1.2): BLAKE3 over [`Self::canonical_bytes`].
    #[must_use]
    pub fn interface_hash(&self) -> String {
        blake3::hash(&self.canonical_bytes()).to_hex().to_string()
    }
}

/// A function name is a binding name: one safe component, never a path.
fn validate_function_name(function: &str) -> Result<()> {
    ensure!(
        !function.is_empty()
            && function.len() <= 64
            && function
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_'))
            && !function.starts_with('.'),
        "function name {function:?} is not a safe binding name"
    );
    Ok(())
}

/// What a successful per-function compile produces: the validated Wasm
/// module with the §2.2 step-4 identity — module hash plus the compile
/// provenance triple (source, platform, compiler digests) — keyed under
/// the binding name, and the step-5 interface hash over its descriptor.
#[derive(Clone, Debug)]
pub struct FunctionArtifact {
    /// Binding name from the request.
    pub function: String,
    /// The validated Wasm module.
    pub module: Vec<u8>,
    /// Compiler diagnostics.
    pub diagnostics: String,
    /// Provenance triple plus target and arguments.
    pub provenance: crate::world::ModuleProvenance,
    /// BLAKE3 of the module bytes: the artifact's content address.
    pub module_hash: String,
    /// The canonical interface descriptor the function was compiled under.
    pub interface: FunctionInterface,
    /// [`FunctionInterface::interface_hash`] of `interface`.
    pub interface_hash: String,
}

/// What a binding expects of the function version it activates (design
/// #5964 §1.3): the binding name and the interface hash of record. A world
/// that wants a new interface publishes a new expectation first (a
/// versioned mapping change, #5967); only then can a candidate carrying the
/// new hash activate.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct FunctionBinding {
    /// Binding name in the per-user function mapping (#5967).
    pub function: String,
    /// The interface hash a candidate must carry to activate.
    pub interface_hash: String,
}

impl FunctionBinding {
    /// The expectation that admits exactly `interface`.
    #[must_use]
    pub fn expecting(interface: &FunctionInterface) -> Self {
        Self {
            function: interface.function.clone(),
            interface_hash: interface.interface_hash(),
        }
    }
}

/// Why a candidate function version was refused activation (design #5964
/// §1.3). Every refusal means the same to the caller: the candidate is
/// discarded and the previously published version keeps running, with
/// nothing about the live world changed. Each variant carries what the
/// publisher needs to see exactly what diverged.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error, serde::Serialize, serde::Deserialize)]
pub enum ActivationRefusal {
    /// The candidate was compiled for another binding name.
    #[error(
        "candidate function {candidate:?} cannot activate on binding {expected:?}; the published version keeps running"
    )]
    WrongFunction {
        /// The binding's name.
        expected: String,
        /// The candidate's name.
        candidate: String,
    },
    /// The candidate's recorded interface hash is not the hash of its own
    /// descriptor, so its interface cannot be trusted.
    #[error(
        "function {function:?}: candidate records interface hash {recorded} but its descriptor hashes to {computed}; activation refused, the published version keeps running"
    )]
    InconsistentInterface {
        /// The binding name.
        function: String,
        /// The hash the artifact records.
        recorded: String,
        /// The hash of the artifact's descriptor.
        computed: String,
    },
    /// The candidate's interface differs from the binding's expectation.
    #[error(
        "function {function:?}: candidate interface {candidate} does not match the expected interface {expected}; activation refused, the published version keeps running"
    )]
    InterfaceMismatch {
        /// The binding name.
        function: String,
        /// The interface hash the binding expects.
        expected: String,
        /// The candidate's interface hash.
        candidate: String,
    },
}

/// The §1.3 activation verdict for a candidate function version: `Ok` when
/// it may activate on `binding`, otherwise the reason it may not. A pure
/// decision with no coercion, adapter, or partial activation; the caller
/// that holds publish/swap state discards a refused candidate and keeps the
/// published version running.
///
/// The candidate's interface hash is recomputed from its descriptor, so an
/// artifact whose recorded hash and descriptor disagree is refused rather
/// than trusted.
///
/// # Errors
///
/// [`ActivationRefusal`]: another binding name, a recorded hash that does
/// not match the descriptor, or an interface hash other than the binding
/// expects.
pub fn check_activation(
    binding: &FunctionBinding,
    candidate: &FunctionArtifact,
) -> Result<(), ActivationRefusal> {
    if candidate.function != binding.function {
        return Err(ActivationRefusal::WrongFunction {
            expected: binding.function.clone(),
            candidate: candidate.function.clone(),
        });
    }
    let computed = candidate.interface.interface_hash();
    if candidate.interface_hash != computed {
        return Err(ActivationRefusal::InconsistentInterface {
            function: binding.function.clone(),
            recorded: candidate.interface_hash.clone(),
            computed,
        });
    }
    if computed != binding.interface_hash {
        return Err(ActivationRefusal::InterfaceMismatch {
            function: binding.function.clone(),
            expected: binding.interface_hash.clone(),
            candidate: computed,
        });
    }
    Ok(())
}

/// Compile one function against the world's declared function platform and
/// return its module with identity. Runs the §2.2 pipeline at function
/// scope: intake limits, compile, import check against the function's
/// granted set, identity, and the interface hash over the descriptor the
/// spec declares (step 5; the check against the binding is
/// [`check_activation`], run where the binding is known). The shape
/// identifiers and the import check run before the compiler ever spawns, so
/// an ungranted capability is an install-time rejection with the running
/// version untouched. This path always runs the compiler and touches no
/// cache; [`compile_function_cached`] is the same pipeline behind the
/// persistent compile cache (§2.2 step 6), and it compiles through this
/// function on a miss. Function cache keys are domain-separated from world
/// keys, so a function compile can neither warm nor poison world builds.
///
/// `granted` must be the effective list for this function (granted and
/// within the server and world ceilings, with `*` expanded), not the raw
/// grants — same contract as [`check_imports`].
///
/// # Errors
///
/// A bad binding name, a shape identifier outside its bounds, anything
/// outside the intake bounds, an import the function was not granted, a
/// compiler failure (with its diagnostics), or output the sandbox refuses.
/// Every error names the function.
pub async fn compile_function(
    spec: &FunctionSpec,
    platform: &FunctionPlatform,
    roc_bin: &str,
    timeout: Duration,
) -> Result<FunctionArtifact> {
    require_execution()?;
    validate_function_name(&spec.function)?;
    validate_function_shape(&spec.function, &spec.shape)?;
    let inner = CompileSpec {
        files: spec.files.clone(),
        seed: spec.seed,
        native: false,
    };
    let compiler = Compiler {
        platform_dir: platform.dir.clone(),
        roc_bin: roc_bin.to_owned(),
        modules: platform.modules.clone(),
        cache: None,
    };
    let (module, diagnostics, provenance) =
        compile_uncached(&inner, &compiler, &spec.granted, timeout)
            .await
            .with_context(|| format!("compile function {:?}", spec.function))?;
    let module_hash = crate::world_cache::artifact_hash(&module);
    let interface = spec.interface();
    let interface_hash = interface.interface_hash();
    Ok(FunctionArtifact {
        function: spec.function.clone(),
        module,
        diagnostics,
        provenance,
        module_hash,
        interface,
        interface_hash,
    })
}

/// The persistent-cache key of a per-function compile (design #5964 §2.2
/// step 6): the provenance inputs a fresh compile records — the function
/// platform's tree hash, the source closure hash, the (empty) DLL closure
/// hash and the compiler digest — the `wasm32` target every function
/// compiles for (§2.1), and the interface hash of the descriptor `spec`
/// declares. The interface hash makes it a function key, domain-separated
/// from every world key (see [`crate::world_cache::cache_key`]).
///
/// # Errors
///
/// The compiler cannot be resolved or read, or the platform tree or the
/// sources cannot be digested.
fn function_cache_key_input(
    spec: &FunctionSpec,
    platform: &FunctionPlatform,
    roc_bin: &str,
) -> Result<crate::world_cache::CacheKeyInput> {
    let roc_bin = std::fs::canonicalize(resolve_program(roc_bin))
        .context("resolve Roc compiler executable")?;
    Ok(crate::world_cache::CacheKeyInput {
        platform_tree_hash: digest_platform_tree(&platform.dir)?,
        source_closure_hash: digest_sources(&spec.files)?,
        dll_closure_hash: crate::world_cache::dll_closure_hash(&[]),
        compiler_blake3: digest_file(&roc_bin)?,
        target: "wasm32".to_owned(),
        interface_hash: Some(spec.interface().interface_hash()),
    })
}

/// Compile one function through the persistent, content-addressed compile
/// cache (design #5964 §2.2 step 6): the cache entry is keyed by the
/// provenance triple, the target and the interface descriptor: the
/// function platform's tree hash, the source closure hash, the (empty) DLL
/// closure hash, the compiler digest, `wasm32`, and the interface hash of
/// the descriptor `spec` declares. A verified hit returns the artifact
/// without spawning the compiler, with the same provenance a fresh compile
/// records and the interface and interface hash recomputed from `spec`. A
/// miss compiles through [`compile_function`] and stores the module at
/// `scope` under `author`. A stored entry whose digest check fails is never
/// served: [`crate::world_cache::WorldCache::lookup`] re-verifies the bytes
/// against the entry's content hash, evicts a mismatch and reports a miss,
/// so the function is recompiled. The seed is not part of the key, so a
/// hit serves every seed.
///
/// Intake runs before the cache is consulted, exactly as before a compile:
/// the binding name, the shape identifiers, the request bounds and the
/// import check against the granted set. A cached module therefore never
/// bypasses intake, and a hit's bytes pass the same output policy as a
/// fresh module before they are returned. Metering is logged only, on the
/// `world_compile_cache` tracing target (compiler cost 0 on a hit).
///
/// # Errors
///
/// The same failures as [`compile_function`], plus a compiler that cannot
/// be resolved or read to key the lookup, or a cached artifact the output
/// policy refuses. A cache that cannot store its entry never fails a
/// compile that succeeded. Every error names the function.
pub async fn compile_function_cached(
    spec: &FunctionSpec,
    platform: &FunctionPlatform,
    roc_bin: &str,
    timeout: Duration,
    cache: &crate::world_cache::WorldCache,
    author: &str,
    scope: crate::world_cache::CacheScope,
) -> Result<FunctionArtifact> {
    require_execution()?;
    validate_function_name(&spec.function)?;
    validate_function_shape(&spec.function, &spec.shape)?;
    let named = || format!("compile function {:?}", spec.function);
    let inner = CompileSpec {
        files: spec.files.clone(),
        seed: spec.seed,
        native: false,
    };
    validate_spec(&inner).with_context(named)?;
    // The grant is part of the interface hash, hence of the key: a module
    // cached under another grant (wider or narrower) sits under another key
    // and is never looked up here. The import check still runs first, so
    // these sources are admitted under this grant before any cached bytes
    // can be returned.
    check_imports(&inner, &platform.modules, &spec.granted).with_context(named)?;
    let input = function_cache_key_input(spec, platform, roc_bin).with_context(named)?;
    if let crate::world_cache::Lookup::Hit { artifact, entry } = cache.lookup(&input, author)? {
        tracing::info!(
            target: "world_compile_cache",
            outcome = "hit",
            key = %entry.key,
            function = %spec.function,
            author,
            compiler_cost_ms = 0_u64,
            "function compile cache hit; compiler not invoked"
        );
        validate_artifact(&artifact, false).with_context(named)?;
        let target = input.target;
        let provenance =
            crate::world::ModuleProvenance::SourceBuild(crate::world::SourceBuildProvenance {
                schema_version: 1,
                compiler_blake3: input.compiler_blake3,
                compiler_version: entry.compiler_version,
                platform_blake3: input.platform_tree_hash,
                source_blake3: input.source_closure_hash,
                arguments: stable_arguments(&target),
                target,
            });
        let interface = spec.interface();
        let interface_hash = interface.interface_hash();
        return Ok(FunctionArtifact {
            function: spec.function.clone(),
            module_hash: crate::world_cache::artifact_hash(&artifact),
            module: artifact,
            diagnostics: format!("served from the shared compile cache (key {})", entry.key),
            provenance,
            interface,
            interface_hash,
        });
    }
    let started = std::time::Instant::now();
    let artifact = compile_function(spec, platform, roc_bin, timeout).await?;
    let compiler_cost_ms = u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX);
    store_function_artifact(cache, &input, author, scope, &artifact, compiler_cost_ms);
    Ok(artifact)
}

/// Store a freshly compiled function module after a cache miss, under the
/// key it was looked up by. Mirrors the whole-world path: the entry is
/// stored only when the provenance of record agrees with the key
/// components (otherwise it could never be looked up), and a failed store
/// is logged, never a compile failure.
fn store_function_artifact(
    cache: &crate::world_cache::WorldCache,
    input: &crate::world_cache::CacheKeyInput,
    author: &str,
    scope: crate::world_cache::CacheScope,
    artifact: &FunctionArtifact,
    compiler_cost_ms: u64,
) {
    let crate::world::ModuleProvenance::SourceBuild(build) = &artifact.provenance else {
        return;
    };
    let function = artifact.function.as_str();
    if build.platform_blake3 != input.platform_tree_hash
        || build.compiler_blake3 != input.compiler_blake3
        || build.source_blake3 != input.source_closure_hash
        || build.target != input.target
        || input.interface_hash.as_deref() != Some(artifact.interface_hash.as_str())
    {
        tracing::warn!(
            target: "world_compile_cache",
            outcome = "miss",
            function,
            author,
            compiler_cost_ms,
            "function compile cache store skipped: key components diverged from provenance"
        );
        return;
    }
    match cache.store(
        input,
        author,
        scope,
        &artifact.module,
        &build.compiler_version,
    ) {
        Ok(outcome) => {
            tracing::info!(
                target: "world_compile_cache",
                outcome = "miss",
                store = ?outcome,
                function,
                author,
                compiler_cost_ms,
                "function compile cache miss; artifact stored"
            );
        }
        Err(error) => {
            tracing::warn!(
                target: "world_compile_cache",
                outcome = "miss",
                function,
                author,
                compiler_cost_ms,
                "function compile cache store failed: {error:#}"
            );
        }
    }
}

/// Compile `spec` and return the validated Wasm module plus compiler
/// diagnostics. `granted` is the effective list: the platform modules the
/// source may import, bounded by the server and world ceilings.
///
/// # Errors
///
/// Anything outside the bounds, an import the world does not grant, a compiler
/// failure (with its diagnostics), or output the sandbox refuses.
pub async fn compile(
    spec: &CompileSpec,
    compiler: &Compiler,
    granted: &[String],
    timeout: Duration,
) -> Result<(Vec<u8>, String, crate::world::ModuleProvenance)> {
    require_execution()?;
    compile_uncached(spec, compiler, granted, timeout).await
}

/// Compile `spec` through the shared compiled-world cache attached
/// to `compiler` (design #5965 §2, P1 in #6235): a visible, verified
/// hit is served without invoking the compiler; a miss compiles and
/// stores the artifact at `scope` under `author`. With no cache
/// attached this is exactly [`compile`]. The seed is not part of the
/// key (§2.1), so a hit serves every seed. Metering is logged only:
/// the measured compiler cost of a miss (0 on a hit) goes to the
/// `world_compile_cache` tracing target, per §7 P1.
///
/// # Errors
///
/// The same failures as [`compile`]; a cache that cannot store its
/// entry never fails a compile that succeeded.
pub async fn compile_with_cache(
    spec: &CompileSpec,
    compiler: &Compiler,
    granted: &[String],
    timeout: Duration,
    author: &str,
    scope: crate::world_cache::CacheScope,
) -> Result<(Vec<u8>, String, crate::world::ModuleProvenance)> {
    require_execution()?;
    use crate::world_cache::{CacheKeyInput, Lookup};
    let Some(cache) = compiler.cache() else {
        return compile_uncached(spec, compiler, granted, timeout).await;
    };
    validate_spec(spec)?;
    check_imports(spec, &compiler.modules, granted)?;
    let target = target_of(spec, compiler)?;
    let roc_bin = std::fs::canonicalize(resolve_program(&compiler.roc_bin))
        .context("resolve Roc compiler executable")?;
    let input = CacheKeyInput {
        platform_tree_hash: digest_platform_tree(&compiler.platform_dir)?,
        source_closure_hash: digest_sources(&spec.files)?,
        dll_closure_hash: crate::world_cache::dll_closure_hash(&[]),
        compiler_blake3: digest_file(&roc_bin)?,
        target: target.to_owned(),
        interface_hash: None,
    };
    if let Lookup::Hit { artifact, entry } = cache.lookup(&input, author)? {
        tracing::info!(
            target: "world_compile_cache",
            outcome = "hit",
            key = %entry.key,
            author,
            compiler_cost_ms = 0_u64,
            "compiled-world cache hit; compiler not invoked"
        );
        validate_artifact(&artifact, spec.native)?;
        let provenance =
            crate::world::ModuleProvenance::SourceBuild(crate::world::SourceBuildProvenance {
                schema_version: 1,
                compiler_blake3: input.compiler_blake3.clone(),
                compiler_version: entry.compiler_version.clone(),
                platform_blake3: input.platform_tree_hash.clone(),
                source_blake3: input.source_closure_hash.clone(),
                target: target.to_owned(),
                arguments: stable_arguments(target),
            });
        return Ok((
            artifact,
            format!(
                "served from the shared compiled-world cache (key {})",
                entry.key
            ),
            provenance,
        ));
    }
    let started = std::time::Instant::now();
    let (wasm, diagnostics, provenance) =
        compile_uncached(spec, compiler, granted, timeout).await?;
    let compiler_cost_ms = u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX);
    // Store under the provenance's own components: they are the
    // digests of record, and if the pre-computed platform digest ever
    // diverged from the staged-tree digest the entry would simply
    // never be looked up — so only store when they agree.
    if let crate::world::ModuleProvenance::SourceBuild(build) = &provenance {
        if build.platform_blake3 == input.platform_tree_hash
            && build.compiler_blake3 == input.compiler_blake3
            && build.source_blake3 == input.source_closure_hash
            && build.target == input.target
        {
            match cache.store(&input, author, scope, &wasm, &build.compiler_version) {
                Ok(outcome) => {
                    tracing::info!(
                        target: "world_compile_cache",
                        outcome = "miss",
                        store = ?outcome,
                        author,
                        compiler_cost_ms,
                        "compiled-world cache miss; artifact stored"
                    );
                }
                Err(error) => {
                    tracing::warn!(
                        target: "world_compile_cache",
                        outcome = "miss",
                        author,
                        compiler_cost_ms,
                        "compiled-world cache store failed: {error:#}"
                    );
                }
            }
        } else {
            tracing::warn!(
                target: "world_compile_cache",
                outcome = "miss",
                author,
                compiler_cost_ms,
                "compiled-world cache store skipped: key components diverged from provenance"
            );
        }
    }
    Ok((wasm, diagnostics, provenance))
}

/// The determinism proof harness (design §2.2): compile `spec` twice
/// through the uncached path — each run stages its platform and
/// sources in a fresh job directory — and record a determinism proof
/// for the (compiler, platform) pair when the two artifacts are
/// byte-identical. Returns whether a proof is on record afterwards.
/// Without a cache attached there is nothing to record into and this
/// returns `false`.
///
/// # Errors
///
/// Propagates either compile's failure.
pub async fn verify_determinism(
    spec: &CompileSpec,
    compiler: &Compiler,
    granted: &[String],
    timeout: Duration,
) -> Result<bool> {
    require_execution()?;
    let Some(cache) = compiler.cache() else {
        return Ok(false);
    };
    let (first, _, first_provenance) = compile_uncached(spec, compiler, granted, timeout).await?;
    let (second, _, _) = compile_uncached(spec, compiler, granted, timeout).await?;
    let crate::world::ModuleProvenance::SourceBuild(build) = &first_provenance else {
        return Ok(false);
    };
    cache.record_determinism_proof(
        &build.compiler_blake3,
        &build.platform_blake3,
        &crate::world_cache::artifact_hash(&first),
        &crate::world_cache::artifact_hash(&second),
    )
}

/// The output policy a fresh compile applies, applied identically to
/// a cache hit before its bytes are served: size bound, the native
/// shape check, and (for Wasm) the sandbox's import-free validation.
fn validate_artifact(wasm: &[u8], native: bool) -> Result<()> {
    use crate::world_session::MAX_WORLD_MODULE_BYTES;
    ensure!(
        wasm.len() <= MAX_WORLD_MODULE_BYTES,
        "compiled module exceeds {MAX_WORLD_MODULE_BYTES} bytes"
    );
    if native {
        ensure!(
            crate::world_native::is_native_module(wasm),
            "the compiler did not produce a native executable"
        );
        return Ok(());
    }
    #[cfg(feature = "sandbox-exec")]
    crate::sandbox::Sandbox::compile(
        wasm,
        crate::sandbox::SandboxLimits {
            module_bytes: MAX_WORLD_MODULE_BYTES,
            ..crate::sandbox::SandboxLimits::default()
        },
    )
    .context("the compiled module is not a valid world module")?;
    Ok(())
}

/// Compile `spec` by actually running the compiler, and return the
/// validated Wasm module plus compiler diagnostics. `granted` is the
/// effective list: the platform modules the source may import, bounded
/// by the server and world ceilings.
///
/// # Errors
///
/// Anything outside the bounds, an import the world does not grant, a compiler
/// failure (with its diagnostics), or output the sandbox refuses.
async fn compile_uncached(
    spec: &CompileSpec,
    compiler: &Compiler,
    granted: &[String],
    timeout: Duration,
) -> Result<(Vec<u8>, String, crate::world::ModuleProvenance)> {
    use crate::world_session::MAX_WORLD_MODULE_BYTES;

    // Opt-in timing for the ignored real-Roc benchmark; no production probes.
    #[cfg(test)]
    let timings = std::env::var_os("ID_WORLD_COMPILE_TIMINGS").is_some();
    #[cfg(test)]
    let stage_started = std::time::Instant::now();
    validate_spec(spec)?;
    check_imports(spec, &compiler.modules, granted)?;
    let target = target_of(spec, compiler)?;
    let source_blake3 = digest_sources(&spec.files)?;
    let job = tempfile::tempdir().context("create compile job directory")?;
    copy_platform(&compiler.platform_dir, job.path())?;
    let platform_blake3 = digest_tree(&job.path().join("platform"))?;
    for (name, content) in &spec.files {
        let path = job.path().join(sanitize_file_name(name)?);
        tokio::fs::write(&path, content)
            .await
            .with_context(|| format!("write {name}"))?;
    }
    // The app's own platform reference is rewritten to the staged copy.
    let main_path = job.path().join("main.roc");
    let main = tokio::fs::read_to_string(&main_path)
        .await
        .context("read main.roc")?;
    let rewritten = rewrite_platform_path(&main)?;
    tokio::fs::write(&main_path, rewritten).await?;

    let output_path = job.path().join("out");
    let roc_bin = std::fs::canonicalize(resolve_program(&compiler.roc_bin))
        .context("resolve Roc compiler executable")?;
    let compiler_blake3 = digest_file(&roc_bin)?;
    let job_dir = job.path().to_owned();
    let output = PathBuf::from(&output_path);
    // The compiler is a whole LLVM process; run it on a blocking thread and
    // poll for the deadline so a hung run cannot block the runtime.
    #[cfg(test)]
    let staged = std::time::Instant::now();
    let run = tokio::task::spawn_blocking(move || {
        #[cfg(test)]
        let probe_started = std::time::Instant::now();
        // The compiler's self-reported version (#1069), probed here on
        // the blocking thread under its own deadline: a hung compiler
        // or wrapper can neither stall a Tokio worker nor outlive the
        // probe bound, and a failed probe records an empty string
        // rather than failing a compile whose artifact identity is
        // already pinned by `compiler_blake3`.
        let compiler_version = probe_compiler_version(&roc_bin, VERSION_PROBE_TIMEOUT);
        #[cfg(test)]
        let build_started = std::time::Instant::now();
        let mut command = std::process::Command::new(&roc_bin);
        let mut args = vec![
            "build".to_owned(),
            "main.roc".to_owned(),
            format!("--target={target}"),
            "--debug".to_owned(),
            format!("--output={}", output.display()),
        ];
        if target == "wasm32" {
            args.push(format!("--wasm-memory={WASM_MEMORY_BYTES}"));
        }
        let stable_arguments: Vec<String> = args
            .iter()
            .filter(|argument| !argument.starts_with("--output="))
            .cloned()
            .collect();
        command
            .current_dir(&job_dir)
            .args(&args)
            .env_clear()
            .env("HOME", &job_dir)
            .env("XDG_CACHE_HOME", job_dir.join("cache"))
            // A warm native Roc cache can change even the .text bytes.
            // Make the fresh-job cache contract explicit for Roc itself.
            .env("ROC_CACHE_DIR", job_dir.join("cache/roc"))
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::piped());
        #[cfg(unix)]
        {
            use std::os::unix::process::CommandExt;
            // Safety: `pre_exec` runs the hook between fork and exec; the
            // hook only calls `setrlimit`, which is async-signal-safe.
            #[allow(unsafe_code)]
            unsafe {
                command.pre_exec(apply_rlimits);
            }
        }
        let mut child = command.spawn().context("spawn the Roc compiler")?;
        let mut stderr = child.stderr.take().context("compiler stderr")?;
        // Drain stderr on a thread while polling the deadline below. The
        // reader keeps only the last MAX_CAPTURE_BYTES: a spewing compiler
        // can neither OOM this process nor block on a full pipe, and the
        // diagnostics tail is the only part ever consumed.
        let stderr_reader =
            std::thread::spawn(move || read_capture_tail(&mut stderr, MAX_CAPTURE_BYTES));
        let deadline = std::time::Instant::now() + timeout;
        let status = loop {
            if let Some(status) = child.try_wait().context("wait for the compiler")? {
                break status;
            }
            if std::time::Instant::now() >= deadline {
                let _ = child.kill();
                let _ = child.wait();
                bail!("compilation timed out after {}s", timeout.as_secs());
            }
            std::thread::sleep(Duration::from_millis(25));
        };
        let captured_err = stderr_reader.join().unwrap_or_default();
        #[cfg(test)]
        if timings {
            eprintln!(
                "world compile process: stage_us={} blocking_wait_us={} probe_us={} build_us={}",
                staged.duration_since(stage_started).as_micros(),
                probe_started.duration_since(staged).as_micros(),
                build_started.duration_since(probe_started).as_micros(),
                build_started.elapsed().as_micros(),
            );
        }
        Ok((status, captured_err, stable_arguments, compiler_version))
    });
    let (status, captured_err, arguments, compiler_version) = run
        .await
        .context("compile task")?
        .map_err(|error| error.context("compilation failed"))?;
    if !status.success() {
        bail!(
            "the Roc compiler failed: {}",
            tail(&captured_err, MAX_CAPTURE_BYTES)
        );
    }
    #[cfg(test)]
    let output_started = std::time::Instant::now();
    let provenance =
        crate::world::ModuleProvenance::SourceBuild(crate::world::SourceBuildProvenance {
            schema_version: 1,
            compiler_blake3,
            compiler_version,
            platform_blake3,
            source_blake3,
            target: target.to_owned(),
            arguments,
        });

    let wasm = tokio::fs::read(&output_path)
        .await
        .context("read compiled module")?;
    ensure!(
        wasm.len() <= MAX_WORLD_MODULE_BYTES,
        "compiled module exceeds {MAX_WORLD_MODULE_BYTES} bytes"
    );
    if spec.native {
        // The install loads the worker under its sandbox, which is where a
        // bad executable is refused.
        ensure!(
            crate::world_native::is_native_module(&wasm),
            "the compiler did not produce a native executable"
        );
        return Ok((wasm, tail(&captured_err, MAX_CAPTURE_BYTES), provenance));
    }
    // Same policy as an upload: import-free and allowlisted.
    #[cfg(feature = "sandbox-exec")]
    crate::sandbox::Sandbox::compile(
        &wasm,
        crate::sandbox::SandboxLimits {
            module_bytes: MAX_WORLD_MODULE_BYTES,
            ..crate::sandbox::SandboxLimits::default()
        },
    )
    .context("the compiled module is not a valid world module")?;
    #[cfg(test)]
    if timings {
        eprintln!(
            "world compile wasm output: read_validate_us={}",
            output_started.elapsed().as_micros(),
        );
    }
    Ok((wasm, tail(&captured_err, MAX_CAPTURE_BYTES), provenance))
}

/// Wall-clock bound for the compiler version probe (#1069). The probe
/// is informational provenance only, so it gets a small slice of the
/// compilation budget; a compiler that cannot state its version within
/// the bound is recorded as an empty version.
const VERSION_PROBE_TIMEOUT: Duration = Duration::from_secs(5);

/// Ask the compiler for its self-reported version, bounded in time and
/// captured output. Runs on a blocking thread (called from the compile
/// job's `spawn_blocking` closure): the child is polled against
/// `timeout` and killed past it, and its stdout is drained nonblocking
/// into a tail-bounded buffer, so neither a hanging compiler nor a
/// grandchild inheriting the stdout pipe can block the probe — there
/// is no reader thread to join and no EOF to wait for. Any failure —
/// spawn, non-zero exit, timeout — yields an empty string; the caller
/// pins artifact identity by digest regardless.
fn probe_compiler_version(roc_bin: &Path, timeout: Duration) -> String {
    probe_compiler_version_outcome(roc_bin, timeout).into_version()
}

/// Which way a version probe ended (#8173). [`probe_compiler_version`]
/// collapses every failure to an empty string ON PURPOSE — the probe
/// is informational provenance and a compile must not fail over it —
/// but that collapse also made the load flake in
/// `version_probe_records_the_reported_version` undiagnosable: the
/// failing assertion could not say whether the fake compiler failed
/// to spawn, was killed at the deadline, or exited non-zero. The
/// detailed outcome keeps the branches apart for tests and
/// diagnostics; the compile path still records only the string.
#[derive(Debug, PartialEq, Eq)]
enum VersionProbeOutcome {
    /// The compiler exited successfully; its trimmed reported version.
    Reported(String),
    /// The compiler process could not be spawned (or its stdout pipe
    /// was unavailable): under load this is the resource-starvation
    /// branch (fork/exec pressure), not a compiler answer.
    SpawnFailed,
    /// The compiler was still running at the probe deadline and was
    /// killed: under load this is the scheduling-starvation branch.
    TimedOut,
    /// The compiler ran and exited non-zero (its exit code, when the
    /// platform reports one). Deterministic for a given compiler —
    /// never a load flake.
    ExitedNonZero(Option<i32>),
    /// Polling the child failed; the probe cannot say more.
    WaitFailed,
}

impl VersionProbeOutcome {
    /// The provenance string the compile path records: the reported
    /// version, or empty for every failure branch (settled design —
    /// artifact identity is pinned by `compiler_blake3`).
    fn into_version(self) -> String {
        match self {
            VersionProbeOutcome::Reported(version) => version,
            _ => String::new(),
        }
    }
}

fn probe_compiler_version_outcome(roc_bin: &Path, timeout: Duration) -> VersionProbeOutcome {
    use std::io::Read as _;
    let mut child = match std::process::Command::new(roc_bin)
        .arg("version")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
    {
        Ok(child) => child,
        Err(_) => return VersionProbeOutcome::SpawnFailed,
    };
    let mut stdout = match child.stdout.take() {
        Some(stdout) => stdout,
        None => {
            let _ = child.kill();
            let _ = child.wait();
            return VersionProbeOutcome::SpawnFailed;
        }
    };
    set_nonblocking(&stdout);
    // Drain whatever the child has written so far into the tail buffer.
    // A nonblocking read reports `WouldBlock` when the pipe is empty for
    // now and `Ok(0)` at EOF; both end the drain.
    fn drain(stdout: &mut std::process::ChildStdout, retained: &mut Vec<u8>) {
        let mut chunk = [0_u8; 8 * 1024];
        loop {
            match stdout.read(&mut chunk) {
                Ok(0) => break,
                Ok(read) => {
                    retained.extend_from_slice(&chunk[..read]);
                    if retained.len() > MAX_CAPTURE_BYTES {
                        retained.drain(..retained.len() - MAX_CAPTURE_BYTES);
                    }
                }
                Err(error) if error.kind() == std::io::ErrorKind::Interrupted => {}
                Err(_) => break,
            }
        }
    }
    let mut retained = Vec::new();
    let deadline = std::time::Instant::now() + timeout;
    enum ProbeEnd {
        Exited(std::process::ExitStatus),
        TimedOut,
        WaitFailed,
    }
    let end = loop {
        drain(&mut stdout, &mut retained);
        match child.try_wait() {
            Ok(Some(status)) => break ProbeEnd::Exited(status),
            Ok(None) => {
                if std::time::Instant::now() >= deadline {
                    let _ = child.kill();
                    let _ = child.wait();
                    break ProbeEnd::TimedOut;
                }
                std::thread::sleep(Duration::from_millis(10));
            }
            Err(_) => break ProbeEnd::WaitFailed,
        }
    };
    drain(&mut stdout, &mut retained);
    match end {
        ProbeEnd::Exited(status) if status.success() => {
            VersionProbeOutcome::Reported(String::from_utf8_lossy(&retained).trim().to_owned())
        }
        ProbeEnd::Exited(status) => VersionProbeOutcome::ExitedNonZero(status.code()),
        ProbeEnd::TimedOut => VersionProbeOutcome::TimedOut,
        ProbeEnd::WaitFailed => VersionProbeOutcome::WaitFailed,
    }
}

/// Put a pipe fd into nonblocking mode for the version probe's drain
/// loop. On failure the probe still works: reads simply block until
/// the child writes or exits, and the deadline poll keeps the bound
/// (a blocked read can delay one drain, never the kill decision past
/// the child's own output activity).
#[cfg(unix)]
fn set_nonblocking(stdout: &std::process::ChildStdout) {
    use std::os::fd::AsRawFd as _;
    // Safety: `fcntl` on a live fd owned by `stdout`; only the
    // file-status flags are read and OR-ed, never replaced.
    #[allow(unsafe_code)]
    unsafe {
        let flags = libc::fcntl(stdout.as_raw_fd(), libc::F_GETFL);
        if flags >= 0 {
            libc::fcntl(stdout.as_raw_fd(), libc::F_SETFL, flags | libc::O_NONBLOCK);
        }
    }
}

/// No nonblocking control on non-Unix targets; the probe's deadline
/// poll still bounds the wait between drains.
#[cfg(not(unix))]
fn set_nonblocking(_stdout: &std::process::ChildStdout) {}

fn digest_file(path: &Path) -> Result<String> {
    let mut file = std::fs::File::open(path).with_context(|| format!("open {}", path.display()))?;
    let mut hasher = blake3::Hasher::new();
    hasher.update(b"roc-compiler-binary-v1\0");
    let mut buffer = [0_u8; 64 * 1024];
    loop {
        use std::io::Read as _;
        let read = file.read(&mut buffer)?;
        if read == 0 {
            break;
        }
        hasher.update(&buffer[..read]);
    }
    Ok(hasher.finalize().to_hex().to_string())
}

fn digest_tree(root: &Path) -> Result<String> {
    digest_tree_filtered(root, &|_| true)
}

/// The platform tree hash the cache key uses (design §2.1): the
/// digest of the platform exactly as [`copy_platform`] stages it —
/// the top-level `.roc` modules plus the `targets/` tree — computed
/// on the configured platform directory without staging a copy.
/// Equals `digest_tree` of the staged copy (a test pins this), so a
/// cached entry's key always names the same tree a fresh compile's
/// provenance records.
fn digest_platform_tree(platform_dir: &Path) -> Result<String> {
    digest_tree_filtered(platform_dir, &|name| {
        name == "targets" || Path::new(name).extension().is_some_and(|ext| ext == "roc")
    })
}

fn digest_tree_filtered(root: &Path, top_filter: &dyn Fn(&str) -> bool) -> Result<String> {
    fn visit(
        root: &Path,
        dir: &Path,
        hasher: &mut blake3::Hasher,
        top_filter: &dyn Fn(&str) -> bool,
    ) -> Result<()> {
        let mut entries = std::fs::read_dir(dir)
            .with_context(|| format!("read {}", dir.display()))?
            .collect::<std::io::Result<Vec<_>>>()?;
        entries.sort_by_key(std::fs::DirEntry::file_name);
        for entry in entries {
            if dir == root && !top_filter(&entry.file_name().to_string_lossy()) {
                continue;
            }
            ensure!(
                !entry.file_type()?.is_symlink(),
                "no symlinks in the platform"
            );
            let path = entry.path();
            if path.is_dir() {
                let relative = path.strip_prefix(root)?;
                let name = relative.to_string_lossy();
                let name_bytes = name.as_bytes();
                let name_len = u64::try_from(name_bytes.len()).context("platform path length")?;
                hasher.update(b"D");
                hasher.update(&name_len.to_le_bytes());
                hasher.update(name_bytes);
                visit(root, &path, hasher, top_filter)?;
                continue;
            }
            let relative = path.strip_prefix(root)?;
            let name = relative.to_string_lossy();
            let name_bytes = name.as_bytes();
            let name_len = u64::try_from(name_bytes.len()).context("platform path length")?;
            hasher.update(b"F");
            hasher.update(&name_len.to_le_bytes());
            hasher.update(name_bytes);
            let mut file = std::fs::File::open(&path)?;
            let file_len = file.metadata()?.len();
            hasher.update(&file_len.to_le_bytes());
            let mut buffer = [0_u8; 64 * 1024];
            loop {
                use std::io::Read as _;
                let read = file.read(&mut buffer)?;
                if read == 0 {
                    break;
                }
                hasher.update(&buffer[..read]);
            }
        }
        Ok(())
    }

    let mut hasher = blake3::Hasher::new();
    visit(root, root, &mut hasher, top_filter)?;
    Ok(hasher.finalize().to_hex().to_string())
}

fn digest_sources(files: &[(String, String)]) -> Result<String> {
    let mut sorted: Vec<_> = files.iter().collect();
    sorted.sort_by(|left, right| left.0.cmp(&right.0));
    let mut hasher = blake3::Hasher::new();
    hasher.update(b"roc-source-files-v1\0");
    for (name, content) in sorted {
        let name = name.as_bytes();
        let content = content.as_bytes();
        let name_len = u64::try_from(name.len()).context("source filename length")?;
        let content_len = u64::try_from(content.len()).context("source file length")?;
        hasher.update(&name_len.to_le_bytes());
        hasher.update(name);
        hasher.update(&content_len.to_le_bytes());
        hasher.update(content);
    }
    Ok(hasher.finalize().to_hex().to_string())
}

/// Copy the platform pieces a compilation needs (its `.roc` modules, including
/// `platform.roc`, and the prebuilt `targets/`), bounded and symlink-free.
fn copy_platform(from: &Path, job: &Path) -> Result<()> {
    let staged = job.join("platform");
    std::fs::create_dir_all(&staged).context("create staged platform directory")?;
    for entry in std::fs::read_dir(from).context("read platform directory")? {
        let entry = entry?;
        let path = entry.path();
        ensure!(
            !entry.file_type()?.is_symlink(),
            "no symlinks in the platform"
        );
        if path.extension().is_some_and(|ext| ext == "roc") && path.is_file() {
            std::fs::copy(&path, staged.join(entry.file_name()))
                .with_context(|| format!("copy {}", path.display()))?;
        }
    }
    copy_dir(&from.join("targets"), &staged.join("targets"), 0)?;
    Ok(())
}

fn copy_dir(from: &Path, to: &Path, depth: usize) -> Result<()> {
    ensure!(depth <= 4, "platform targets tree is unexpectedly deep");
    std::fs::create_dir_all(to).with_context(|| format!("create {}", to.display()))?;
    for entry in std::fs::read_dir(from).with_context(|| format!("read {}", from.display()))? {
        let entry = entry?;
        let path = entry.path();
        ensure!(
            !entry.file_type()?.is_symlink(),
            "no symlinks in the platform"
        );
        if path.is_dir() {
            copy_dir(&path, &to.join(entry.file_name()), depth + 1)?;
        } else {
            std::fs::copy(&path, to.join(entry.file_name()))
                .with_context(|| format!("copy {}", path.display()))?;
        }
    }
    Ok(())
}

/// Point the app at the staged platform: the first `pf: platform "..."` gets
/// `platform/platform.roc`.
fn rewrite_platform_path(main: &str) -> Result<String> {
    let needle = "pf: platform \"";
    let start = main
        .find(needle)
        .context("main.roc must declare its platform with `pf: platform \"...\"`")?;
    let after = start + needle.len();
    let end = main[after..]
        .find('"')
        .context("the platform path is unterminated")?;
    Ok(format!(
        "{}platform/platform.roc{}",
        &main[..after],
        &main[after + end..]
    ))
}

fn sanitize_file_name(name: &str) -> Result<String> {
    // The name must be exactly one normal path component: no parent
    // references, no separators, no root. (Splitting on '.' cannot
    // detect ".." — its parts are maximal non-dot runs and never
    // contain a dot.)
    let mut components = Path::new(name).components();
    ensure!(
        matches!(components.next(), Some(Component::Normal(_))) && components.next().is_none(),
        "file name {name:?} must stay inside the job directory"
    );
    Ok(name.to_owned())
}

/// Read `reader` to EOF, retaining only the last `cap` bytes.
///
/// Draining never stops at the cap: the writer (a compiler child on a
/// pipe) must never block on a full pipe, and the retained memory stays
/// bounded at `cap` bytes plus one read chunk no matter how much the
/// writer emits. Interrupted reads are retried (as `read_to_end` does);
/// any other read error ends the capture with what was retained.
fn read_capture_tail(reader: &mut impl std::io::Read, cap: usize) -> Vec<u8> {
    let mut retained = Vec::new();
    let mut chunk = [0_u8; 8 * 1024];
    loop {
        match reader.read(&mut chunk) {
            Ok(0) => break,
            Ok(read) => {
                retained.extend_from_slice(&chunk[..read]);
                if retained.len() > cap {
                    retained.drain(..retained.len() - cap);
                }
            }
            Err(error) if error.kind() == std::io::ErrorKind::Interrupted => {}
            Err(_) => break,
        }
    }
    retained
}

fn tail(bytes: &[u8], max: usize) -> String {
    let bytes = if bytes.len() > max {
        &bytes[bytes.len() - max..]
    } else {
        bytes
    };
    String::from_utf8_lossy(bytes).into_owned()
}

/// CPU, memory, file-size and process limits for the compiler child.
#[cfg(unix)]
/// Safety: runs between fork and exec; only async-signal-safe calls
/// (`setrlimit`) are made.
fn apply_rlimits() -> std::io::Result<()> {
    let cap = |resource: libc::c_int, limit: libc::rlim_t| {
        let limits = libc::rlimit {
            rlim_cur: limit,
            rlim_max: limit,
        };
        // Safety: between fork and exec; `setrlimit` is async-signal-safe.
        #[allow(unsafe_code)]
        // Linux declares the first argument unsigned while BSD-derived
        // targets such as macOS declare it as c_int; let the platform ABI
        // choose the destination type at this FFI boundary.
        if unsafe { libc::setrlimit(resource as _, &raw const limits) } != 0 {
            return Err(std::io::Error::last_os_error());
        }
        Ok(())
    };
    // No process limit: RLIMIT_NPROC counts the user's whole process table
    // (threads included), so a low soft limit would starve the compiler's
    // worker threads for reasons unrelated to this job.
    cap(libc::RLIMIT_CPU as libc::c_int, 120)?;
    cap(libc::RLIMIT_AS as libc::c_int, 8 * 1024 * 1024 * 1024)?;
    cap(libc::RLIMIT_FSIZE as libc::c_int, 256 * 1024 * 1024)?;
    Ok(())
}

/// Locate the Roc compiler binary for world builds: `$ID_ROC_BIN`, then the
/// pinned nightly the platform's ABI bindings were generated with, then a
/// `roc` on `PATH` that answers `roc version`.
///
/// The exact nightly matters: a different one produces a different module
/// layout (found the hard way). `id world doctor` and the compile path agree
/// on the toolchain by both going through this function.
/// The pinned-home compiler candidate for the exactly non-empty `HOME`, or
/// nothing. Pure, so the probe matrix is unit-testable without touching the
/// process environment.
fn roc_home_candidates(home: Option<String>) -> Vec<String> {
    match home {
        Some(home) if !home.is_empty() => {
            let tag = include_str!("../../../nix/roc-version").trim();
            let suffix = tag.strip_prefix("nightly-").unwrap_or(tag);
            vec![format!(
                "{home}/.local/share/plaza-tools/roc/{tag}/roc_nightly-linux_x86_64-{suffix}/roc"
            )]
        }
        _ => Vec::new(),
    }
}

pub fn locate_roc() -> Result<String> {
    require_execution()?;
    if let Ok(path) = std::env::var("ID_ROC_BIN") {
        return Ok(path);
    }
    // Home-resolution contract (issues #5762 / #5763): the pinned-roc
    // probe runs only under a non-empty HOME. With HOME unset/empty the
    // probe is skipped and the PATH lookup below decides.
    for path in roc_home_candidates(std::env::var("HOME").ok()) {
        if Path::new(&path).is_file() {
            return Ok(path);
        }
    }
    let output = std::process::Command::new("roc").arg("version").output();
    match output {
        Ok(output) if output.status.success() => Ok("roc".to_owned()),
        _ => bail!("no roc binary"),
    }
}

#[cfg(all(test, feature = "sandbox-exec"))]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;

    #[test]
    fn compiler_discovery_uses_shared_roc_version() {
        // Oracle: pkgs/id/nix/roc-version is the shared compiler tag;
        // Nix uses its suffix (without `nightly-`) for the binary directory.
        let tag = include_str!("../../../nix/roc-version").trim();
        let suffix = tag.strip_prefix("nightly-").unwrap_or(tag);
        assert_eq!(
            roc_home_candidates(Some("/home/someone".to_owned())),
            vec![format!(
                "/home/someone/.local/share/plaza-tools/roc/{tag}/roc_nightly-linux_x86_64-{suffix}/roc"
            )]
        );
    }

    #[test]
    fn roc_home_candidates_follow_the_home_contract() {
        // Oracle: the home-resolution contract (issues #5762 / #5763) -
        // unset and empty HOME both yield no probe candidate (never a
        // root-anchored "" or a hardcoded user), and a set HOME yields
        // exactly itself, so the pinned-roc path is unchanged.
        assert_eq!(roc_home_candidates(None), [] as [String; 0]);
        assert_eq!(roc_home_candidates(Some(String::new())), [] as [String; 0]);
        let tag = include_str!("../../../nix/roc-version").trim();
        let suffix = tag.strip_prefix("nightly-").unwrap_or(tag);
        assert_eq!(
            roc_home_candidates(Some("/home/someone".to_owned())),
            vec![format!(
                "/home/someone/.local/share/plaza-tools/roc/{tag}/roc_nightly-linux_x86_64-{suffix}/roc"
            )]
        );
    }

    fn spec(files: Vec<(&str, &str)>) -> CompileSpec {
        CompileSpec {
            files: files
                .into_iter()
                .map(|(name, content)| (name.to_owned(), content.to_owned()))
                .collect(),
            seed: 1,
            native: false,
        }
    }

    #[test]
    fn platform_tree_digest_matches_the_staged_copy_digest() {
        // Oracle: design #5965 §2.1 — the cache key's platform tree
        // hash must name the same tree a compile's provenance records
        // (the digest of the staged platform copy), even when the
        // configured platform directory carries files the staging
        // step does not copy.
        let platform = tempfile::tempdir().unwrap();
        std::fs::write(platform.path().join("platform.roc"), "platform \"x\"\n").unwrap();
        std::fs::write(platform.path().join("Screen.roc"), "Screen := [].{}\n").unwrap();
        std::fs::write(platform.path().join("README.md"), "not staged\n").unwrap();
        std::fs::write(platform.path().join("notes.txt"), "not staged\n").unwrap();
        let targets = platform.path().join("targets/wasm32");
        std::fs::create_dir_all(&targets).unwrap();
        std::fs::write(targets.join("host.wasm"), b"host-bytes").unwrap();

        let job = tempfile::tempdir().unwrap();
        copy_platform(platform.path(), job.path()).unwrap();
        assert_eq!(
            digest_platform_tree(platform.path()).unwrap(),
            digest_tree(&job.path().join("platform")).unwrap(),
            "pre-computed platform digest must equal the staged digest"
        );
        // And a staged-content change moves the digest.
        std::fs::write(platform.path().join("Screen.roc"), "Screen := [].{ }\n").unwrap();
        let job2 = tempfile::tempdir().unwrap();
        copy_platform(platform.path(), job2.path()).unwrap();
        assert_ne!(
            digest_platform_tree(platform.path()).unwrap(),
            digest_tree(&job.path().join("platform")).unwrap(),
        );
    }

    #[tokio::test]
    async fn a_second_identical_compile_is_served_from_the_cache() {
        // Oracle: issue #6235 acceptance — a second compile of
        // identical inputs (same author) is served from cache with no
        // compiler invocation, installs byte-identical bytes, and the
        // seed (not a key component, design §2.1) does not matter.
        let Ok(roc_bin) = which_roc() else {
            eprintln!("skipping: no roc binary on PATH");
            return;
        };
        let Some(platform_dir) = default_platform_dir() else {
            eprintln!("skipping: no roc-world platform with targets/wasm32/host.wasm");
            return;
        };
        let cache_dir = tempfile::tempdir().unwrap();
        let cache = std::sync::Arc::new(
            crate::world_cache::WorldCache::open(
                cache_dir.path().join("cache"),
                crate::world_cache::DEFAULT_LRU_BYTES,
            )
            .unwrap(),
        );
        let compiler = Compiler::new(platform_dir, roc_bin)
            .unwrap()
            .with_cache(cache.clone());
        let counter = std::fs::read_to_string(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../examples/roc-counter/main.roc"
        ))
        .unwrap();
        let granted = ["Screen".to_owned(), "RocText".to_owned()];
        let first_spec = CompileSpec {
            files: vec![("main.roc".to_owned(), counter.clone())],
            seed: 42,
            native: false,
        };
        let (first_wasm, _, _) = compile_with_cache(
            &first_spec,
            &compiler,
            &granted,
            COMPILE_TIMEOUT,
            ADMIN_CACHE_AUTHOR,
            crate::world_cache::CacheScope::Author,
        )
        .await
        .unwrap();
        assert_eq!(cache.stats().misses, 1);
        assert_eq!(cache.stats().stores, 1);

        // Same inputs, different seed: a hit, byte-identical, and the
        // diagnostics say the compiler never ran.
        let mut second_spec = first_spec.clone();
        second_spec.seed = 7;
        let (second_wasm, diagnostics, _) = compile_with_cache(
            &second_spec,
            &compiler,
            &granted,
            COMPILE_TIMEOUT,
            ADMIN_CACHE_AUTHOR,
            crate::world_cache::CacheScope::Author,
        )
        .await
        .unwrap();
        assert_eq!(first_wasm, second_wasm);
        assert!(
            diagnostics.contains("served from the shared compiled-world cache"),
            "hit diagnostics must name the cache: {diagnostics}"
        );
        assert_eq!(cache.stats().hits, 1);

        // Changed source: a miss again (invalidation by key, §2.1).
        let changed_spec = CompileSpec {
            files: vec![("main.roc".to_owned(), format!("{counter}\n"))],
            seed: 42,
            native: false,
        };
        let _ = compile_with_cache(
            &changed_spec,
            &compiler,
            &granted,
            COMPILE_TIMEOUT,
            ADMIN_CACHE_AUTHOR,
            crate::world_cache::CacheScope::Author,
        )
        .await
        .unwrap();
        assert_eq!(cache.stats().misses, 2);
    }

    /// A reader that generates `total` bytes of a deterministic pattern
    /// without storing them, counting how many bytes were consumed so a
    /// test can prove the capture drained it to EOF.
    struct Spew {
        produced: usize,
        total: usize,
    }

    impl std::io::Read for Spew {
        fn read(&mut self, buffer: &mut [u8]) -> std::io::Result<usize> {
            let count = buffer.len().min(self.total - self.produced);
            for slot in &mut buffer[..count] {
                *slot = (self.produced % 251) as u8;
                self.produced += 1;
            }
            Ok(count)
        }
    }

    #[test]
    fn capture_tail_stays_bounded_when_the_compiler_spews() {
        // >>64 KiB of stderr (the triage probe used a 200 MiB spew through
        // a real child pipe): the retained capture must stay at the cap,
        // hold exactly the LAST cap bytes, and the reader must have
        // drained the stream to EOF so the child never blocks.
        let total = 4 * 1024 * 1024;
        let mut spew = Spew { produced: 0, total };
        let captured = read_capture_tail(&mut spew, MAX_CAPTURE_BYTES);
        assert_eq!(spew.produced, total, "the stream must be drained to EOF");
        assert_eq!(captured.len(), MAX_CAPTURE_BYTES);
        let expected: Vec<u8> = ((total - MAX_CAPTURE_BYTES)..total)
            .map(|position| (position % 251) as u8)
            .collect();
        assert_eq!(captured, expected, "the retained bytes are the tail");
        // And the diagnostics path renders exactly that tail (lossy UTF-8,
        // so compare against the lossy rendering, not a byte length).
        assert_eq!(
            tail(&captured, MAX_CAPTURE_BYTES),
            String::from_utf8_lossy(&expected).into_owned()
        );
    }

    #[cfg(unix)]
    fn fake_compiler(script: &str) -> Option<(tempfile::TempDir, PathBuf)> {
        use std::os::unix::fs::PermissionsExt as _;

        let is_executable = |path: &Path| {
            std::fs::metadata(path).is_ok_and(|metadata| {
                metadata.is_file() && metadata.permissions().mode() & 0o111 != 0
            })
        };
        let interpreter = std::env::var_os("ID_TEST_FAKE_SH")
            .map(PathBuf::from)
            .filter(|path| is_executable(path))
            .or_else(|| {
                let path = PathBuf::from("/bin/sh");
                is_executable(&path).then_some(path)
            });
        let Some(interpreter) = interpreter else {
            eprintln!(
                "skipping fake compiler probe test: neither ID_TEST_FAKE_SH nor /bin/sh is executable"
            );
            return None;
        };

        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("fake-roc");
        let script = format!("#!{}\n{script}", interpreter.display());
        std::fs::write(&path, script).expect("write fake compiler");
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755))
            .expect("chmod fake compiler");
        Some((dir, path))
    }

    #[cfg(unix)]
    #[test]
    fn version_probe_records_the_reported_version() {
        let Some((_dir, bin)) = fake_compiler("echo 'roc version 9.9-test'\n") else {
            return;
        };
        // #8173: this test flaked once in the Nix check phase under
        // load average ~18 — the probe recorded "" for a healthy fake
        // compiler and the failed assertion could not say which
        // failure branch fired, because the wrapper collapses them
        // all to "". Probe through the branch-distinguishing outcome
        // and retry ONLY the transient branches (spawn failure and
        // deadline kill — both are scheduling/resource starvation of
        // the shell-script fake, not compiler answers). A non-zero
        // exit is deterministic and fails at once, naming the branch;
        // if every attempt starves, the panic names the last branch
        // seen, so a recurrence is diagnosable instead of a bare "".
        let mut last_transient = None;
        for attempt in 1..=5_u32 {
            match probe_compiler_version_outcome(&bin, Duration::from_secs(5)) {
                VersionProbeOutcome::Reported(version) => {
                    assert_eq!(version, "roc version 9.9-test", "attempt {attempt}");
                    return;
                }
                outcome
                    if matches!(
                        outcome,
                        VersionProbeOutcome::SpawnFailed | VersionProbeOutcome::TimedOut
                    ) =>
                {
                    last_transient = Some(outcome);
                    std::thread::sleep(Duration::from_millis(100 * u64::from(attempt)));
                }
                outcome => panic!(
                    "fake compiler probe failed non-transiently on attempt {attempt}: {outcome:?}"
                ),
            }
        }
        panic!(
            "fake compiler probe starved on all 5 attempts; last transient outcome: {last_transient:?}"
        );
    }

    #[cfg(unix)]
    #[test]
    fn version_probe_bounds_a_hung_compiler() {
        // A compiler that hangs while reporting its version must be
        // killed at the probe bound and recorded as unavailable, not
        // block the compile forever (Codex P2 on PR #4263).
        let Some((_dir, bin)) = fake_compiler("sleep 30\n") else {
            return;
        };
        let started = std::time::Instant::now();
        let outcome = probe_compiler_version_outcome(&bin, Duration::from_millis(200));
        assert!(started.elapsed() < Duration::from_secs(5));
        // The branch must be the deadline kill specifically (#8173),
        // and the compile-path recording of it stays empty.
        assert_eq!(outcome, VersionProbeOutcome::TimedOut);
        assert_eq!(outcome.into_version(), "");
    }

    #[cfg(unix)]
    #[test]
    fn version_probe_failure_records_empty() {
        let Some((_dir, bin)) = fake_compiler("exit 3\n") else {
            return;
        };
        let outcome = probe_compiler_version_outcome(&bin, Duration::from_secs(5));
        // The branch must be the non-zero exit specifically (#8173),
        // and the compile-path recording of it stays empty.
        assert_eq!(outcome, VersionProbeOutcome::ExitedNonZero(Some(3)));
        assert_eq!(outcome.into_version(), "");
    }

    #[test]
    fn capture_tail_keeps_small_output_whole() {
        let mut small = std::io::Cursor::new(b"error: nope\n".to_vec());
        assert_eq!(
            read_capture_tail(&mut small, MAX_CAPTURE_BYTES),
            b"error: nope\n"
        );
        let mut empty = std::io::Cursor::new(Vec::new());
        assert_eq!(
            read_capture_tail(&mut empty, MAX_CAPTURE_BYTES),
            [] as [u8; 0]
        );
    }

    /// A reader whose first read fails with `Interrupted`, then yields
    /// its bytes: the capture must retry, not stop draining.
    struct InterruptedOnce {
        interrupted: bool,
        inner: std::io::Cursor<Vec<u8>>,
    }

    impl std::io::Read for InterruptedOnce {
        fn read(&mut self, buffer: &mut [u8]) -> std::io::Result<usize> {
            if !self.interrupted {
                self.interrupted = true;
                return Err(std::io::Error::from(std::io::ErrorKind::Interrupted));
            }
            self.inner.read(buffer)
        }
    }

    #[test]
    fn capture_tail_retries_interrupted_reads() {
        let mut reader = InterruptedOnce {
            interrupted: false,
            inner: std::io::Cursor::new(b"diagnostics after EINTR\n".to_vec()),
        };
        assert_eq!(
            read_capture_tail(&mut reader, MAX_CAPTURE_BYTES),
            b"diagnostics after EINTR\n"
        );
    }

    #[test]
    fn specs_are_bounded_and_need_main_first() {
        validate_spec(&spec(vec![("main.roc", "app [x] {}")])).unwrap();
        assert!(validate_spec(&spec(vec![("lib.roc", "x")])).is_err());
        assert!(validate_spec(&spec(vec![("main.roc", "x"), ("../evil.roc", "y")])).is_err());

        assert!(validate_spec(&spec(vec![("main.roc", "x"), (".hidden", "y")])).is_err());
        let too_big = spec(vec![("main.roc", &"x".repeat(MAX_COMPILE_FILE_BYTES + 1))]);
        assert!(validate_spec(&too_big).is_err());
        let mut many = vec![("main.roc", "x")];
        for i in 0..MAX_COMPILE_FILES {
            many.push((Box::leak(format!("f{i}.roc").into_boxed_str()), "y"));
        }
        assert!(validate_spec(&spec(many)).is_err());
    }

    #[test]
    fn sanitize_file_name_refuses_traversal() {
        for name in [
            "..",
            ".",
            "",
            "../evil.roc",
            "../../evil.roc",
            "a/../../evil.roc",
            "sub/Foo.roc",
            "/etc/passwd",
        ] {
            assert!(
                sanitize_file_name(name).is_err(),
                "sanitize_file_name({name:?}) must refuse"
            );
        }
        for name in ["main.roc", "Helper.roc", "a..b.roc", "foo-bar_baz.roc"] {
            assert_eq!(sanitize_file_name(name).unwrap(), name);
        }
    }

    #[test]
    fn duplicate_file_names_are_refused() {
        // A duplicated helper: staging writes both to the same job path, so
        // the first would be silently overwritten — and digest_sources would
        // still hash it into the recorded provenance.
        let duplicate = spec(vec![
            ("main.roc", "app"),
            ("Helper.roc", "first"),
            ("Helper.roc", "second"),
        ]);
        let error = validate_spec(&duplicate).unwrap_err().to_string();
        assert!(error.contains("Helper.roc"), "{error}");
        assert!(error.contains("more than once"), "{error}");

        // A duplicated main.roc: files[0] satisfies the main.roc rule, but
        // the main.roc read back from the job directory would be the second.
        let duplicate_main = spec(vec![
            ("main.roc", "app"),
            ("Helper.roc", "helper"),
            ("main.roc", "other"),
        ]);
        assert!(validate_spec(&duplicate_main).is_err());

        // Control: unique names still validate.
        let unique = spec(vec![("main.roc", "app"), ("Helper.roc", "helper")]);
        assert!(validate_spec(&unique).is_ok());
    }

    #[test]
    fn source_digest_is_independent_of_file_order_but_tracks_names_and_contents() {
        let first = vec![
            ("main.roc".to_owned(), "app [] {}".to_owned()),
            ("lib.roc".to_owned(), "value = 1".to_owned()),
        ];
        let reversed = vec![first[1].clone(), first[0].clone()];
        assert_eq!(
            digest_sources(&first).unwrap(),
            digest_sources(&reversed).unwrap()
        );

        let changed = vec![
            first[0].clone(),
            ("lib.roc".to_owned(), "value = 2".to_owned()),
        ];
        assert_ne!(
            digest_sources(&first).unwrap(),
            digest_sources(&changed).unwrap()
        );
    }

    #[test]
    fn platform_digest_is_stable_and_includes_relative_names() {
        let root = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(root.path().join("targets/wasm32")).unwrap();
        std::fs::write(root.path().join("platform.roc"), "platform").unwrap();
        std::fs::write(root.path().join("targets/wasm32/host.wasm"), b"host").unwrap();

        let before = digest_tree(root.path()).unwrap();
        assert_eq!(before, digest_tree(root.path()).unwrap());
        std::fs::create_dir(root.path().join("empty")).unwrap();
        assert_ne!(before, digest_tree(root.path()).unwrap());
        std::fs::write(root.path().join("targets/wasm32/host.wasm"), b"other").unwrap();
        assert_ne!(before, digest_tree(root.path()).unwrap());
    }

    #[test]
    fn the_platform_path_is_rewritten_to_the_staged_copy() {
        let main = "app [program] { pf: platform \"../roc-world/platform.roc\" }\n";
        assert_eq!(
            rewrite_platform_path(main).unwrap(),
            "app [program] { pf: platform \"platform/platform.roc\" }\n"
        );
        assert!(rewrite_platform_path("app [x] {}").is_err());
        assert!(rewrite_platform_path("pf: platform \"unterminated").is_err());
    }

    #[tokio::test]
    async fn the_capability_helper_issues_matching_requests() {
        let Ok(roc_bin) = which_roc() else {
            eprintln!("skipping: no roc binary on PATH");
            return;
        };
        let Some(platform_dir) = default_platform_dir() else {
            eprintln!(
                "skipping: no roc-world platform with targets/wasm32/host.wasm (run examples/roc-world/build-host.sh)"
            );
            return;
        };
        let compiler = Compiler::new(platform_dir, roc_bin).unwrap();
        let app = r#"app [program] { pf: platform "../roc-world/platform.roc" }

import pf.RocCap
import pf.RocJson

Model : { session : RocCap, request : Str }

program = { init, update, view, layout, records, wants, snapshot, restore }

init : U64 -> Model
init = |seed| {
	issued = RocCap.issue(RocCap.empty, "chat.say")
	document = RocCap.chat_request(issued.id, seed.to_str())
	first = RocCap.attach(issued.session, issued.id, document)
	second = RocCap.issue(first, "chat.history")
	history = RocCap.history_request(second.id, 5)
	session = RocCap.attach(second.session, second.id, history)
	encoded = match RocJson.encode(document) {
		Ok(text) => text
		Err(_) => ""
	}
	{ session: session, request: encoded }
}

update : Model, U64, Str -> Model
update = |model, _pid, _ev| model

view : Model -> Str
view = |model| model.request

layout : Model, U64, U64 -> Str
layout = |model, _width, _height| view(model)

records : Model -> Str
records = |_model| "{}"

wants : Model -> Str
wants = |model| {
	encoded = List.map(RocCap.requests(model.session), |document| match RocJson.encode(document) {
		Ok(text) => text
		Err(_) => ""
	})
	"{\"requests\":[${Str.join_with(encoded, ",")}]}"
}

snapshot : Model -> Str
snapshot = |model| model.request

restore : Str -> Model
restore = |text| { session: RocCap.empty, request: text }
"#;
        let (wasm, _diagnostics, _provenance) = compile(
            &CompileSpec {
                files: vec![("main.roc".to_owned(), app.to_owned())],
                seed: 7,
                native: false,
            },
            &compiler,
            &["RocCap".to_owned(), "RocJson".to_owned()],
            COMPILE_TIMEOUT,
        )
        .await
        .unwrap();
        let runner =
            crate::sandbox::Sandbox::compile(&wasm, crate::sandbox::SandboxLimits::default())
                .unwrap();
        let mut world = runner.instantiate(7).unwrap();
        let view = String::from_utf8(world.view().unwrap()).unwrap();
        let decoded: serde_json::Value = serde_json::from_str(&view).unwrap();
        assert_eq!(decoded["id"], "r0");
        assert_eq!(decoded["cap"], "chat.say");
        assert_eq!(decoded["args"]["text"], "7");
        let wants = crate::world::WorldProgram::wants(&mut world)
            .unwrap()
            .unwrap();
        let decoded_wants: serde_json::Value = serde_json::from_str(&wants).unwrap();
        assert_eq!(decoded_wants["requests"][0]["id"], "r0");
        assert_eq!(decoded_wants["requests"][0]["cap"], "chat.say");
        assert_eq!(decoded_wants["requests"][1]["id"], "r1");
        assert_eq!(decoded_wants["requests"][1]["cap"], "chat.history");
        assert_eq!(decoded_wants["requests"][1]["args"]["count"], 5);
    }

    #[tokio::test]
    async fn the_schedule_helpers_build_schedule_requests() {
        let Ok(roc_bin) = which_roc() else {
            eprintln!("skipping: no roc binary on PATH");
            return;
        };
        let Some(platform_dir) = default_platform_dir() else {
            eprintln!(
                "skipping: no roc-world platform with targets/wasm32/host.wasm (run examples/roc-world/build-host.sh)"
            );
            return;
        };
        let compiler = Compiler::new(platform_dir, roc_bin).unwrap();
        let app = r#"app [program] { pf: platform "../roc-world/platform.roc" }

import pf.RocCap
import pf.RocJson

Model : { documents : List(RocJson) }

program = { init, update, view, layout, records, wants, snapshot, restore }

init : U64 -> Model
init = |seed| {
	scheduled = RocCap.schedule_at_request("r0", "nap", seed * 1000)
	cancelled = RocCap.schedule_cancel_request("r1", "nap")
	{ documents: [scheduled, cancelled] }
}

update : Model, U64, Str -> Model
update = |model, _pid, _ev| model

view : Model -> Str
view = |_model| ""

layout : Model, U64, U64 -> Str
layout = |model, _width, _height| view(model)

records : Model -> Str
records = |_model| "{}"

wants : Model -> Str
wants = |model| {
	encoded = List.map(model.documents, |document| match RocJson.encode(document) {
		Ok(text) => text
		Err(_) => ""
	})
	"{\"requests\":[${Str.join_with(encoded, ",")}]}"
}

snapshot : Model -> Str
snapshot = |_model| ""

restore : Str -> Model
restore = |_text| { documents: [] }
"#;
        let (wasm, _diagnostics, _provenance) = compile(
            &CompileSpec {
                files: vec![("main.roc".to_owned(), app.to_owned())],
                seed: 7,
                native: false,
            },
            &compiler,
            &["RocCap".to_owned(), "RocJson".to_owned()],
            COMPILE_TIMEOUT,
        )
        .await
        .unwrap();
        let runner =
            crate::sandbox::Sandbox::compile(&wasm, crate::sandbox::SandboxLimits::default())
                .unwrap();
        let mut world = runner.instantiate(7).unwrap();
        let wants = crate::world::WorldProgram::wants(&mut world)
            .unwrap()
            .unwrap();
        let decoded: serde_json::Value = serde_json::from_str(&wants).unwrap();
        assert_eq!(decoded["requests"][0]["id"], "r0");
        assert_eq!(decoded["requests"][0]["cap"], "schedule.at");
        assert_eq!(decoded["requests"][0]["args"]["id"], "nap");
        assert_eq!(decoded["requests"][0]["args"]["at"], 7000);
        assert_eq!(decoded["requests"][1]["id"], "r1");
        assert_eq!(decoded["requests"][1]["cap"], "schedule.cancel");
        assert_eq!(decoded["requests"][1]["args"]["id"], "nap");
    }

    #[test]
    fn the_platform_modules_are_staged_with_the_platform() {
        let from = tempfile::tempdir().unwrap();
        let job = tempfile::tempdir().unwrap();
        std::fs::write(from.path().join("platform.roc"), "x").unwrap();
        std::fs::write(from.path().join("Screen.roc"), "y").unwrap();
        std::fs::write(from.path().join("notes.txt"), "z").unwrap();
        std::fs::create_dir_all(from.path().join("targets")).unwrap();
        copy_platform(from.path(), job.path()).unwrap();
        assert!(job.path().join("platform/platform.roc").is_file());
        assert!(job.path().join("platform/Screen.roc").is_file());
        assert!(!job.path().join("platform/notes.txt").exists());
    }

    #[tokio::test]
    async fn screen_widgets_fill_and_rule() {
        let Ok(roc_bin) = which_roc() else {
            eprintln!("skipping: no roc binary on PATH");
            return;
        };
        let Some(platform_dir) = default_platform_dir() else {
            eprintln!(
                "skipping: no roc-world platform with targets/wasm32/host.wasm (run examples/roc-world/build-host.sh)"
            );
            return;
        };
        let compiler = Compiler::new(platform_dir, roc_bin).unwrap();
        let app = r#"app [program] { pf: platform "../roc-world/platform.roc" }

import pf.Screen

Model : { n : U64 }

program = { init, update, view, layout, records, wants, snapshot, restore }

init : U64 -> Model
init = |seed| { n: seed }

update : Model, U64, Str -> Model
update = |model, _pid, _ev| model

view : Model -> Str
view = |model| {
    blank = Screen.new(6, 3)
    filled = Screen.fill(blank, 0, 0, 3, 2, "x", { fg: 0, bg: 0, bold: Bool.False })
    ruled = Screen.rule(filled, 0, 2, 6, "-", { fg: 0, bg: 0, bold: Bool.False })
    written = Screen.put_text(ruled, 4, 1, model.n.to_str(), { fg: 0, bg: 0, bold: Bool.False })
    Screen.render_plain(written)
}

layout : Model, U64, U64 -> Str
layout = |model, _width, _height| view(model)

records : Model -> Str
records = |_model| "{}"

wants : Model -> Str
wants = |_model| "{}"

snapshot : Model -> Str
snapshot = |model| model.n.to_str()

restore : Str -> Model
restore = |text| match U64.from_str(text) {
    Ok(n) => { n: n }
    Err(_) => { n: 0 }
}
"#;
        let (wasm, _diagnostics, _provenance) = compile(
            &CompileSpec {
                files: vec![("main.roc".to_owned(), app.to_owned())],
                seed: 7,
                native: false,
            },
            &compiler,
            &["Screen".to_owned()],
            COMPILE_TIMEOUT,
        )
        .await
        .unwrap();
        let runner =
            crate::sandbox::Sandbox::compile(&wasm, crate::sandbox::SandboxLimits::default())
                .unwrap();
        let mut world = runner.instantiate(7).unwrap();
        let view = String::from_utf8(world.view().unwrap()).unwrap();
        assert_eq!(view, "xxx   \nxxx 7 \n------");
    }

    #[tokio::test]
    async fn text_helpers_trim_case_split_and_prefix() {
        let Ok(roc_bin) = which_roc() else {
            eprintln!("skipping: no roc binary on PATH");
            return;
        };
        let Some(platform_dir) = default_platform_dir() else {
            eprintln!(
                "skipping: no roc-world platform with targets/wasm32/host.wasm (run examples/roc-world/build-host.sh)"
            );
            return;
        };
        let compiler = Compiler::new(platform_dir, roc_bin).unwrap();
        let app = r#"app [program] { pf: platform "../roc-world/platform.roc" }

import pf.RocText

Model : { n : U64 }

program = { init, update, view, layout, records, wants, snapshot, restore }

init : U64 -> Model
init = |seed| { n: seed }

update : Model, U64, Str -> Model
update = |model, _pid, _ev| model

view : Model -> Str
view = |model| {
    trimmed = RocText.trim("  AbC\t\n")
    lowered = RocText.lowercase(trimmed)
    prefix = if model.n > 0 "hello" else "nope"
    prefixed = RocText.starts_with("hello world", prefix)
    prefixed_text = if prefixed "yes" else "no"
    dropped = RocText.drop_prefix("cmd:go", "cmd:")
    missing = RocText.drop_prefix("keep", "cmd:")
    joined = RocText.join_lines(RocText.lines("a\nb\n"))
    needle = if model.n > 0 "lo wo" else "zz"
    found = RocText.contains("hello world", needle)
    found_text = if found "yes" else "no"
    "t=${trimmed}|l=${lowered}|p=${prefixed_text}|d=${dropped}|m=${missing}|j=${joined}|c=${found_text}"
}

layout : Model, U64, U64 -> Str
layout = |model, _width, _height| view(model)

records : Model -> Str
records = |_model| "{}"

wants : Model -> Str
wants = |_model| "{}"

snapshot : Model -> Str
snapshot = |model| model.n.to_str()

restore : Str -> Model
restore = |text| match U64.from_str(text) {
    Ok(n) => { n: n }
    Err(_) => { n: 0 }
}
"#;
        let (wasm, _diagnostics, _provenance) = compile(
            &CompileSpec {
                files: vec![("main.roc".to_owned(), app.to_owned())],
                seed: 7,
                native: false,
            },
            &compiler,
            &["RocText".to_owned()],
            COMPILE_TIMEOUT,
        )
        .await
        .unwrap();
        let runner =
            crate::sandbox::Sandbox::compile(&wasm, crate::sandbox::SandboxLimits::default())
                .unwrap();
        let mut world = runner.instantiate(7).unwrap();
        let view = String::from_utf8(world.view().unwrap()).unwrap();
        assert_eq!(view, "t=AbC|l=abc|p=yes|d=go|m=keep|j=a\nb\n|c=yes");
    }

    #[tokio::test]
    async fn the_counter_source_compiles_installs_and_runs() {
        let Ok(roc_bin) = which_roc() else {
            eprintln!("skipping: no roc binary on PATH");
            return;
        };
        let Some(platform_dir) = default_platform_dir() else {
            eprintln!(
                "skipping: no roc-world platform with targets/wasm32/host.wasm (run examples/roc-world/build-host.sh)"
            );
            return;
        };
        let compiler = Compiler::new(platform_dir, roc_bin).unwrap();
        let counter = std::fs::read_to_string(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../examples/roc-counter/main.roc"
        ))
        .unwrap();
        eprintln!("PROBE roc={}", compiler.roc_bin);
        let (wasm, _diagnostics, provenance) = compile(
            &CompileSpec {
                files: vec![("main.roc".to_owned(), counter)],
                seed: 42,
                native: false,
            },
            &compiler,
            &["Screen".to_owned(), "RocText".to_owned()],
            COMPILE_TIMEOUT,
        )
        .await
        .unwrap();
        let crate::world::ModuleProvenance::SourceBuild(build) = provenance else {
            panic!("source compilation must return build provenance");
        };
        assert_eq!(build.schema_version, 1);
        assert_eq!(build.target, "wasm32");
        assert_eq!(build.arguments[0], "build");
        assert_eq!(build.compiler_blake3.len(), 64);
        // #22327: the compiler's self-reported version is recorded
        // alongside its digest in the source-build provenance, so each
        // installed module names the compiler that built it.
        assert_eq!(
            build.compiler_version,
            probe_compiler_version(
                std::path::Path::new(&compiler.roc_bin),
                VERSION_PROBE_TIMEOUT
            )
        );
        assert_eq!(build.platform_blake3.len(), 64);
        assert_eq!(build.source_blake3.len(), 64);
        // The compiled module behaves like the checked-in one.
        let runner =
            crate::sandbox::Sandbox::compile(&wasm, crate::sandbox::SandboxLimits::default())
                .unwrap();
        let mut world = runner.instantiate(42).unwrap();
        crate::world::WorldProgram::update(
            &mut world,
            &crate::world::WorldEvent {
                sequence: 1,
                participant_id: 1,
                kind: crate::world::WorldEventKind::Input(b"inc".to_vec()),
            },
        )
        .unwrap();
        assert!(
            String::from_utf8(world.view().unwrap())
                .unwrap()
                .contains("count=1")
        );
    }

    #[tokio::test]
    async fn apps_can_import_the_platform_screen_module() {
        let Ok(roc_bin) = which_roc() else {
            eprintln!("skipping: no roc binary on PATH");
            return;
        };
        let Some(platform_dir) = default_platform_dir() else {
            eprintln!(
                "skipping: no roc-world platform with targets/wasm32/host.wasm (run examples/roc-world/build-host.sh)"
            );
            return;
        };
        let compiler = Compiler::new(platform_dir, roc_bin).unwrap();
        let app = std::fs::read_to_string(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../examples/roc-screen/main.roc"
        ))
        .unwrap();
        let (wasm, _diagnostics, provenance) = compile(
            &CompileSpec {
                files: vec![("main.roc".to_owned(), app)],
                seed: 7,
                native: false,
            },
            &compiler,
            &["Screen".to_owned(), "Key".to_owned()],
            COMPILE_TIMEOUT,
        )
        .await
        .unwrap();
        assert!(matches!(
            provenance,
            crate::world::ModuleProvenance::SourceBuild(_)
        ));
        let runner =
            crate::sandbox::Sandbox::compile(&wasm, crate::sandbox::SandboxLimits::default())
                .unwrap();
        let mut world = runner.instantiate(7).unwrap();
        crate::world::WorldProgram::update(
            &mut world,
            &crate::world::WorldEvent {
                sequence: 1,
                participant_id: 1,
                kind: crate::world::WorldEventKind::Input(b"+".to_vec()),
            },
        )
        .unwrap();
        let frame = String::from_utf8(world.view().unwrap()).unwrap();
        let Some(crate::world_presentation::WorldSurface::Screen(screen)) =
            crate::world_presentation::parse_surface(&frame).unwrap()
        else {
            panic!("Roc screen example must return a structured screen");
        };
        assert_eq!((screen.width, screen.height), (20, 3));
        let rows: Vec<String> = screen
            .cells
            .chunks(usize::from(screen.width))
            .map(|row| row.iter().map(|cell| cell.symbol.as_str()).collect())
            .collect();
        assert!(rows[0].starts_with("+-counter"));
        assert!(rows[1].starts_with("| count=1"));
        assert_eq!(rows[2], format!("+{}+", "-".repeat(18)));
    }

    #[cfg(target_os = "linux")]
    #[tokio::test]
    async fn the_counter_source_compiles_natively_and_runs_in_the_worker() {
        let Ok(roc_bin) = which_roc() else {
            eprintln!("skipping: no roc binary on PATH");
            return;
        };
        let Some(platform_dir) = default_platform_dir() else {
            eprintln!(
                "skipping: no roc-world platform with targets/wasm32/host.wasm (run examples/roc-world/build-host.sh)"
            );
            return;
        };
        if !platform_dir.join("targets/x64musl/libhost.a").is_file() {
            eprintln!("skipping: the platform has no native targets");
            return;
        }
        let compiler = Compiler::new(platform_dir, roc_bin).unwrap();
        let counter = std::fs::read_to_string(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../examples/roc-counter/main.roc"
        ))
        .unwrap();
        let (native, _diagnostics, provenance) = compile(
            &CompileSpec {
                files: vec![("main.roc".to_owned(), counter)],
                seed: 42,
                native: true,
            },
            &compiler,
            &["Screen".to_owned(), "RocText".to_owned()],
            COMPILE_TIMEOUT,
        )
        .await
        .unwrap();
        assert!(matches!(
            provenance,
            crate::world::ModuleProvenance::SourceBuild(_)
        ));
        assert!(crate::world_native::is_native_module(&native));
        let job = tempfile::tempdir().unwrap();
        let path = job.path().join("counter");
        std::fs::write(&path, &native).unwrap();
        std::fs::set_permissions(&path, std::os::unix::fs::PermissionsExt::from_mode(0o700))
            .unwrap();
        let mut world = crate::world_native::NativeProgram::new(
            &path,
            42,
            crate::world_native::NativeLimits::default(),
            None,
        )
        .unwrap();
        crate::world::WorldProgram::update(
            &mut world,
            &crate::world::WorldEvent {
                sequence: 1,
                participant_id: 1,
                kind: crate::world::WorldEventKind::Input(b"inc".to_vec()),
            },
        )
        .unwrap();
        let view = crate::world::WorldProgram::view(
            &mut world,
            &crate::world::Participant {
                id: 1,
                display_name: "ann".to_owned(),
            },
        )
        .unwrap();
        assert!(view.as_deref().is_some_and(|view| view.contains("count=1")));
    }

    #[test]
    fn an_ungranted_platform_import_is_refused_by_name() {
        let modules = vec!["Key".to_owned(), "Screen".to_owned()];
        let app = spec(vec![("main.roc", "import pf.Screen\napp [x] {}")]);
        let refused = check_imports(&app, &modules, &[]).unwrap_err().to_string();
        assert!(refused.contains("main.roc imports Screen"), "{refused}");
        assert!(check_imports(&app, &modules, &["Screen".to_owned()]).is_ok());
        assert!(check_imports(&app, &modules, &["*".to_owned()]).is_ok());
        assert!(check_imports(&app, &modules, &["Key".to_owned()]).is_err());
    }

    #[test]
    fn imports_outside_the_platform_and_comments_pass_the_gate() {
        let modules = vec!["Screen".to_owned()];
        let app = spec(vec![
            (
                "main.roc",
                "# import pf.Screen\nimport pf.Other exposing [x]\nimport Helper\n",
            ),
            ("Helper.roc", "module []\n"),
        ]);
        assert!(check_imports(&app, &modules, &[]).is_ok());
    }

    #[test]
    fn an_ungranted_platform_import_with_extra_whitespace_is_refused_by_name() {
        let modules = vec!["Key".to_owned(), "Screen".to_owned()];
        // Roc accepts every spelling below and roc fmt normalizes them to
        // the single-space form, so the gate must recognize them all (#2095).
        for spelling in [
            "import  pf.Screen",
            "import\tpf.Screen",
            "import \t pf.Screen",
            "  import  pf.Screen",
        ] {
            let app = spec(vec![("main.roc", &format!("{spelling}\napp [x] {{}}"))]);
            let refused = check_imports(&app, &modules, &[]).unwrap_err().to_string();
            assert!(
                refused.contains("main.roc imports Screen"),
                "{spelling}: {refused}"
            );
            assert!(
                check_imports(&app, &modules, &["Screen".to_owned()]).is_ok(),
                "{spelling}"
            );
            assert!(
                check_imports(&app, &modules, &["*".to_owned()]).is_ok(),
                "{spelling}"
            );
        }
    }

    #[test]
    fn a_sibling_file_cannot_smuggle_an_ungranted_import_with_extra_whitespace() {
        let modules = vec!["Key".to_owned()];
        for spelling in ["import  pf.Key", "import\tpf.Key"] {
            let app = spec(vec![
                ("main.roc", "app [x] {}"),
                ("Helper.roc", &format!("{spelling}\n")),
            ]);
            assert!(check_imports(&app, &modules, &[]).is_err(), "{spelling}");
        }
    }

    #[test]
    fn a_sibling_file_cannot_smuggle_an_ungranted_import() {
        let modules = vec!["Key".to_owned()];
        let app = spec(vec![
            ("main.roc", "app [x] {}"),
            ("Helper.roc", "import pf.Key\n"),
        ]);
        assert!(check_imports(&app, &modules, &[]).is_err());
    }

    #[tokio::test]
    async fn an_ungranted_import_is_refused_before_the_compiler_runs() {
        let Some(platform_dir) = default_platform_dir() else {
            eprintln!(
                "skipping: no roc-world platform with targets/wasm32/host.wasm (run examples/roc-world/build-host.sh)"
            );
            return;
        };
        let compiler = Compiler::new(platform_dir, "/nonexistent/roc".to_owned()).unwrap();
        let app = std::fs::read_to_string(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../examples/roc-screen/main.roc"
        ))
        .unwrap();
        let error = compile(
            &spec(vec![("main.roc", &app)]),
            &compiler,
            &[],
            COMPILE_TIMEOUT,
        )
        .await
        .unwrap_err();
        assert!(format!("{error:#}").contains("imports Screen"), "{error:#}");
    }

    /// The roc the platform's ABI bindings were generated with; a different
    /// nightly produces a different module layout (found the hard way).
    fn which_roc() -> Result<String> {
        crate::world_compile::locate_roc()
    }

    /// The first candidate that is a complete world platform. The built
    /// `host.wasm` is required too, so the compile tests skip on a checkout
    /// where `examples/roc-world/build-host.sh` has not run.
    fn first_platform_with_host(candidates: &[PathBuf]) -> Option<PathBuf> {
        candidates
            .iter()
            .find(|dir| dir.join("targets/wasm32/host.wasm").is_file())
            .cloned()
    }

    fn default_platform_dir() -> Option<PathBuf> {
        let candidates = [
            PathBuf::from(concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/../../examples/roc-world"
            )),
            PathBuf::from("examples/roc-world"),
            PathBuf::from("../examples/roc-world"),
        ];
        first_platform_with_host(&candidates)
    }

    #[test]
    fn the_default_platform_needs_a_built_host_wasm() {
        let root = tempfile::tempdir().unwrap();
        let bare = root.path().join("bare");
        std::fs::create_dir_all(&bare).unwrap();
        std::fs::write(bare.join("platform.roc"), "x").unwrap();
        let built = root.path().join("built");
        std::fs::create_dir_all(built.join("targets/wasm32")).unwrap();
        std::fs::write(built.join("platform.roc"), "x").unwrap();
        std::fs::write(built.join("targets/wasm32/host.wasm"), b"\0asm").unwrap();

        assert_eq!(
            first_platform_with_host(&[bare.clone(), built.clone()]),
            Some(built)
        );
        assert_eq!(first_platform_with_host(&[bare]), None);
    }

    #[cfg(unix)]
    #[test]
    fn a_bare_compiler_name_resolves_to_its_file_on_this_path() {
        // `sh` is on the PATH the tests run with, wherever that PATH points.
        let shell = resolve_program("sh");
        assert!(
            shell.is_absolute() && shell.is_file(),
            "{}",
            shell.display()
        );
        assert_eq!(resolve_program("/opt/roc"), PathBuf::from("/opt/roc"));
        assert_eq!(
            resolve_program("no-such-compiler"),
            PathBuf::from("no-such-compiler")
        );
    }

    #[test]
    fn a_ceiling_bounds_the_effective_list_the_gate_sees() {
        use crate::world_caps::CapLedger;
        use std::collections::BTreeSet;

        let modules = vec!["Key".to_owned(), "Screen".to_owned()];
        let app = spec(vec![("main.roc", "import pf.Screen\napp [x] {}")]);
        // `*` is granted, but the ceiling admits only Key: the gate sees Key alone.
        let mut ledger = CapLedger::new(BTreeSet::from(["*".to_owned()]), false);
        ledger.set_allowed(BTreeSet::from(["Key".to_owned()]));
        let effective: Vec<String> = ledger.effective().into_iter().collect();
        let refused = check_imports(&app, &modules, &effective)
            .unwrap_err()
            .to_string();
        assert!(refused.contains("main.roc imports Screen"), "{refused}");

        ledger.set_allowed(BTreeSet::from(["Key".to_owned(), "Screen".to_owned()]));
        let effective: Vec<String> = ledger.effective().into_iter().collect();
        assert!(check_imports(&app, &modules, &effective).is_ok());
    }

    #[tokio::test]
    async fn an_import_outside_the_effective_list_is_refused_before_the_compiler_runs() {
        // A platform directory that passes `Compiler::new`, with no roc binary.
        let root = tempfile::tempdir().unwrap();
        std::fs::write(root.path().join("platform.roc"), "x").unwrap();
        std::fs::create_dir_all(root.path().join("targets/wasm32")).unwrap();
        std::fs::write(root.path().join("targets/wasm32/host.wasm"), b"\0asm").unwrap();
        std::fs::write(root.path().join("Screen.roc"), "module []\n").unwrap();
        let compiler =
            Compiler::new(root.path().to_path_buf(), "/nonexistent/roc".to_owned()).unwrap();
        let app = spec(vec![("main.roc", "import pf.Screen\napp [x] {}")]);
        let error = compile(&app, &compiler, &["Key".to_owned()], COMPILE_TIMEOUT)
            .await
            .unwrap_err();
        assert!(
            format!("{error:#}").contains("main.roc imports Screen"),
            "{error:#}"
        );
    }

    fn function_spec(function: &str, files: Vec<(&str, &str)>, granted: Vec<&str>) -> FunctionSpec {
        FunctionSpec {
            function: function.to_owned(),
            files: files
                .into_iter()
                .map(|(name, content)| (name.to_owned(), content.to_owned()))
                .collect(),
            seed: 1,
            granted: granted.into_iter().map(str::to_owned).collect(),
            shape: text_shape(),
        }
    }

    fn text_shape() -> FunctionShape {
        FunctionShape {
            input: "Str".to_owned(),
            output: "Str".to_owned(),
            state_schema: "echo-state-v1".to_owned(),
        }
    }

    fn interface(function: &str, shape: FunctionShape, granted: &[&str]) -> FunctionInterface {
        FunctionInterface::new(
            function.to_owned(),
            shape,
            granted.iter().map(|grant| (*grant).to_owned()).collect(),
        )
    }

    /// A candidate artifact under `interface`, built without the compiler:
    /// the activation check reads only the name and the interface.
    fn candidate(interface: FunctionInterface) -> FunctionArtifact {
        FunctionArtifact {
            function: interface.function().to_owned(),
            module: b"\0asm".to_vec(),
            diagnostics: String::new(),
            provenance: crate::world::ModuleProvenance::Artifact,
            module_hash: crate::world_cache::artifact_hash(b"\0asm"),
            interface_hash: interface.interface_hash(),
            interface,
        }
    }

    #[test]
    fn function_interface_canonical_form_ignores_grant_order_and_repeats() {
        // Oracle: design #5964 §1.2 — the interface hash is over one
        // canonical descriptor, so the order grants were listed in and any
        // repeats never reach the bytes; the layout is the documented one.
        let forward = interface("echo", text_shape(), &["Cap", "Clock"]);
        let shuffled = interface("echo", text_shape(), &["Clock", "Cap", "Clock", "Cap"]);
        assert_eq!(forward, shuffled);
        assert_eq!(shuffled.granted(), &["Cap".to_owned(), "Clock".to_owned()]);
        assert_eq!(forward.canonical_bytes(), shuffled.canonical_bytes());
        assert_eq!(forward.interface_hash(), shuffled.interface_hash());

        let mut expected = b"id-function-interface-v1\0".to_vec();
        for field in ["echo", "Str", "Str", "echo-state-v1"] {
            expected.extend_from_slice(&(field.len() as u64).to_le_bytes());
            expected.extend_from_slice(field.as_bytes());
        }
        expected.extend_from_slice(&2_u64.to_le_bytes());
        for grant in ["Cap", "Clock"] {
            expected.extend_from_slice(&(grant.len() as u64).to_le_bytes());
            expected.extend_from_slice(grant.as_bytes());
        }
        assert_eq!(forward.canonical_bytes(), expected);
        assert_eq!(
            forward.interface_hash(),
            blake3::hash(&expected).to_hex().to_string()
        );
        assert_eq!(forward.interface_hash().len(), 64);

        // The spec's own descriptor is the same canonical value.
        let spec = function_spec(
            "echo",
            vec![("main.roc", "app")],
            vec!["Clock", "Cap", "Cap"],
        );
        assert_eq!(spec.interface(), forward);
    }

    #[test]
    fn function_interface_hash_changes_with_name_shape_or_any_grant() {
        // Oracle: design #5964 §1.2 and §5 point 3 — the name, both call
        // shapes, the state schema and every granted capability are part
        // of the interface hash, so changing any one of them is a visible
        // interface change. Length prefixes keep a shifted boundary
        // between fields from colliding.
        let base = interface("echo", text_shape(), &["Cap"]);
        let shape = |input: &str, output: &str, state_schema: &str| FunctionShape {
            input: input.to_owned(),
            output: output.to_owned(),
            state_schema: state_schema.to_owned(),
        };
        let variants = [
            interface("echo2", text_shape(), &["Cap"]),
            interface("echo", shape("Bytes", "Str", "echo-state-v1"), &["Cap"]),
            interface("echo", shape("Str", "Bytes", "echo-state-v1"), &["Cap"]),
            interface("echo", shape("Str", "Str", "echo-state-v2"), &["Cap"]),
            interface("echo", shape("StrS", "tr", "echo-state-v1"), &["Cap"]),
            interface("echo", text_shape(), &[]),
            interface("echo", text_shape(), &["Cap", "Clock"]),
            interface("echo", text_shape(), &["Clock"]),
            interface("echo", text_shape(), &["CapClock"]),
        ];
        let mut hashes = std::collections::HashSet::new();
        assert!(hashes.insert(base.interface_hash()));
        for variant in &variants {
            assert!(
                hashes.insert(variant.interface_hash()),
                "{variant:?} must hash apart from every other descriptor"
            );
        }
    }

    #[test]
    fn activation_accepts_the_expected_interface_and_refuses_a_mismatch() {
        // Oracle: design #5964 §1.3 — a candidate whose interface hash is
        // the binding's expectation may activate; any other is refused
        // with both hashes, and the refusal says the published version
        // keeps running. A widened grant is a mismatch (§5 point 3).
        let published = interface("echo", text_shape(), &["Cap"]);
        let binding = FunctionBinding::expecting(&published);
        assert_eq!(binding.function, "echo");
        assert_eq!(binding.interface_hash, published.interface_hash());

        let same = candidate(interface("echo", text_shape(), &["Cap", "Cap"]));
        assert_eq!(check_activation(&binding, &same), Ok(()));

        let widened = interface("echo", text_shape(), &["Cap", "Clock"]);
        let refusal = check_activation(&binding, &candidate(widened.clone())).unwrap_err();
        assert_eq!(
            refusal,
            ActivationRefusal::InterfaceMismatch {
                function: "echo".to_owned(),
                expected: published.interface_hash(),
                candidate: widened.interface_hash(),
            }
        );
        let text = refusal.to_string();
        assert!(text.contains(&published.interface_hash()), "{text}");
        assert!(text.contains(&widened.interface_hash()), "{text}");
        assert!(text.contains("published version keeps running"), "{text}");

        let reshaped = FunctionShape {
            output: "Bytes".to_owned(),
            ..text_shape()
        };
        assert!(matches!(
            check_activation(&binding, &candidate(interface("echo", reshaped, &["Cap"]))),
            Err(ActivationRefusal::InterfaceMismatch { .. })
        ));
    }

    #[test]
    fn activation_refuses_another_binding_and_an_inconsistent_artifact() {
        // Oracle: design #5964 §1.3 — a candidate for another binding name
        // never activates here, and an artifact whose recorded interface
        // hash is not its descriptor's hash is refused, not trusted.
        let published = interface("echo", text_shape(), &["Cap"]);
        let binding = FunctionBinding::expecting(&published);

        let other = candidate(interface("shout", text_shape(), &["Cap"]));
        assert_eq!(
            check_activation(&binding, &other),
            Err(ActivationRefusal::WrongFunction {
                expected: "echo".to_owned(),
                candidate: "shout".to_owned(),
            })
        );

        let mut forged = candidate(interface("echo", text_shape(), &["Cap", "Clock"]));
        forged.interface_hash = published.interface_hash();
        assert_eq!(
            check_activation(&binding, &forged),
            Err(ActivationRefusal::InconsistentInterface {
                function: "echo".to_owned(),
                recorded: published.interface_hash(),
                computed: forged.interface.interface_hash(),
            })
        );
    }

    #[tokio::test]
    async fn function_compile_refuses_a_bad_shape_before_the_compiler_runs() {
        // Oracle: design #5964 §2.2 step 1 — the declared shape is intake:
        // an empty, oversized or control-character identifier is refused
        // naming the function and the part, before the (nonexistent)
        // compiler is reached.
        let (_root, platform) = staged_function_platform();
        let long = "S".repeat(MAX_FUNCTION_SHAPE_BYTES + 1);
        for (bad, part) in [
            (
                FunctionShape {
                    input: String::new(),
                    ..text_shape()
                },
                "input shape",
            ),
            (
                FunctionShape {
                    output: long,
                    ..text_shape()
                },
                "output shape",
            ),
            (
                FunctionShape {
                    state_schema: "state\nv1".to_owned(),
                    ..text_shape()
                },
                "state schema",
            ),
        ] {
            let mut spec = function_spec("echo", vec![("main.roc", "app")], vec![]);
            spec.shape = bad;
            let error = compile_function(&spec, &platform, "/nonexistent/roc", COMPILE_TIMEOUT)
                .await
                .unwrap_err();
            let text = format!("{error:#}");
            assert!(text.contains("\"echo\""), "{text}");
            assert!(text.contains(part), "{text}");
            assert!(!text.contains("resolve Roc compiler executable"), "{text}");
        }
    }

    fn staged_function_platform() -> (tempfile::TempDir, FunctionPlatform) {
        // Oracle: a function platform is a platform tree — platform.roc,
        // module files, and a built wasm32 host — so `FunctionPlatform`
        // validation mirrors `Compiler::new` without invoking anything.
        let root = tempfile::tempdir().unwrap();
        std::fs::write(root.path().join("platform.roc"), "platform \"x\"\n").unwrap();
        std::fs::write(root.path().join("Cap.roc"), "module []\n").unwrap();
        std::fs::create_dir_all(root.path().join("targets/wasm32")).unwrap();
        std::fs::write(root.path().join("targets/wasm32/host.wasm"), b"\0asm").unwrap();
        let platform = FunctionPlatform::new(root.path().to_path_buf()).unwrap();
        (root, platform)
    }

    #[test]
    fn function_platform_names_its_modules() {
        // Oracle: design #5964 §1.1 — the declared function platform names
        // the modules a function may be granted, exactly the platform's
        // `.roc` files but `platform.roc`.
        let (_root, platform) = staged_function_platform();
        assert_eq!(platform.modules(), &["Cap".to_owned()]);

        let bare = tempfile::tempdir().unwrap();
        assert!(FunctionPlatform::new(bare.path().to_path_buf()).is_err());
        std::fs::write(bare.path().join("platform.roc"), "platform \"x\"\n").unwrap();
        assert!(FunctionPlatform::new(bare.path().to_path_buf()).is_err());
    }

    #[test]
    fn function_names_are_binding_safe() {
        // Oracle: the function name is a binding name (#5967), never a
        // path — the same shape rule as staged file names.
        let long = "f".repeat(65);
        for bad in ["", ".hidden", "../evil", "a/b", "a\\b", long.as_str()] {
            let spec = function_spec(bad, vec![("main.roc", "app")], vec![]);
            assert!(
                validate_function_name(&spec.function).is_err(),
                "{bad:?} must be refused"
            );
        }
        for good in ["echo", "my-fn.v2", "strategy_7"] {
            assert!(
                validate_function_name(good).is_ok(),
                "{good:?} must be accepted"
            );
        }
    }

    #[tokio::test]
    async fn function_compile_rejects_an_ungranted_capability_before_the_compiler_runs() {
        // Oracle: design #5964 §1.1 — an import outside the function's
        // granted set is an install-time rejection naming the function,
        // decided before staging or the compiler ever run (the roc binary
        // here does not exist, so reaching it would fail differently).
        let (_root, platform) = staged_function_platform();
        let main = "app [program] { pf: platform \"platform.roc\" }\nimport pf.Cap\n";
        let spec = function_spec("echo", vec![("main.roc", main)], vec![]);
        let error = compile_function(&spec, &platform, "/nonexistent/roc", COMPILE_TIMEOUT)
            .await
            .unwrap_err();
        let text = format!("{error:#}");
        assert!(text.contains("echo"), "{text}");
        assert!(text.contains("main.roc imports Cap"), "{text}");

        // Control: granting Cap passes the gate and proceeds past staging
        // to the (nonexistent) compiler — the refusal above is the import
        // check, not the missing toolchain or platform.
        let granted = function_spec("echo", vec![("main.roc", main)], vec!["Cap"]);
        let error = compile_function(&granted, &platform, "/nonexistent/roc", COMPILE_TIMEOUT)
            .await
            .unwrap_err();
        assert!(
            format!("{error:#}").contains("resolve Roc compiler executable"),
            "{error:#}"
        );
    }

    /// A function source that imports the staged platform's `Cap` module.
    const CAP_FUNCTION: &str = "app [program] { pf: platform \"platform.roc\" }\nimport pf.Cap\n";

    /// A stand-in compiler for the cache tests: a real file, so the key's
    /// compiler digest can be taken, but not executable, so any attempt to
    /// run it fails at spawn ("spawn the Roc compiler") — a hit must never
    /// get that far, and a miss always does.
    fn stub_compiler() -> (tempfile::TempDir, String) {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("roc");
        std::fs::write(&path, b"stub compiler: never run by a cache hit\n").unwrap();
        let path = path.to_str().unwrap().to_owned();
        (dir, path)
    }

    /// A module the sandbox's output policy admits, standing in for a
    /// previously compiled function.
    fn cached_module() -> Vec<u8> {
        wat::parse_str(
            r#"(module
                 (memory (export "memory") 1 1)
                 (func (export "plaza_alloc") (param i32) (result i32) (i32.const 0))
                 (func (export "plaza_free") (param i32 i32))
                 (func (export "plaza_init") (param i64) (result i32) (i32.const 0))
                 (func (export "plaza_update") (param i32 i32 i32 i32) (result i32)
                   (i32.const 0))
                 (func (export "plaza_view") (param i32) (result i32) (i32.const 0))
                 (func (export "plaza_out_len") (result i32) (i32.const 0)))"#,
        )
        .unwrap()
    }

    fn function_cache() -> (tempfile::TempDir, crate::world_cache::WorldCache) {
        let dir = tempfile::tempdir().unwrap();
        let cache = crate::world_cache::WorldCache::open(
            dir.path().join("cache"),
            crate::world_cache::DEFAULT_LRU_BYTES,
        )
        .unwrap();
        (dir, cache)
    }

    #[tokio::test]
    async fn function_cache_hit_returns_the_artifact_without_the_compiler() {
        // Oracle: design #5964 §2.2 step 6 — a function entry keyed by
        // (provenance triple, target, interface descriptor) is served on a
        // hit without the compiler ever running (the stub here cannot run),
        // with the provenance of record, the module hash of its bytes, and
        // the interface and interface hash recomputed from the spec, so it
        // activates on the binding that expects that interface.
        let (_root, platform) = staged_function_platform();
        let (_bin, roc) = stub_compiler();
        let (_dir, cache) = function_cache();
        let spec = function_spec("echo", vec![("main.roc", CAP_FUNCTION)], vec!["Cap"]);
        let input = function_cache_key_input(&spec, &platform, &roc).unwrap();
        assert_eq!(input.target, "wasm32");
        assert_eq!(
            input.interface_hash.as_deref(),
            Some(spec.interface().interface_hash().as_str())
        );
        let module = cached_module();
        cache
            .store(
                &input,
                "alice",
                crate::world_cache::CacheScope::Author,
                &module,
                "roc test-1",
            )
            .unwrap();

        let artifact = compile_function_cached(
            &spec,
            &platform,
            &roc,
            COMPILE_TIMEOUT,
            &cache,
            "alice",
            crate::world_cache::CacheScope::Author,
        )
        .await
        .unwrap();
        assert_eq!(artifact.function, "echo");
        assert_eq!(artifact.module, module);
        assert_eq!(
            artifact.module_hash,
            crate::world_cache::artifact_hash(&module)
        );
        assert!(
            artifact
                .diagnostics
                .contains("served from the shared compile cache"),
            "{}",
            artifact.diagnostics
        );
        let crate::world::ModuleProvenance::SourceBuild(build) = &artifact.provenance else {
            panic!("a cached function records source-build provenance");
        };
        assert_eq!(build.target, "wasm32");
        assert_eq!(build.compiler_version, "roc test-1");
        assert_eq!(build.compiler_blake3, input.compiler_blake3);
        assert_eq!(build.platform_blake3, input.platform_tree_hash);
        assert_eq!(build.source_blake3, input.source_closure_hash);
        assert_eq!(build.arguments, stable_arguments("wasm32"));
        assert_eq!(artifact.interface, spec.interface());
        assert_eq!(artifact.interface_hash, spec.interface().interface_hash());
        assert_eq!(
            check_activation(&FunctionBinding::expecting(&spec.interface()), &artifact),
            Ok(())
        );
        assert_eq!(cache.stats().hits, 1);
        assert_eq!(cache.stats().misses, 0);

        // The seed is not a key component: another seed is the same hit.
        let mut reseeded = spec;
        reseeded.seed = 99;
        let again = compile_function_cached(
            &reseeded,
            &platform,
            &roc,
            COMPILE_TIMEOUT,
            &cache,
            "alice",
            crate::world_cache::CacheScope::Author,
        )
        .await
        .unwrap();
        assert_eq!(again.module, module);
        assert_eq!(cache.stats().hits, 2);
    }

    #[tokio::test]
    async fn function_cache_never_serves_an_entry_whose_digest_check_fails() {
        // Oracle: design #5964 §2.2 step 6 — "a cache entry whose digest
        // check fails is recompiled, never trusted": tampered bytes under
        // the stored content hash are evicted on lookup and the call falls
        // through to the compiler (here a stub that cannot run, so the
        // recompile fails at spawn) instead of returning the bad bytes.
        let (_root, platform) = staged_function_platform();
        let (_bin, roc) = stub_compiler();
        let (dir, cache) = function_cache();
        let spec = function_spec("echo", vec![("main.roc", CAP_FUNCTION)], vec!["Cap"]);
        let input = function_cache_key_input(&spec, &platform, &roc).unwrap();
        let module = cached_module();
        cache
            .store(
                &input,
                "alice",
                crate::world_cache::CacheScope::Author,
                &module,
                "roc test-1",
            )
            .unwrap();
        let stored = dir
            .path()
            .join("cache/artifacts")
            .join(crate::world_cache::artifact_hash(&module));
        let mut tampered = module;
        tampered.push(0);
        std::fs::write(&stored, &tampered).unwrap();

        let error = compile_function_cached(
            &spec,
            &platform,
            &roc,
            COMPILE_TIMEOUT,
            &cache,
            "alice",
            crate::world_cache::CacheScope::Author,
        )
        .await
        .unwrap_err();
        let text = format!("{error:#}");
        assert!(text.contains("\"echo\""), "{text}");
        assert!(text.contains("spawn the Roc compiler"), "{text}");
        let stats = cache.stats();
        assert_eq!(stats.hits, 0);
        assert_eq!(stats.corrupt_evictions, 1);
        assert_eq!(cache.entry_count(), 0, "the bad entry is evicted");
    }

    #[tokio::test]
    async fn function_cache_misses_when_the_grant_or_shape_changes() {
        // Oracle: design #5964 §2.2 step 6 — the interface descriptor is a
        // key component: the same sources under a changed grant or a
        // changed shape miss the entry stored for the original interface
        // and go to the compiler (the stub fails at spawn), and the original
        // entry stays put. Nor does a function entry answer the world key
        // of the same provenance.
        let (_root, platform) = staged_function_platform();
        let (_bin, roc) = stub_compiler();
        let (_dir, cache) = function_cache();
        let spec = function_spec("echo", vec![("main.roc", CAP_FUNCTION)], vec!["Cap"]);
        let input = function_cache_key_input(&spec, &platform, &roc).unwrap();
        cache
            .store(
                &input,
                "alice",
                crate::world_cache::CacheScope::Author,
                &cached_module(),
                "roc test-1",
            )
            .unwrap();

        let mut widened = spec.clone();
        widened.granted.push("Clock".to_owned());
        let mut reshaped = spec.clone();
        reshaped.shape.output = "Json".to_owned();
        let mut renamed = spec;
        renamed.function = "echo2".to_owned();
        for changed in [&widened, &reshaped, &renamed] {
            let changed_input = function_cache_key_input(changed, &platform, &roc).unwrap();
            assert_ne!(
                crate::world_cache::cache_key(&changed_input),
                crate::world_cache::cache_key(&input)
            );
            let error = compile_function_cached(
                changed,
                &platform,
                &roc,
                COMPILE_TIMEOUT,
                &cache,
                "alice",
                crate::world_cache::CacheScope::Author,
            )
            .await
            .unwrap_err();
            assert!(
                format!("{error:#}").contains("spawn the Roc compiler"),
                "{error:#}"
            );
        }
        assert_eq!(cache.stats().hits, 0);
        assert_eq!(cache.stats().misses, 3);
        assert_eq!(cache.entry_count(), 1, "the original entry is kept");

        let world = crate::world_cache::CacheKeyInput {
            interface_hash: None,
            ..input
        };
        assert_eq!(
            cache.lookup(&world, "alice").unwrap(),
            crate::world_cache::Lookup::Miss
        );
    }

    #[tokio::test]
    async fn function_cache_hit_never_bypasses_intake() {
        // Oracle: design #5964 §2.2 step 6 with §1.1 — intake (binding
        // name, shape, import check against the grant) runs before any
        // lookup: even with an entry stored under the very key the request
        // would hash to, an ungranted import or a bad shape is refused by
        // name and the cache is never consulted.
        let (_root, platform) = staged_function_platform();
        let (_bin, roc) = stub_compiler();
        let (_dir, cache) = function_cache();
        let ungranted = function_spec("echo", vec![("main.roc", CAP_FUNCTION)], vec![]);
        let mut bad_shape = function_spec("echo", vec![("main.roc", CAP_FUNCTION)], vec!["Cap"]);
        bad_shape.shape.input = String::new();
        for (spec, refusal) in [
            (&ungranted, "main.roc imports Cap"),
            (&bad_shape, "input shape"),
        ] {
            let input = function_cache_key_input(spec, &platform, &roc).unwrap();
            cache
                .store(
                    &input,
                    "alice",
                    crate::world_cache::CacheScope::Author,
                    &cached_module(),
                    "roc test-1",
                )
                .unwrap();
            let error = compile_function_cached(
                spec,
                &platform,
                &roc,
                COMPILE_TIMEOUT,
                &cache,
                "alice",
                crate::world_cache::CacheScope::Author,
            )
            .await
            .unwrap_err();
            let text = format!("{error:#}");
            assert!(text.contains("\"echo\""), "{text}");
            assert!(text.contains(refusal), "{text}");
        }
        let stats = cache.stats();
        assert_eq!(stats.hits, 0, "a refused request never reaches a hit");
        assert_eq!(stats.misses, 0, "nor any lookup at all");
    }

    #[tokio::test]
    async fn function_fixture_compiles_to_a_per_function_module() {
        // Oracle: design #5964 §2.2 steps 1–4 — a fixture user source
        // compiles against the world's declared function platform to a
        // module carrying the §1.2 S1 identity (binding name, module
        // hash, provenance triple), with the granted import admitted.
        let Ok(roc_bin) = which_roc() else {
            eprintln!("skipping: no roc binary on PATH");
            return;
        };
        let Some(platform_dir) = default_platform_dir() else {
            eprintln!(
                "skipping: no roc-world platform with targets/wasm32/host.wasm (run examples/roc-world/build-host.sh)"
            );
            return;
        };
        let platform = FunctionPlatform::new(platform_dir).unwrap();
        assert!(
            platform.modules().contains(&"RocJson".to_owned()),
            "the declared platform must provide RocJson, got {:?}",
            platform.modules()
        );
        let app = r#"app [program] { pf: platform "../roc-world/platform.roc" }

import pf.RocJson

program = { init, update, view, layout, records, wants, snapshot, restore }

Model : Str

init : U64 -> Str
init = |seed| seed.to_str()

update : Str, U64, Str -> Str
update = |model, _pid, _ev| model

view : Str -> Str
view = |model| match RocJson.decode(model) {
	Ok(_) => "json"
	Err(_) => "text"
}

layout : Str, U64, U64 -> Str
layout = |model, _width, _height| view(model)

records : Str -> Str
records = |_model| "{}"

wants : Str -> Str
wants = |_model| "{\"requests\":[]}"

snapshot : Str -> Str
snapshot = |model| model

restore : Str -> Str
restore = |text| text
"#;
        let spec = function_spec("echo", vec![("main.roc", app)], vec!["RocJson"]);
        let artifact = compile_function(&spec, &platform, &roc_bin, COMPILE_TIMEOUT)
            .await
            .unwrap();
        assert_eq!(artifact.function, "echo");
        assert_ne!(artifact.module, [] as [u8; 0]);
        assert_eq!(
            artifact.module_hash,
            crate::world_cache::artifact_hash(&artifact.module)
        );
        let crate::world::ModuleProvenance::SourceBuild(build) = &artifact.provenance else {
            panic!("a function compile records source-build provenance");
        };
        assert_eq!(build.target, "wasm32");
        assert_eq!(artifact.interface, spec.interface());
        assert_eq!(artifact.interface_hash, spec.interface().interface_hash());
        assert_eq!(
            check_activation(&FunctionBinding::expecting(&spec.interface()), &artifact),
            Ok(())
        );
    }
}

#[cfg(all(test, feature = "world-state", not(feature = "sandbox-exec")))]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod state_only_tests {
    use super::*;

    #[test]
    fn compiler_entry_points_report_execution_unavailable() {
        let error =
            Compiler::new(PathBuf::from("missing-world-platform"), "roc".to_owned()).unwrap_err();
        assert!(error.to_string().contains("world execution is unavailable"));

        let error = locate_roc().unwrap_err();
        assert!(error.to_string().contains("world execution is unavailable"));
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod proptests {
    use super::*;
    use proptest::prelude::*;

    fn safe_extra_name() -> impl Strategy<Value = String> {
        r"[a-zA-Z0-9][a-zA-Z0-9_.-]{0,20}\.roc"
            .prop_filter("not main.roc", |name| name != "main.roc")
    }

    proptest! {
        #[test]
        fn prop_validate_spec_enforces_main_roc_uniqueness_and_safe_names(
            main_src in "[a-zA-Z0-9 \n]{0,128}",
            extra_name in safe_extra_name(),
            extra_src in "[a-zA-Z0-9 \n]{0,128}",
            seed in any::<u64>(),
            native in any::<bool>(),
        ) {
            let valid = CompileSpec {
                files: vec![
                    ("main.roc".to_owned(), main_src.clone()),
                    (extra_name.clone(), extra_src.clone()),
                ],
                seed,
                native,
            };
            prop_assert!(validate_spec(&valid).is_ok());

            let empty = CompileSpec { files: vec![], seed, native };
            prop_assert!(validate_spec(&empty).is_err());

            let wrong_first = CompileSpec {
                files: vec![(extra_name.clone(), extra_src.clone())],
                seed,
                native,
            };
            prop_assert!(validate_spec(&wrong_first).is_err());

            let dup = CompileSpec {
                files: vec![
                    ("main.roc".to_owned(), main_src.clone()),
                    (extra_name.clone(), extra_src.clone()),
                    (extra_name, extra_src),
                ],
                seed,
                native,
            };
            prop_assert!(validate_spec(&dup).is_err());

            let dot_name = CompileSpec {
                files: vec![
                    ("main.roc".to_owned(), main_src.clone()),
                    (".hidden.roc".to_owned(), "x".to_owned()),
                ],
                seed,
                native,
            };
            prop_assert!(validate_spec(&dot_name).is_err());

            let slash_name = CompileSpec {
                files: vec![
                    ("main.roc".to_owned(), main_src),
                    ("sub/mod.roc".to_owned(), "x".to_owned()),
                ],
                seed,
                native,
            };
            prop_assert!(validate_spec(&slash_name).is_err());
        }

        #[test]
        fn prop_check_imports_blocks_ungranted_platform_modules_and_allows_granted_or_wildcard(
            module in "[A-Z][a-zA-Z0-9]{1,12}",
            other in "[A-Z][a-zA-Z0-9]{1,12}",
            spaces in "[ \t]{1,4}",
        ) {
            prop_assume!(module != other);
            let spec = CompileSpec {
                files: vec![("main.roc".to_owned(), format!("import{spaces}pf.{module}"))],
                seed: 1,
                native: false,
            };
            let modules = vec![module.clone()];

            prop_assert!(check_imports(&spec, &modules, &[]).is_err());
            prop_assert!(check_imports(&spec, &modules, &[other]).is_err());
            prop_assert!(check_imports(&spec, &modules, &[module.clone()]).is_ok());
            prop_assert!(check_imports(&spec, &modules, &["*".to_owned()]).is_ok());
            prop_assert!(check_imports(&spec, &[], &[]).is_ok());
        }
    }
}
