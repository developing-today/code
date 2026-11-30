package daemon_test

import (
	"encoding/json"
	"os"
	"os/exec"
	"path/filepath"
	"runtime"
	"strings"
	"testing"
	"time"

	"github.com/developing-today/code/pkgs/mcpx/internal/daemon"
)

func TestSocketStaysBesideStateWhenShort(t *testing.T) {
	t.Setenv("MCPX_SOCKET", "")
	t.Setenv("MCPX_STATE_DIR", "/tmp/s")
	t.Setenv("MCPX_CACHE_DIR", "/tmp/c")
	p := daemon.ResolvePaths()
	if p.Socket != filepath.Join("/tmp/s", "daemon.sock") {
		t.Fatalf("got %q", p.Socket)
	}
}

func TestSocketFallsBackWhenPathTooLongForSunPath(t *testing.T) {
	long := "/tmp/" + strings.Repeat("abcdefghij/", 12) + "state"
	t.Setenv("MCPX_SOCKET", "")
	t.Setenv("MCPX_STATE_DIR", long)
	t.Setenv("MCPX_CACHE_DIR", "/tmp/c")
	p := daemon.ResolvePaths()
	if strings.HasPrefix(p.Socket, long) {
		t.Fatalf("socket should not sit under an over-long state dir: %q", p.Socket)
	}
	if len(p.Socket) > 100 {
		t.Fatalf("fallback socket is still too long (%d bytes): %q", len(p.Socket), p.Socket)
	}
	// Recognisable as mcpx's, wherever it landed. On Linux XDG_RUNTIME_DIR
	// is set and the fallback goes to /run/user/<uid>/mcpx/; on macOS it goes
	// under the temp directory. Asserting one shape made this pass on the
	// machine it was written on and fail on the first Linux runner.
	if !strings.Contains(p.Socket, "mcpx") {
		t.Fatalf("fallback socket should be recognisable: %q", p.Socket)
	}
}

func TestTheFallbackSocketUsesXDGRuntimeDirWhenSet(t *testing.T) {
	// XDG_RUNTIME_DIR is already private to the user, which is exactly the
	// property the fallback needs.
	//
	// A short directory, deliberately. t.TempDir() on macOS is long enough
	// that the socket inside it exceeds the path limit too, and the code
	// then -- correctly -- falls through to the next candidate, which is not
	// what this test is about.
	dir, err := os.MkdirTemp("/tmp", "x")
	if err != nil {
		t.Fatal(err)
	}
	t.Cleanup(func() { _ = os.RemoveAll(dir) })
	long := "/tmp/" + strings.Repeat("abcdefghij/", 12) + "state"
	t.Setenv("XDG_RUNTIME_DIR", dir)
	t.Setenv("MCPX_SOCKET", "")
	t.Setenv("MCPX_STATE_DIR", long)
	t.Setenv("MCPX_CACHE_DIR", "/tmp/c")
	p := daemon.ResolvePaths()
	if !strings.HasPrefix(p.Socket, dir) {
		t.Errorf("with XDG_RUNTIME_DIR set, the socket should be under it: %q", p.Socket)
	}
}

func TestDistinctStateDirsGetDistinctSockets(t *testing.T) {
	long := func(n string) string {
		return "/tmp/" + strings.Repeat("abcdefghij/", 12) + n
	}
	t.Setenv("MCPX_SOCKET", "")
	t.Setenv("MCPX_CACHE_DIR", "/tmp/c")

	t.Setenv("MCPX_STATE_DIR", long("one"))
	a := daemon.ResolvePaths().Socket
	t.Setenv("MCPX_STATE_DIR", long("two"))
	b := daemon.ResolvePaths().Socket
	if a == b {
		t.Fatalf("two installations collapsed onto one socket: %q", a)
	}
}

