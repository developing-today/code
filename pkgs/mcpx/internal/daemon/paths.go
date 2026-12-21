// Package daemon owns the MCP server pools and serves the local HTTP API that
// the CLI and generated script clients talk to.
package daemon

import (
	"crypto/sha256"
	"encoding/hex"
	"encoding/json"
	"errors"
	"fmt"
	"os"
	"path/filepath"
	"strings"
	"syscall"

	"github.com/developing-today/code/pkgs/mcpx/internal/homeutil"
)

// Paths resolves the on-disk locations mcpx uses.
type Paths struct {
	State  string
	Cache  string
	Socket string
	Info   string
}

func firstNonEmpty(v ...string) string {
	for _, s := range v {
		if s != "" {
			return s
		}
	}
	return ""
}

// ResolvePaths returns XDG-correct locations, honouring MCPX_STATE_DIR and
// MCPX_CACHE_DIR for tests and sandboxes.
func ResolvePaths() Paths {
	// Home-resolution contract (issues #5762 / #5763): the home
	// candidate exists only for a non-empty HOME. The old
	// discarded-error join turned a missing HOME into the relative
	// path ".local/state/mcpx" - a CWD substitute directory.
	homeState, homeCache := "", ""
	if home, err := homeutil.Home(); err == nil {
		homeState = filepath.Join(home, ".local", "state", "mcpx")
		homeCache = filepath.Join(home, ".cache", "mcpx")
	}
	state := firstNonEmpty(
		os.Getenv("MCPX_STATE_DIR"),
		envJoin("XDG_STATE_HOME", "mcpx"),
		homeState,
	)
	cache := firstNonEmpty(
		os.Getenv("MCPX_CACHE_DIR"),
		envJoin("XDG_CACHE_HOME", "mcpx"),
		homeCache,
	)
	if state == "" || cache == "" {
		// No override named a directory and HOME cannot either:
		// fail loudly naming HOME instead of inventing one.
		_, err := homeutil.Home()
		panic(err)
	}
	return Paths{
		State:  state,
		Cache:  cache,
		Socket: socketPath(state, ""),
		Info:   filepath.Join(state, "daemon.json"),
	}
}

// PathsAt is ResolvePaths with the two directories supplied.
//
// ResolvePaths runs before any configuration file has been found, so it can
// only read the environment; that is why MCPX_STATE_DIR is read by name
// there. Once the settings are resolved the caller may know better -- a
// paths.state in a config file, or --paths-state -- and this is how it says
// so without a second copy of the socket-naming rule. An empty argument keeps
// what ResolvePaths worked out.
func PathsAt(state, cache string) Paths {
	p := ResolvePaths()
	if state != "" {
		p.State = state
		p.Socket = socketPath(state, "")
		p.Info = filepath.Join(state, "daemon.json")
	}
	if cache != "" {
		p.Cache = cache
	}
	return p
}

// ForConfig keys the daemon to a particular configuration.
//
// Two things fall out of this, both of which matter once more than one repo is
// in play. Different configs get different daemons automatically, so a project
// with its own .mcpx.json does not have to agree with the user-level one. And
// the key is the config *file set* (FingerprintConfig), not its contents, so
// editing a config keeps the same key and the same daemon: the edit is picked
// up by that daemon, which compares ContentFingerprint on every request and
// reap tick (Server.watchConfig in routes_settings.go) and reloads through
// Server.reloadConfig and Registry.Reload (reload.go). Keying on contents
// was removed on purpose (#56): a reloading daemon moved its own key and
// became unreachable.
func (p Paths) ForConfig(hash string) Paths {
	if hash == "" {
		return p
	}
	out := p
	out.Socket = socketPath(p.State, hash)
	out.Info = filepath.Join(p.State, "daemon-"+hash+".json")
	return out
}

// maxSocketPath is the portable ceiling for sun_path. macOS allows 104 bytes
// including the NUL; Linux allows 108. Staying under the smaller figure keeps
// behaviour identical on both.
const maxSocketPath = 100

