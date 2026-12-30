//! Step 0 — the TigerBeetle test harness.
//!
//! A throwaway single-replica TigerBeetle dev cluster the PoC test
//! suite can start and stop, sanctioned for the PoC by the cluster
//! topology investigation (`doc/2026-10-29T11-57-00Z_investigation_tigerbeetle_cluster_topology`:
//! "A separate throwaway 3-replica (or single-replica) dev cluster for
//! the PoC is fine"). It holds no real value and is deleted, never
//! migrated.
//!
//! The binary is pinned: [`TIGERBEETLE_PINNED_VERSION`] is verified
//! against `tigerbeetle version` output before a cluster starts, so a
//! developer-machine-only or drifted binary fails loudly instead of
//! silently testing against the wrong release. Acquisition is either
//! the release zip (URL pattern below, the one the TigerBeetle
//! upgrading docs use) or a nix-provided binary — in both cases the
//! path is supplied via `TIGERBEETLE_POC_BINARY` or `PATH`.

use std::fs;
use std::net::TcpStream;
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use anyhow::{Context, Result, bail};

/// The pinned TigerBeetle release for the PoC harness (latest release
/// at the time of pinning, verified via the GitHub releases API).
pub const TIGERBEETLE_PINNED_VERSION: &str = "0.17.9";

/// Release-zip URL for the pinned version on x86_64 Linux (asset
/// naming follows the TigerBeetle upgrading documentation).
pub const TIGERBEETLE_RELEASE_ZIP: &str = "https://github.com/tigerbeetle/tigerbeetle/releases/download/0.17.9/tigerbeetle-x86_64-linux.zip";

/// Environment variable naming an explicit binary path.
pub const BINARY_ENV: &str = "TIGERBEETLE_POC_BINARY";

/// Resolve the harness binary: `$TIGERBEETLE_POC_BINARY`, else
/// `tigerbeetle` on `PATH`.
pub fn binary_path() -> PathBuf {
    std::env::var_os(BINARY_ENV)
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("tigerbeetle"))
}

/// Verify the resolved binary reports the pinned version.
pub fn verify_pinned_version(binary: &PathBuf) -> Result<()> {
    let output = Command::new(binary)
        .arg("version")
        .output()
        .with_context(|| format!("running {} version", binary.display()))?;
    let text = String::from_utf8_lossy(&output.stdout);
    let reported_version = text
        .lines()
        .next()
        .and_then(|line| line.trim().strip_prefix("TigerBeetle version "));
    // The pinned release binary reports its version with a build
    // suffix (e.g. "0.17.9+cc1c06a"); accept the exact pin or the pin
    // plus build metadata, nothing else.
    let version_matches = reported_version.is_some_and(|reported| {
        reported == TIGERBEETLE_PINNED_VERSION
            || reported
                .strip_prefix(TIGERBEETLE_PINNED_VERSION)
                .is_some_and(|suffix| suffix.starts_with('+'))
    });
    // The failure legs stay distinct (#25138): a spawn failure is
    // reported by the `with_context` above, a non-zero exit is
    // reported here as an execution failure, and only a clean exit
    // with unexpected output is a version mismatch. Collapsing them
    // into one message hid which leg a flaky runner tripped.
    if !output.status.success() {
        bail!(
            "tigerbeetle binary at {} exited with {} on `version` (stderr: {:?})",
            binary.display(),
            output.status,
            String::from_utf8_lossy(&output.stderr).trim()
        );
    }
    if !version_matches {
        bail!(
            "tigerbeetle binary at {} reports {:?}, expected exact pinned version {} \
             (acquire it from {})",
            binary.display(),
            text.trim(),
            TIGERBEETLE_PINNED_VERSION,
            TIGERBEETLE_RELEASE_ZIP
        );
    }
    Ok(())
}

/// A running throwaway single-replica cluster. Killed and deleted on drop.
pub struct TestCluster {
    dir: PathBuf,
    child: Option<Child>,
    /// The `host:port` address clients should connect to.
    pub address: String,
}

impl TestCluster {
    /// Format a fresh data file and start one replica on a loopback
    /// port. `port` is chosen by the caller (tests use distinct ports).
    pub fn start(port: u16) -> Result<Self> {
        let binary = binary_path();
        verify_pinned_version(&binary)?;
        let dir =
            std::env::temp_dir().join(format!("id-currency-poc-tb-{}-{port}", std::process::id()));
        if dir.exists() {
            fs::remove_dir_all(&dir)?;
        }
        fs::create_dir_all(&dir)?;
        let data_file = dir.join("0_0.tigerbeetle");
        let format = Command::new(&binary)
            .args(["format", "--cluster=0", "--replica=0", "--replica-count=1"])
            .arg(&data_file)
            .output()
            .context("tigerbeetle format")?;
        if !format.status.success() {
            bail!(
                "tigerbeetle format failed: {}",
                String::from_utf8_lossy(&format.stderr)
            );
        }
        let address = format!("127.0.0.1:{port}");
        let child = Command::new(&binary)
            .arg("start")
            .arg(format!("--addresses={address}"))
            .arg(&data_file)
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .context("tigerbeetle start")?;
        let mut cluster = Self {
            dir,
            child: Some(child),
            address,
        };
        cluster.wait_ready(Duration::from_secs(30))?;
        Ok(cluster)
    }

