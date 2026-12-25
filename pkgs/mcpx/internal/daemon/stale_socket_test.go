package daemon

import (
	"io"
	"log"
	"net"
	"os"
	"path/filepath"
	"strings"
	"sync"
	"testing"

	"github.com/developing-today/code/pkgs/mcpx/internal/config"
	"github.com/developing-today/code/pkgs/mcpx/internal/testsupport"
)

// Tests for clearStaleSocket (#5742). Oracle: the filesystem state
// after the call -- a non-socket entry must be byte-for-byte
// preserved with a startup error, a stale socket must be gone with
// no error, and a live socket must be untouched with the
// already-listening error.

func staleSocketTestServer(t *testing.T, socket string) *Server {
	t.Helper()
	return &Server{
		set:    gapTestSettings(t),
		paths:  Paths{Socket: socket},
		logger: log.New(io.Discard, "", 0),
	}
}

func TestClearStaleSocketPreservesRegularFile(t *testing.T) {
	sock := filepath.Join(t.TempDir(), "daemon.sock")
	contents := []byte("not a socket -- user data")
	if err := os.WriteFile(sock, contents, 0o600); err != nil {
		t.Fatal(err)
	}
	s := staleSocketTestServer(t, sock)
	if err := s.clearStaleSocket(); err == nil {
		t.Fatal("expected a startup error for a regular file at the socket path")
	} else if !strings.Contains(err.Error(), sock) {
		t.Fatalf("error should name the colliding path, got: %v", err)
	}
	got, err := os.ReadFile(sock)
	if err != nil {
		t.Fatalf("regular file was removed: %v", err)
	}
	if string(got) != string(contents) {
		t.Fatalf("regular file contents changed: %q", got)
	}
}

func TestClearStaleSocketPreservesSymlink(t *testing.T) {
	dir := t.TempDir()
	target := filepath.Join(dir, "target.txt")
	if err := os.WriteFile(target, []byte("target data"), 0o600); err != nil {
		t.Fatal(err)
	}
	sock := filepath.Join(dir, "daemon.sock")
	if err := os.Symlink(target, sock); err != nil {
		t.Fatal(err)
	}
	s := staleSocketTestServer(t, sock)
	if err := s.clearStaleSocket(); err == nil {
		t.Fatal("expected a startup error for a symlink at the socket path")
	}
	if _, err := os.Lstat(sock); err != nil {
		t.Fatalf("symlink was removed: %v", err)
	}
	got, err := os.ReadFile(target)
	if err != nil || string(got) != "target data" {
		t.Fatalf("symlink target changed: %q, %v", got, err)
	}
}

func TestClearStaleSocketPreservesSymlinkToStaleSocket(t *testing.T) {
	// The permutation that pins Lstat over Stat (#5742, Codex review):
	// with Stat, a symlink to a stale socket reports ModeSocket, the
	// dial fails, and cleanup removes the symlink. The symlink must
	// be preserved as a symlink, and its target left alone.
	// SocketDir, not t.TempDir(): the test binds a unix socket in this
	// dir, and a nix build TMPDIR makes that path exceed Darwin's
	// 100-byte sun_path ceiling (bind: invalid argument) (#237).
	dir := testsupport.SocketDir(t)
	target := filepath.Join(dir, "stale.sock")
	ln, err := net.Listen("unix", target)
	if err != nil {
		t.Fatal(err)
	}
	ln.(*net.UnixListener).SetUnlinkOnClose(false)
	if err := ln.Close(); err != nil {
		t.Fatal(err)
	}
	sock := filepath.Join(dir, "daemon.sock")
	if err := os.Symlink(target, sock); err != nil {
		t.Fatal(err)
	}
	s := staleSocketTestServer(t, sock)
	if err := s.clearStaleSocket(); err == nil {
		t.Fatal("expected a startup error for a symlink at the socket path")
	}
	fi, err := os.Lstat(sock)
	if err != nil {
		t.Fatalf("symlink was removed: %v", err)
	}
	if fi.Mode()&os.ModeSymlink == 0 {
		t.Fatalf("entry at the socket path is no longer a symlink: %v", fi.Mode())
	}
	if _, err := os.Lstat(target); err != nil {
		t.Fatalf("symlink target (stale socket) was removed: %v", err)
	}
}