// socketPath keeps the socket beside the state directory when it fits, and
// falls back to a short hashed name in the temp directory when the state path
// is too long for a unix socket. Deep XDG paths and Go's t.TempDir() both
// exceed the limit easily, and the failure mode is an opaque
// "bind: invalid argument", so this is worth handling rather than documenting.
//
// The computed path is a hint, not a contract (#1886): it is a pure function
// of the *calling* process's environment (TMPDIR, XDG_RUNTIME_DIR), so two
// processes can compute two different paths for the same daemon. Clients
// dial Paths.Resolve / Paths.ClientSocket, which prefer the daemon's own
// info record; the daemon binds Paths.BindSocket. MCPX_SOCKET is read at
// those connect/bind call sites only — never here — so answers computed
// about *other* keys (resolveDir, ListDaemons) cannot leak the caller's
// override as some other daemon's socket (#1886 step 6, collision 8).
//
// A symlink at the preferred path cannot fix the long-path case, and that
// is measured, not guessed (#1886, macOS 26.5.1): connect() through a short
// symlink to a bound socket works, but bind()/connect() check the length
// of the path handed to them *before* resolution, and the preferred path
// is over the limit by definition in exactly the case that relocates.
func socketPath(state, key string) string {
	name := "daemon.sock"
	if key != "" {
		name = "daemon-" + key + ".sock"
	}
	preferred := filepath.Join(state, name)
	if len(preferred) <= maxSocketPath {
		return preferred
	}
	raw := sha256.Sum256([]byte(state + "\x00" + key))
	sum := hex.EncodeToString(raw[:])[:16]

	// The fallback puts the socket in a private directory rather than
	// directly in a shared temp directory.
	//
	// A control socket at a predictable path in a world-writable directory
	// can be pre-created by anyone else on the machine, and then the CLI
	// sends daemon commands to whatever is listening there. The directory is
	// per-user and 0700, so the name being predictable stops mattering.
	if dir, err := privateRuntimeDir(); err == nil {
		short := filepath.Join(dir, "d-"+sum+".sock")
		if len(short) <= maxSocketPath {
			return short
		}
	}
	// Last resort, still inside a directory this user owns.
	return filepath.Join(os.TempDir(), "mcpx-"+sum+".sock")
}

// socketOverride is the MCPX_SOCKET value for this process, or "".
// Read only by the connect/bind call-site helpers below (#1886 step 6).
func socketOverride() string {
	return os.Getenv("MCPX_SOCKET")
}

// Resolve returns the socket a client should dial for this Paths' daemon:
// the info record's socket when a live record exists, and the computed
// path otherwise (#1886, Approach C). The record is the daemon's own
// statement of where it bound — the state path may have been too long for
// sun_path, moving the real socket to a private runtime directory keyed
// to the *daemon's* environment, which a recomputing client cannot
// reproduce from its own TMPDIR/XDG_RUNTIME_DIR.
//
// The fast path stays I/O-light for the common case (#79's startup
// budget): when the computed path is already a live socket, the record
// is not read at all. When there is no record — a daemon whose info
// file was deleted is still a daemon — the computed path is the answer.
// A present record wins even when its socket is not answering right
// now: liveness is the caller's separate question (resolveDir reports
// it as Running; a client learns it from the dial), and a record is
// never worse evidence than a path recomputed from the wrong
// environment.
func (p Paths) Resolve() string {
	computed := p.Socket
	if computed != "" && listening(computed) {
		return computed
	}
	if info, err := p.ReadInfo(); err == nil && info.Socket != "" {
		return info.Socket
	}
	return computed
}

// ClientSocket is the connect call site for MCPX_SOCKET (#1886 step 6):
// for a client connecting to *its own* daemon the precedence is
// MCPX_SOCKET > the info record > the computed path. (daemon.endpoint
// outranks all three and is handled before a socket client is built.)
// Answers about another key must use Resolve or the computed path, never
// this — the override names one daemon, for the process it was given to.
func (p Paths) ClientSocket() string {
	if s := socketOverride(); s != "" {
		return s
	}
	return p.Resolve()
}

// BindSocket is the bind call site for MCPX_SOCKET: a daemon started with
// the variable set binds the named socket. Everything else about the
// daemon — its info record included — then names that socket, because
// WriteInfo publishes the bound path.
func (p Paths) BindSocket() string {
	if s := socketOverride(); s != "" {
		return s
	}
	return p.Socket
}

// Relocated reports whether the socket moved away from the state
// directory because the preferred in-state path exceeded maxSocketPath,
// and what that preferred path was. The daemon logs it once at startup
// (#1886 step 4): an invisible relocation is how a live daemon reads as
// "not running" to a client looking in the state directory.
func (p Paths) Relocated() (string, bool) {
	name := "daemon.sock"
	if base := filepath.Base(p.Info); strings.HasPrefix(base, "daemon") && strings.HasSuffix(base, ".json") {
		name = strings.TrimSuffix(base, ".json") + ".sock"
	}
	preferred := filepath.Join(p.State, name)
	if len(preferred) <= maxSocketPath || p.Socket == preferred {
		return preferred, false
	}
	return preferred, true
}