    fn wait_ready(&mut self, timeout: Duration) -> Result<()> {
        let deadline = Instant::now() + timeout;
        loop {
            if let Ok(_stream) = TcpStream::connect(&self.address) {
                // A successful TCP connect is the readiness signal.
                // The replica sends no unsolicited bytes, so any read
                // here would block unboundedly and defeat the deadline
                // this loop is supposed to enforce.
                return Ok(());
            }
            if Instant::now() > deadline {
                bail!(
                    "tigerbeetle replica at {} did not become ready",
                    self.address
                );
            }
            std::thread::sleep(Duration::from_millis(100));
        }
    }

    /// Stop the replica (the data directory is removed on drop).
    pub fn stop(&mut self) {
        if let Some(mut child) = self.child.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

impl Drop for TestCluster {
    fn drop(&mut self) {
        self.stop();
        let _ = fs::remove_dir_all(&self.dir);
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    #[cfg(unix)]
    fn stub_binary(version_output: &str, exit_code: i32) -> (tempfile::TempDir, PathBuf) {
        use std::os::unix::fs::symlink;

        let dir = tempfile::tempdir().expect("temporary directory");
        fs::write(dir.path().join("version-output"), version_output).expect("write output");
        fs::write(dir.path().join("exit-status"), format!("{exit_code}\n")).expect("write status");
        let fixture = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("tests/fixtures/tigerbeetle-version-stub.sh");
        let binary = dir.path().join("tigerbeetle");
        // A static script avoids executing a file just opened with write
        // access in this parallel test process. The per-test inputs stay
        // isolated, and the verifier still executes a real version command.
        symlink(fixture, &binary).expect("link read-only fixture executable");
        (dir, binary)
    }

    /// Assert acceptance with the underlying error in the failure
    /// message (#25138): a bare `assert!(... .is_ok())` discarded the
    /// error, so a one-off runner failure could not be attributed to
    /// the spawn, exit-status, or version-parse leg.
    #[cfg(unix)]
    #[expect(clippy::panic)]
    fn assert_accepted(binary: &PathBuf) {
        verify_pinned_version(binary)
            .unwrap_or_else(|err| panic!("expected the pinned version to verify: {err:#}"));
    }

    #[cfg(unix)]
    #[test]
    fn accepts_exact_reported_version() {
        let (_dir, binary) = stub_binary("TigerBeetle version 0.17.9\n", 0);

        assert_accepted(&binary);
    }

    #[cfg(unix)]
    #[test]
    fn accepts_pinned_version_with_build_suffix() {
        // The real 0.17.9 release binary reports "0.17.9+cc1c06a".
        let (_dir, binary) = stub_binary("TigerBeetle version 0.17.9+cc1c06a\n", 0);

        assert_accepted(&binary);
    }

    /// The failure legs are distinguishable from the error text
    /// alone (#25138): spawn failure, non-zero exit, and version
    /// mismatch each name their leg.
    #[cfg(unix)]
    #[test]
    fn version_failure_legs_are_distinguishable() {
        // Spawn failure: the binary does not exist.
        let missing = PathBuf::from("/nonexistent/tigerbeetle");
        let err = verify_pinned_version(&missing).unwrap_err();
        assert!(
            format!("{err:#}").contains("running"),
            "spawn leg should name the run attempt: {err:#}"
        );
        // Non-zero exit with a matching version: execution leg.
        let (_dir, binary) = stub_binary("TigerBeetle version 0.17.9\n", 1);
        let err = verify_pinned_version(&binary).unwrap_err();
        assert!(
            format!("{err:#}").contains("exited with"),
            "exit leg should name the status: {err:#}"
        );
        // Clean exit with the wrong version: mismatch leg.
        let (_dir, binary) = stub_binary("TigerBeetle version 0.16.0\n", 0);
        let err = verify_pinned_version(&binary).unwrap_err();
        assert!(
            format!("{err:#}").contains("expected exact pinned version"),
            "mismatch leg should name the expectation: {err:#}"
        );
    }

    #[cfg(unix)]
    #[test]
    fn rejects_nonexact_reported_versions() {
        for output in [
            "TigerBeetle version 0.17.99\n",
            "TigerBeetle version 0.17.90\n",
            "TigerBeetle version 0.17.9x\n",
            "TigerBeetle version 0.16.0\n",
            "TigerBeetle build deadbee0.17.9custom\n",
        ] {
            let (_dir, binary) = stub_binary(output, 0);

            assert!(
                verify_pinned_version(&binary).is_err(),
                "should reject version output {output:?}"
            );
        }
    }

    #[cfg(unix)]
    #[test]
    fn rejects_nonzero_version_command_even_when_version_matches() {
        let (_dir, binary) = stub_binary("TigerBeetle version 0.17.9\n", 1);

        assert!(verify_pinned_version(&binary).is_err());
    }

    /// Step-0 smoke test: the pinned binary formats and starts a
    /// single-replica cluster and stops cleanly. Ignored by default —
    /// it needs the pinned TigerBeetle binary (see module docs).
    /// Run with: `cargo test -p id currency_poc -- --ignored`
    #[test]
    #[ignore = "requires the pinned tigerbeetle binary (TIGERBEETLE_POC_BINARY or PATH)"]
    fn cluster_starts_and_stops() {
        let mut cluster = TestCluster::start(30011).expect("cluster should start");
        assert!(cluster.address.starts_with("127.0.0.1:"));
        cluster.stop();
    }
}