func TestExplicitSocketOverrideWins(t *testing.T) {
	// #1886 step 6: MCPX_SOCKET is read at the connect/bind call sites,
	// not inside the computed path — so the computed path stays the
	// computed path (answers about other keys use it), while a client
	// connecting to its own daemon and a daemon binding both honour
	// the override.
	t.Setenv("MCPX_SOCKET", "/tmp/explicit.sock")
	t.Setenv("MCPX_STATE_DIR", "/tmp/s")
	p := daemon.ResolvePaths()
	if p.Socket == "/tmp/explicit.sock" {
		t.Fatalf("computed path leaked the override: %q", p.Socket)
	}
	if got := p.ClientSocket(); got != "/tmp/explicit.sock" {
		t.Fatalf("ClientSocket got %q", got)
	}
	if got := p.BindSocket(); got != "/tmp/explicit.sock" {
		t.Fatalf("BindSocket got %q", got)
	}
	if got := p.Resolve(); got == "/tmp/explicit.sock" {
		t.Fatalf("Resolve (other-key answer) leaked the override: %q", got)
	}
}

func TestHashConfigIsStableAndDiscriminating(t *testing.T) {
	a := daemon.HashConfig([]byte(`{"a":1}`))
	b := daemon.HashConfig([]byte(`{"a":1}`))
	c := daemon.HashConfig([]byte(`{"a":2}`))
	if a != b {
		t.Fatal("hash is not stable")
	}
	if a == c {
		t.Fatal("hash does not discriminate")
	}
	if len(a) != 16 {
		t.Fatalf("unexpected hash length %d", len(a))
	}
}

func TestOneConfigReachedThroughASymlinkIsOneDaemon(t *testing.T) {
	// /tmp -> /private/tmp on macOS made the same file two daemons, depending
	// only on how the caller's working directory happened to be spelled.
	real := t.TempDir()
	cfg := filepath.Join(real, ".mcpx.json")
	if err := os.WriteFile(cfg, []byte(`{"mcpServers":{}}`), 0o644); err != nil {
		t.Fatal(err)
	}
	link := filepath.Join(t.TempDir(), "via-link")
	if err := os.Symlink(real, link); err != nil {
		t.Fatal(err)
	}
	a := daemon.FingerprintConfig([]string{cfg})
	b := daemon.FingerprintConfig([]string{filepath.Join(link, ".mcpx.json")})
	if a != b {
		t.Errorf("one file, two keys: %s vs %s", a, b)
	}

	// And two genuinely different files with identical contents stay apart.
	other := filepath.Join(t.TempDir(), ".mcpx.json")
	if err := os.WriteFile(other, []byte(`{"mcpServers":{}}`), 0o644); err != nil {
		t.Fatal(err)
	}
	if daemon.FingerprintConfig([]string{other}) == a {
		t.Error("identical contents in different places must not share a daemon")
	}
}

func TestAConfigBehindARepointedSymlinkKeepsItsDaemon(t *testing.T) {
	// A nix/home-manager config is a symlink whose target is
	// content-addressed: every content change re-points the link at a new
	// store path. Resolving the file's own link made the daemon key follow
	// the target (#368), so each edit moved the socket, the running daemon
	// became unreachable, and a second daemon was started.
	t.Setenv("MCPX_SOCKET", "")
	dir := t.TempDir()
	genA := filepath.Join(t.TempDir(), "config.json")
	genB := filepath.Join(t.TempDir(), "config.json")
	for p, body := range map[string]string{
		genA: `{"mcpServers":{}}`,
		genB: `{"mcpServers":{"added":{"command":"x"}}}`,
	} {
		if err := os.WriteFile(p, []byte(body), 0o644); err != nil {
			t.Fatal(err)
		}
	}
	cfg := filepath.Join(dir, "config.json")
	repoint := func(target string) {
		t.Helper()
		_ = os.Remove(cfg)
		if err := os.Symlink(target, cfg); err != nil {
			t.Fatal(err)
		}
	}
	base := daemon.Paths{State: "/tmp/s"}

	repoint(genA)
	before := daemon.FingerprintConfig([]string{cfg})
	beforeContent := daemon.ContentFingerprint([]string{cfg})
	repoint(genB)
	after := daemon.FingerprintConfig([]string{cfg})
	if before != after {
		t.Errorf("re-pointing the config symlink moved the daemon key: %s vs %s", before, after)
	}
	if base.ForConfig(before) != base.ForConfig(after) {
		t.Errorf("re-pointing the config symlink moved the daemon socket/info paths")
	}
	// The content fingerprint is what notices the new content behind the
	// same key, so it must still change.
	if daemon.ContentFingerprint([]string{cfg}) == beforeContent {
		t.Error("content fingerprint did not change when the re-pointed link's content changed")
	}

	// A re-point at identical content (a rebuild that changed nothing)
	// must not look like a content change either.
	genC := filepath.Join(t.TempDir(), "config.json")
	if err := os.WriteFile(genC, []byte(`{"mcpServers":{}}`), 0o644); err != nil {
		t.Fatal(err)
	}
	repoint(genC)
	if got := daemon.ContentFingerprint([]string{cfg}); got != beforeContent {
		t.Errorf("re-pointing at identical content changed the content fingerprint: %s vs %s", got, beforeContent)
	}
}