// privateRuntimeDir returns a per-user directory only that user can enter.
//
// XDG_RUNTIME_DIR is already private where it exists. Elsewhere -- macOS
// among them -- a directory is created under the temp directory with the
// user id in its name, and its permissions are verified rather than assumed,
// because a directory that already exists may not be ours.
func privateRuntimeDir() (string, error) {
	if d := os.Getenv("XDG_RUNTIME_DIR"); d != "" {
		dir := filepath.Join(d, "mcpx")
		if err := os.MkdirAll(dir, 0o700); err == nil {
			return dir, nil
		}
	}
	dir := filepath.Join(os.TempDir(), fmt.Sprintf("mcpx-%d", os.Getuid()))
	if err := os.MkdirAll(dir, 0o700); err != nil {
		return "", err
	}
	info, err := os.Stat(dir)
	if err != nil {
		return "", err
	}
	if info.Mode().Perm() != 0o700 {
		// Pre-existing and more permissive than we would have made it.
		// Tightening is better than trusting, and an error if that fails.
		if err := os.Chmod(dir, 0o700); err != nil {
			return "", err
		}
	}
	return dir, nil
}

// FingerprintConfig derives the daemon key from every file that contributed.
//
// All of them matter, not just the nearest: two projects whose own config is
// byte-identical can still inherit different servers from different parents,
// and sharing a daemon between them would give one project the other's
// servers. Paths are what is hashed, so two identical files in different
// places stay separate.
//
// "Different places" means different files, not different spellings of one.
// Each path's *directory* is resolved through symlinks first: /tmp is a
// symlink to /private/tmp on macOS, and a process whose $PWD holds the
// unresolved form -- a shell, an editor, the opencode plugin -- otherwise
// computed a second key for the same file, reported no daemon running, and
// started another.
//
// The file's own link is deliberately NOT resolved (#368). A nix or
// home-manager config is a symlink whose target is content-addressed, so
// resolving it made the key follow the target: every content change moved
// the socket, the running daemon became unreachable, and the CLI started a
// second one, which the first then fought over the new socket name. The
// path the user names -- directory resolved, file name as given -- is the
// stable identity; content changes behind the link are the content
// fingerprint's and the watch stamp's job, not the key's.
//
// The *contents* used to be in the key as well, so that editing a config got
// a fresh daemon rather than a stale one. That stopped being a good trade the
// moment the daemon learned to reload: a daemon that reloads changes the
// contents of the files it was keyed by, which moves its own key, which makes
// it unreachable by the client that just edited it -- and, worse, hands the
// next command a *different* daemon that happens to match the new key with
// old servers loaded. That was observed: `mcpx servers remove` succeeded, the
// file was correct, and the next `mcpx servers list` showed the removed
// server, because it had found a daemon started two edits ago.
//
// So the key is the file set, and staleness is handled where it belongs: the
// daemon notices its files changed and re-reads them.
// keyPath is the identity a config path contributes to a fingerprint: its
// directory resolved through symlinks, its file name as given. See
// FingerprintConfig for why the file's own link is not resolved.
func keyPath(p string) string {
	dir := filepath.Dir(p)
	if real, err := filepath.EvalSymlinks(dir); err == nil {
		dir = real
	}
	return filepath.Join(dir, filepath.Base(p))
}

func FingerprintConfig(paths []string) string {
	h := sha256.New()
	for _, p := range paths {
		h.Write([]byte(keyPath(p)))
		h.Write([]byte{0})
	}
	return hex.EncodeToString(h.Sum(nil))[:12]
}

// ContentFingerprint hashes what the config files currently say.
//
// Not the daemon key -- that is the file set -- but the thing the daemon
// compares against to notice somebody edited one behind its back. The path
// hashed is the same keyPath the daemon key uses, so re-pointing a config
// symlink at identical content is not a content change, while different
// content behind the same link is.
func ContentFingerprint(paths []string) string {
	h := sha256.New()
	for _, p := range paths {
		h.Write([]byte(keyPath(p)))
		h.Write([]byte{0})
		if b, err := os.ReadFile(p); err == nil {
			h.Write(b)
		}
		h.Write([]byte{0})
	}
	return hex.EncodeToString(h.Sum(nil))[:12]
}

// DefaultStateDir is the state directory a daemon uses when nobody asked
// for another one: XDG_STATE_HOME/mcpx, or ~/.local/state/mcpx. It ignores
// MCPX_STATE_DIR and paths.state on purpose -- it is the one location every
// invocation can compute, which is what makes it usable as the place custom
// state directories mirror their daemon records into (#278).
func DefaultStateDir() string {
	return firstNonEmpty(
		envJoin("XDG_STATE_HOME", "mcpx"),
		filepath.Join(homeutil.MustHome(), ".local", "state", "mcpx"),
	)
}