func TestClearStaleSocketRemovesStaleSocket(t *testing.T) {
	sock := filepath.Join(testsupport.SocketDir(t), "daemon.sock")
	ln, err := net.Listen("unix", sock)
	if err != nil {
		t.Fatal(err)
	}
	// Leave the socket file behind, as a crashed daemon does.
	ln.(*net.UnixListener).SetUnlinkOnClose(false)
	if err := ln.Close(); err != nil {
		t.Fatal(err)
	}
	s := staleSocketTestServer(t, sock)
	if err := s.clearStaleSocket(); err != nil {
		t.Fatalf("stale socket should be cleaned up, got: %v", err)
	}
	if _, err := os.Lstat(sock); !os.IsNotExist(err) {
		t.Fatalf("stale socket file still present (err=%v)", err)
	}
}

func TestClearStaleSocketProtectsActiveSocket(t *testing.T) {
	sock := filepath.Join(testsupport.SocketDir(t), "daemon.sock")
	ln, err := net.Listen("unix", sock)
	if err != nil {
		t.Fatal(err)
	}
	defer func() { _ = ln.Close() }()
	go func() {
		for {
			c, err := ln.Accept()
			if err != nil {
				return
			}
			_ = c.Close()
		}
	}()
	s := staleSocketTestServer(t, sock)
	if err := s.clearStaleSocket(); err == nil {
		t.Fatal("expected the already-listening error for an active socket")
	} else if !strings.Contains(err.Error(), "already listening") {
		t.Fatalf("expected already-listening error, got: %v", err)
	}
	if _, err := os.Lstat(sock); err != nil {
		t.Fatalf("active socket was removed: %v", err)
	}
}

func TestClearStaleSocketAbsentPath(t *testing.T) {
	s := staleSocketTestServer(t, filepath.Join(t.TempDir(), "daemon.sock"))
	if err := s.clearStaleSocket(); err != nil {
		t.Fatalf("absent socket path should be a no-op, got: %v", err)
	}
}

func TestConcurrentServerListenAllowsExactlyOneWinner(t *testing.T) {
	// Regression for #26579: concurrent autostart daemons targeting the same
	// socket must serialize through the startup lock so at most one daemon
	// binds the socket and publishes daemon info; losers must fail with
	// "already listening" without unlinking the winner's socket.
	t.Setenv("XDG_STATE_HOME", t.TempDir())
	dir := testsupport.SocketDir(t)
	sock := filepath.Join(dir, "daemon.sock")
	infoPath := filepath.Join(dir, "daemon.json")

	const n = 8
	servers := make([]*Server, n)
	for i := 0; i < n; i++ {
		srv, err := NewServer(Options{
			Config:  &config.Config{MCPServers: map[string]*config.Server{}},
			Paths:   Paths{State: dir, Cache: dir, Socket: sock, Info: infoPath},
			Version: "test",
			Logger:  log.New(io.Discard, "", 0),
		})
		if err != nil {
			t.Fatalf("NewServer %d: %v", i, err)
		}
		servers[i] = srv
		t.Cleanup(srv.reg.Close)
	}

	start := make(chan struct{})
	errs := make([]error, n)
	var wg sync.WaitGroup
	for i := 0; i < n; i++ {
		wg.Add(1)
		go func(i int) {
			defer wg.Done()
			<-start
			errs[i] = servers[i].Listen(0)
		}(i)
	}
	close(start)
	wg.Wait()

	winners := 0
	for i, err := range errs {
		if err == nil {
			winners++
			srv := servers[i]
			t.Cleanup(func() {
				if srv.unixLn != nil {
					_ = srv.unixLn.Close()
				}
				if srv.tcpLn != nil {
					_ = srv.tcpLn.Close()
				}
			})
			continue
		}
		if !strings.Contains(err.Error(), "already listening") {
			t.Errorf("loser %d unexpected error: %v", i, err)
		}
	}
	if winners != 1 {
		t.Fatalf("winners = %d, want exactly 1 (errs=%v)", winners, errs)
	}
	c, err := net.Dial("unix", sock)
	if err != nil {
		t.Fatalf("winning socket is not connectable: %v", err)
	}
	_ = c.Close()
}