// ForConfig's key is the config file set, and both halves of that are
// load-bearing (#183). Stable across an edit is why a daemon that reloads stays
// reachable by the client that edited it (#56); unstable across the set is why
// two projects get two daemons.
func TestTheDaemonKeyIsTheFileSetNotTheContents(t *testing.T) {
	t.Setenv("MCPX_SOCKET", "")
	base := daemon.Paths{State: "/tmp/s"}
	dir := t.TempDir()
	cfg := filepath.Join(dir, ".mcpx.json")
	write := func(p, body string) {
		t.Helper()
		if err := os.WriteFile(p, []byte(body), 0o644); err != nil {
			t.Fatal(err)
		}
	}
	keyed := func(files ...string) daemon.Paths {
		return base.ForConfig(daemon.FingerprintConfig(files))
	}

	write(cfg, `{"mcpServers":{}}`)
	before := keyed(cfg)
	write(cfg, `{"mcpServers":{"added":{"command":"x"}}}`)
	after := keyed(cfg)
	if before != after {
		t.Errorf("editing a config moved the daemon's key, so the daemon that "+
			"reloads it becomes unreachable:\n  before %+v\n  after  %+v", before, after)
	}

	parent := filepath.Join(t.TempDir(), "mcpx.json")
	write(parent, `{"mcpServers":{}}`)
	if chained := keyed(cfg, parent); chained == after {
		t.Errorf("adding a file to the chain kept the key; two file sets would share a daemon: %+v", chained)
	}
	other := filepath.Join(t.TempDir(), ".mcpx.json")
	write(other, `{"mcpServers":{"added":{"command":"x"}}}`)
	if elsewhere := keyed(other); elsewhere == after {
		t.Errorf("a different path with the same contents kept the key: %+v", elsewhere)
	}
}

// deadPID returns the pid of a process that has exited and been reaped, so
// nothing can be listening on its behalf any more.
func deadPID(t *testing.T) int {
	t.Helper()
	cmd := exec.Command("true")
	if err := cmd.Start(); err != nil {
		t.Fatal(err)
	}
	pid := cmd.Process.Pid
	if err := cmd.Wait(); err != nil {
		t.Fatal(err)
	}
	return pid
}

func writeInfoFile(t *testing.T, dir, name string, info daemon.Info) {
	t.Helper()
	b, err := json.Marshal(info)
	if err != nil {
		t.Fatal(err)
	}
	if err := os.WriteFile(filepath.Join(dir, name), b, 0o600); err != nil {
		t.Fatal(err)
	}
}

func TestProcessAlive(t *testing.T) {
	if !daemon.ProcessAlive(os.Getpid()) {
		t.Error("this process should be alive")
	}
	if daemon.ProcessAlive(deadPID(t)) {
		t.Error("a reaped process should not be alive")
	}
	if daemon.ProcessAlive(0) || daemon.ProcessAlive(-1) {
		t.Error("a non-positive pid is never a live daemon")
	}
}