// envStateDir is the state directory MCPX_STATE_DIR names, or "" when it
// is not set. ResolvePaths honours it before the XDG location, so a daemon
// whose state directory is this one is a default daemon -- the plain
// invocation's daemon -- not a custom-state one (#305).
func envStateDir() string {
	return os.Getenv("MCPX_STATE_DIR")
}

// DaemonSearchDirs is where `mcpx daemons` looks for daemon records: the
// caller's own state directory, plus the default one. A daemon started
// with its own state directory mirrors its record into the default
// directory (see WriteInfo), so the second entry is what makes the listing
// cover the whole machine rather than only the caller's directory.
//
// The MCPX_STATE_DIR directory is searched too (#305): it is where a plain
// invocation's daemon lives when the variable is set, and a caller whose
// own state came from a config file or a flag would otherwise never see
// that daemon, mirror or no mirror.
func DaemonSearchDirs(primary string) []string {
	out := []string{primary}
	for _, d := range []string{DefaultStateDir(), envStateDir()} {
		if d == "" {
			continue
		}
		seen := false
		for _, have := range out {
			if have == d {
				seen = true
				break
			}
		}
		if !seen {
			out = append(out, d)
		}
	}
	return out
}

// ProcessAlive reports whether pid names a process that is still
// running. Signal 0 probes without delivering anything; EPERM means the
// process is there but owned by somebody else, which is still alive. A
// zombie — a process that has exited but not been reaped — probes as
// present under signal 0 yet will never run again, so it reads as dead
// (#16312): where PID 1 does not reap orphans, a stopped daemon would
// otherwise read as alive forever.
func ProcessAlive(pid int) bool {
	if pid <= 0 {
		return false
	}
	proc, err := os.FindProcess(pid)
	if err != nil {
		return false
	}
	err = proc.Signal(syscall.Signal(0))
	if err != nil {
		return errors.Is(err, syscall.EPERM)
	}
	return !processExited(pid)
}

// PruneStale removes this state directory's daemon records whose process
// is gone, and returns what it removed. A daemon that exits cleanly
// removes its own record; one that is killed or crashes cannot, and
// without pruning its record is listed forever (#278). Records with no
// PID recorded are kept: there is nothing to check them against.
func (p Paths) PruneStale() []Info {
	entries, err := os.ReadDir(p.State)
	if err != nil {
		return nil
	}
	var out []Info
	for _, e := range entries {
		name := e.Name()
		if !strings.HasPrefix(name, "daemon") || !strings.HasSuffix(name, ".json") {
			continue
		}
		path := filepath.Join(p.State, name)
		b, err := os.ReadFile(path)
		if err != nil {
			continue
		}
		var i Info
		if json.Unmarshal(b, &i) != nil || i.PID == 0 || ProcessAlive(i.PID) {
			continue
		}
		if err := os.Remove(path); err == nil {
			out = append(out, i)
		}
	}
	return out
}

// mirrorInfoPath is where a daemon in a custom state directory also
// publishes its record: the default state directory, under a name keyed
// by its own directory so two custom directories cannot collide and a
// custom record cannot shadow the default directory's own daemon for the
// same configuration. Empty when this directory is the default one --
// the XDG location, or the MCPX_STATE_DIR location a plain invocation
// resolves to (#305). Mirroring the env-default daemon would leak a
// sandboxed daemon's record into the real default directory, where a
// non-sandboxed listing could see it and stop it.
func (p Paths) mirrorInfoPath() string {
	def := DefaultStateDir()
	if def == "" || p.State == "" || p.State == def || p.Info == "" {
		return ""
	}
	if env := envStateDir(); env != "" && p.State == env {
		return ""
	}
	sum := sha256.Sum256([]byte(p.State))
	return filepath.Join(def, "daemon-x"+hex.EncodeToString(sum[:])[:12]+"-"+filepath.Base(p.Info))
}

// RemoveInfo removes the daemon record, including its mirror in the
// default state directory when there is one.
//
// Ownership (#1886 step 3): a record that names another live process's
// pid is not this process's to remove. A daemon that lost its record to
// a second daemon for the same key (the old recomputed-path miss used to
// start those) must not delete the survivor's record on its way out.
// Records with no pid, an unreadable record, or this process's own pid
// are removed as before.
func (p Paths) RemoveInfo() {
	if p.Info != "" {
		removeInfoIfOwned(p.Info)
	}
	if m := p.mirrorInfoPath(); m != "" {
		removeInfoIfOwned(m)
	}
}