// #16312: a process that has exited but not been reaped is a zombie, and
// a signal-0 probe reads it as alive forever in a container whose PID 1
// does not reap orphans — a stopped daemon then reads as alive past every
// caller's bound. ProcessAlive must read a zombie as dead.
//
// Oracle: the test owns the process's lifecycle. A started child is
// alive; once killed it is a zombie until Wait reaps it, and ProcessAlive
// must turn false at that middle step, not only after the reap. Platforms
// other than linux and darwin have no sound zombie probe (processExited
// falls back to signal 0 there), so the middle step is only asserted
// where the probe exists.
func TestProcessAliveReadsAZombieAsDead(t *testing.T) {
	if runtime.GOOS != "linux" && runtime.GOOS != "darwin" {
		t.Skip("no zombie probe on this platform")
	}
	cmd := exec.Command("sleep", "60")
	if err := cmd.Start(); err != nil {
		t.Fatal(err)
	}
	pid := cmd.Process.Pid
	t.Cleanup(func() { _ = cmd.Process.Kill(); _ = cmd.Wait() })

	if !daemon.ProcessAlive(pid) {
		t.Fatalf("ProcessAlive(%d) reports a running child as dead", pid)
	}
	if err := cmd.Process.Kill(); err != nil {
		t.Fatal(err)
	}
	deadline := time.Now().Add(5 * time.Second)
	for daemon.ProcessAlive(pid) {
		if time.Now().After(deadline) {
			t.Fatalf("ProcessAlive(%d) reports a killed, unreaped child (a zombie) as alive", pid)
		}
		time.Sleep(50 * time.Millisecond)
	}
	if err := cmd.Wait(); err == nil {
		t.Fatal("a killed child should report a non-nil wait status")
	}
	if daemon.ProcessAlive(pid) {
		t.Fatalf("ProcessAlive(%d) reports a reaped child as alive", pid)
	}
}

// #278: a daemon that was killed leaves its record behind, and the record
// was listed forever with RUNNING false.
func TestPruneStaleRemovesRecordsWhoseProcessIsGone(t *testing.T) {
	dir := t.TempDir()
	dead := deadPID(t)
	writeInfoFile(t, dir, "daemon-dead.json", daemon.Info{
		PID: dead, Socket: filepath.Join(dir, "daemon-dead.sock"),
		ConfigPath: "/dead/.mcpx.json",
	})
	writeInfoFile(t, dir, "daemon-live.json", daemon.Info{
		PID: os.Getpid(), Socket: filepath.Join(dir, "daemon-live.sock"),
		ConfigPath: "/live/.mcpx.json",
	})
	// A record with no pid has nothing to check against and is kept.
	writeInfoFile(t, dir, "daemon-nopid.json", daemon.Info{
		Socket: filepath.Join(dir, "daemon-nopid.sock"),
	})

	p := daemon.Paths{State: dir}
	pruned := p.PruneStale()
	if len(pruned) != 1 || pruned[0].PID != dead {
		t.Fatalf("pruned = %+v, want only pid %d", pruned, dead)
	}
	if _, err := os.Stat(filepath.Join(dir, "daemon-dead.json")); !os.IsNotExist(err) {
		t.Errorf("dead record should be removed from disk: %v", err)
	}
	got := p.ListDaemons()
	if len(got) != 2 {
		t.Fatalf("ListDaemons after prune = %d records, want the live and pid-less ones", len(got))
	}
}