func removeInfoIfOwned(path string) {
	b, err := os.ReadFile(path)
	if err == nil {
		var i Info
		if json.Unmarshal(b, &i) == nil && i.PID > 0 && i.PID != os.Getpid() {
			return
		}
	}
	_ = os.Remove(path)
}

// ListDaemons returns the info records of every daemon in this state dir.
func (p Paths) ListDaemons() []Info {
	entries, err := os.ReadDir(p.State)
	if err != nil {
		return nil
	}
	var out []Info
	for _, e := range entries {
		name := e.Name()
		if !strings.HasPrefix(name, "daemon") || !strings.HasSuffix(name, ".json") {
			continue
		}
		b, err := os.ReadFile(filepath.Join(p.State, name))
		if err != nil {
			continue
		}
		var i Info
		if json.Unmarshal(b, &i) == nil && i.Socket != "" {
			out = append(out, i)
		}
	}
	return out
}

// envJoin is sub under the XDG base directory env names, or "" when the
// variable is unset, empty or relative. The XDG base-directory spec says a
// relative value is invalid and must be ignored, and the home-resolution
// contract (#5762, #11205) agrees: a relative override would put state
// under whatever directory the process happens to run in. The plugin's
// stateDir (plugin/core/daemon.ts) mirrors this.
func envJoin(env, sub string) string {
	if v := os.Getenv(env); v != "" && filepath.IsAbs(v) {
		return filepath.Join(v, sub)
	}
	return ""
}

// EnsureDirs creates the state, cache and socket directories.
func (p Paths) EnsureDirs() error {
	if err := os.MkdirAll(p.State, 0o700); err != nil {
		return err
	}
	if dir := filepath.Dir(p.Socket); dir != p.State {
		if err := os.MkdirAll(dir, 0o700); err != nil {
			return err
		}
	}
	return os.MkdirAll(p.Cache, 0o700)
}

// Info is the record a running daemon publishes for CLI discovery.
type Info struct {
	PID        int    `json:"pid"`
	Socket     string `json:"socket"`
	Endpoint   string `json:"endpoint"`
	ConfigPath string `json:"configPath"`
	// SchemaHash is the digest of the server definitions
	// (Registry.ConfigHash, from HashConfig) that invalidates the schema
	// cache. It is NOT the daemon key — the two digests shared the name
	// configHash until #1866, and readers coded around the collision.
	SchemaHash string `json:"schemaHash"`
	// DaemonKey is the config file-set fingerprint (FingerprintConfig)
	// that names this daemon's socket and info file — the value
	// /v1/resolve returns as its configHash.
	DaemonKey string `json:"daemonKey"`
	Version   string `json:"version"`
	StartedAt string `json:"startedAt"`
}

// WriteInfo publishes the daemon record atomically.
//
// A daemon in a custom state directory also mirrors the record into the
// default state directory (#278): `mcpx daemons` promises every daemon on
// the machine, and a listing that only reads the caller's own directory
// can never see it. The mirror is best-effort -- the primary record is
// authoritative, and a daemon must not fail to start because a listing
// convenience could not be written.
func (p Paths) WriteInfo(i Info) error {
	b, err := json.MarshalIndent(i, "", "  ")
	if err != nil {
		return err
	}
	tmp := p.Info + ".tmp"
	if err := os.WriteFile(tmp, b, 0o600); err != nil {
		return err
	}
	if err := os.Rename(tmp, p.Info); err != nil {
		return err
	}
	if m := p.mirrorInfoPath(); m != "" {
		if err := os.MkdirAll(filepath.Dir(m), 0o700); err == nil {
			mtmp := m + ".tmp"
			if os.WriteFile(mtmp, b, 0o600) == nil {
				_ = os.Rename(mtmp, m)
			}
		}
	}
	return nil
}

// ReadInfo loads the daemon record, if any.
func (p Paths) ReadInfo() (*Info, error) {
	b, err := os.ReadFile(p.Info)
	if err != nil {
		return nil, err
	}
	var i Info
	if err := json.Unmarshal(b, &i); err != nil {
		return nil, err
	}
	return &i, nil
}

// SchemaCachePath is the cache file for a given config fingerprint.
func (p Paths) SchemaCachePath(hash string) string {
	return filepath.Join(p.Cache, "schemas-"+hash+".json")
}

// HashConfig fingerprints the server definitions so a stale cache is never
// served after the config changes.
func HashConfig(b []byte) string {
	sum := sha256.Sum256(b)
	return hex.EncodeToString(sum[:])[:16]
}