// #278: a daemon started with its own state directory never appeared in
// `mcpx daemons`, whose help promises every daemon on the machine. It
// mirrors its record into the default state directory, which the listing
// searches as well.
func TestWriteInfoMirrorsIntoTheDefaultStateDir(t *testing.T) {
	xdg := t.TempDir()
	t.Setenv("XDG_STATE_HOME", xdg)
	t.Setenv("MCPX_STATE_DIR", "")
	def := daemon.DefaultStateDir()
	if def != filepath.Join(xdg, "mcpx") {
		t.Fatalf("DefaultStateDir = %q, want the XDG location", def)
	}
	custom := t.TempDir()
	p := daemon.Paths{State: custom, Info: filepath.Join(custom, "daemon-abc.json")}
	info := daemon.Info{
		PID: os.Getpid(), Socket: filepath.Join(custom, "daemon-abc.sock"),
		ConfigPath: "/proj/.mcpx.json",
	}
	if err := p.WriteInfo(info); err != nil {
		t.Fatal(err)
	}
	got := daemon.Paths{State: def}.ListDaemons()
	if len(got) != 1 || got[0].Socket != info.Socket {
		t.Fatalf("default dir listing = %+v, want the mirrored record", got)
	}
	if dirs := daemon.DaemonSearchDirs(custom); len(dirs) != 2 || dirs[0] != custom || dirs[1] != def {
		t.Errorf("DaemonSearchDirs(custom) = %v, want [custom default]", dirs)
	}
	if dirs := daemon.DaemonSearchDirs(def); len(dirs) != 1 {
		t.Errorf("DaemonSearchDirs(default) = %v, want no duplicate", dirs)
	}

	p.RemoveInfo()
	if _, err := os.Stat(p.Info); !os.IsNotExist(err) {
		t.Errorf("primary record should be removed: %v", err)
	}
	remaining := daemon.Paths{State: def}.ListDaemons()
	if len(remaining) != 0 {
		t.Errorf("mirror should be removed too, still listed: %+v", remaining)
	}
}

// #305: MCPX_STATE_DIR is the first override ResolvePaths honours, so the
// daemon a plain invocation talks to lives there -- but DaemonSearchDirs
// only ever searched the caller's directory and the XDG default, so a
// listing from a custom state directory missed it entirely.
func TestDaemonSearchDirsIncludesTheEnvStateDir(t *testing.T) {
	xdg := t.TempDir()
	t.Setenv("XDG_STATE_HOME", xdg)
	envDir := t.TempDir()
	t.Setenv("MCPX_STATE_DIR", envDir)
	def := daemon.DefaultStateDir()
	custom := t.TempDir()

	dirs := daemon.DaemonSearchDirs(custom)
	want := map[string]bool{custom: true, def: true, envDir: true}
	if len(dirs) != len(want) {
		t.Fatalf("DaemonSearchDirs(custom) = %v, want exactly %v", dirs, want)
	}
	for _, d := range dirs {
		if !want[d] {
			t.Errorf("DaemonSearchDirs(custom) has unexpected %q in %v", d, dirs)
		}
		delete(want, d)
	}
	if len(want) != 0 {
		t.Errorf("DaemonSearchDirs(custom) = %v, missing %v", dirs, want)
	}
	// The env directory as the primary is not duplicated.
	if dirs := daemon.DaemonSearchDirs(envDir); len(dirs) != 2 {
		t.Errorf("DaemonSearchDirs(env) = %v, want [env default] with no duplicate", dirs)
	}
}

// #305: a daemon whose state directory is MCPX_STATE_DIR is the default
// daemon, not a custom-state one, so it must not mirror its record into
// the XDG default directory -- that leak made a sandboxed daemon visible
// to (and stoppable by) a non-sandboxed `mcpx daemons` / `stop --all`.
// A genuinely custom directory still mirrors, env set or not.
func TestWriteInfoDoesNotMirrorTheEnvDefaultDaemon(t *testing.T) {
	xdg := t.TempDir()
	t.Setenv("XDG_STATE_HOME", xdg)
	envDir := t.TempDir()
	t.Setenv("MCPX_STATE_DIR", envDir)
	def := daemon.DefaultStateDir()

	p := daemon.Paths{State: envDir, Info: filepath.Join(envDir, "daemon.json")}
	info := daemon.Info{
		PID: os.Getpid(), Socket: filepath.Join(envDir, "daemon.sock"),
		ConfigPath: "/proj/.mcpx.json",
	}
	if err := p.WriteInfo(info); err != nil {
		t.Fatal(err)
	}
	envPaths := daemon.Paths{State: envDir}
	if got := envPaths.ListDaemons(); len(got) != 1 {
		t.Fatalf("env dir listing = %+v, want the primary record", got)
	}
	defPaths := daemon.Paths{State: def}
	if got := defPaths.ListDaemons(); len(got) != 0 {
		t.Fatalf("env-default daemon leaked a mirror into the default dir: %+v", got)
	}
	p.RemoveInfo()
	if _, err := os.Stat(p.Info); !os.IsNotExist(err) {
		t.Errorf("primary record should be removed: %v", err)
	}

	custom := t.TempDir()
	cp := daemon.Paths{State: custom, Info: filepath.Join(custom, "daemon-abc.json")}
	cinfo := daemon.Info{
		PID: os.Getpid(), Socket: filepath.Join(custom, "daemon-abc.sock"),
		ConfigPath: "/other/.mcpx.json",
	}
	if err := cp.WriteInfo(cinfo); err != nil {
		t.Fatal(err)
	}
	if got := defPaths.ListDaemons(); len(got) != 1 || got[0].Socket != cinfo.Socket {
		t.Errorf("custom daemon should still mirror with MCPX_STATE_DIR set, default listing = %+v", got)
	}
	cp.RemoveInfo()
}

// #1866: the info file's two digests have distinct names. The schema-cache
// digest is "schemaHash"; the daemon key (the /v1/resolve configHash) is
// "daemonKey". Neither may appear under the old shared "configHash" name.
func TestInfoFileNamesBothDigests(t *testing.T) {
	// WriteInfo mirrors custom-state records into the XDG default state dir.
	t.Setenv("XDG_STATE_HOME", t.TempDir())
	dir := t.TempDir()
	paths := daemon.Paths{State: dir, Cache: dir, Info: filepath.Join(dir, "daemon-k.json")}
	want := daemon.Info{
		PID: 42, Socket: "/tmp/sock", Endpoint: "http://127.0.0.1:1",
		ConfigPath: "/proj/.mcpx.json",
		SchemaHash: "schema-digest", DaemonKey: "daemon-key",
		Version: "test", StartedAt: "2026-10-29T00:00:00Z",
	}
	if err := paths.WriteInfo(want); err != nil {
		t.Fatal(err)
	}
	b, err := os.ReadFile(paths.Info)
	if err != nil {
		t.Fatal(err)
	}
	var raw map[string]any
	if err := json.Unmarshal(b, &raw); err != nil {
		t.Fatal(err)
	}
	if _, ok := raw["configHash"]; ok {
		t.Fatalf("info file still carries the ambiguous configHash field: %s", b)
	}
	if raw["schemaHash"] != "schema-digest" || raw["daemonKey"] != "daemon-key" {
		t.Fatalf("info file digests = schemaHash %v, daemonKey %v", raw["schemaHash"], raw["daemonKey"])
	}
	got, err := paths.ReadInfo()
	if err != nil {
		t.Fatal(err)
	}
	if got.SchemaHash != want.SchemaHash || got.DaemonKey != want.DaemonKey {
		t.Fatalf("round trip = %+v, want schemaHash/daemonKey preserved", got)
	}
}

// #11205: a relative XDG_STATE_HOME is ignored, as the XDG spec requires,
// rather than resolving state against the working directory. The plugin's
// stateDir makes the same choice, so both sides find the same daemon.
func TestDefaultStateDirIgnoresARelativeXDGStateHome(t *testing.T) {
	home := t.TempDir()
	t.Setenv("HOME", home)
	t.Setenv("MCPX_STATE_DIR", "")
	for _, xdg := range []string{"relative/state", "./state", ""} {
		t.Setenv("XDG_STATE_HOME", xdg)
		if got, want := daemon.DefaultStateDir(), filepath.Join(home, ".local", "state", "mcpx"); got != want {
			t.Errorf("XDG_STATE_HOME=%q: DefaultStateDir = %q, want %q", xdg, got, want)
		}
	}
	abs := t.TempDir()
	t.Setenv("XDG_STATE_HOME", abs)
	if got, want := daemon.DefaultStateDir(), filepath.Join(abs, "mcpx"); got != want {
		t.Errorf("absolute XDG_STATE_HOME: DefaultStateDir = %q, want %q", got, want)
	}
}
