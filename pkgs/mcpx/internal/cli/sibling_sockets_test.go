package cli

import (
	"net"
	"os"
	"path/filepath"
	"reflect"
	"sync"
	"sync/atomic"
	"testing"
	"time"

	"github.com/developing-today/code/pkgs/mcpx/internal/daemon"
)

func TestIsDaemonSocketName(t *testing.T) {
	// Oracle: only daemon socket naming patterns from internal/daemon/paths.go
	// are accepted; supervisor sockets (sup-*.sock), arbitrary .sock files, and
	// non-socket files are rejected.
	cases := []struct {
		name string
		want bool
	}{
		{name: "daemon.sock", want: true},
		{name: "daemon-4901752add48.sock", want: true},
		{name: "d-0123456789abcdef.sock", want: true},
		{name: "mcpx-0123456789abcdef.sock", want: true},
		{name: "sup-2a97516c354b6884.sock", want: false},
		{name: "other.sock", want: false},
		{name: "daemon.json", want: false},
		{name: "daemon-noext", want: false},
	}
	for _, tc := range cases {
		if got := isDaemonSocketName(tc.name); got != tc.want {
			t.Errorf("isDaemonSocketName(%q) = %v, want %v", tc.name, got, tc.want)
		}
	}
}

func startAcceptCounterListener(t *testing.T, sockPath string) (*atomic.Int64, <-chan struct{}, func()) {
	t.Helper()
	ln, err := net.Listen("unix", sockPath)
	if err != nil {
		t.Fatalf("listen %s: %v", sockPath, err)
	}
	var accepted atomic.Int64
	firstAccepted := make(chan struct{})
	var firstOnce sync.Once
	var wg sync.WaitGroup
	wg.Add(1)
	go func() {
		defer wg.Done()
		for {
			conn, err := ln.Accept()
			if err != nil {
				return
			}
			accepted.Add(1)
			firstOnce.Do(func() { close(firstAccepted) })
			_ = conn.Close()
		}
	}()
	var stopOnce sync.Once
	return &accepted, firstAccepted, func() {
		stopOnce.Do(func() {
			_ = ln.Close()
			wg.Wait()
		})
	}
}

func TestSiblingSocketsSkipsSupervisorSocketsAndSelf(t *testing.T) {
	// Oracle: siblingSockets reports only live listening sibling daemon sockets
	// (excluding self and stale/unbound files), and NEVER dials or counts
	// live stdio supervisor sockets (sup-*.sock) in the same state directory.
	dir, err := os.MkdirTemp("", "mcpx-sib-")
	if err != nil {
		t.Fatalf("MkdirTemp: %v", err)
	}
	t.Cleanup(func() { _ = os.RemoveAll(dir) })

	selfSock := filepath.Join(dir, "daemon-self.sock")
	otherSock := filepath.Join(dir, "daemon-other.sock")
	supSock := filepath.Join(dir, "sup-2a97516c354b6884.sock")
	staleSock := filepath.Join(dir, "daemon-stale.sock")

	selfAccepted, _, stopSelf := startAcceptCounterListener(t, selfSock)
	defer stopSelf()
	otherAccepted, otherFirst, stopOther := startAcceptCounterListener(t, otherSock)
	defer stopOther()
	supAccepted, _, stopSup := startAcceptCounterListener(t, supSock)
	defer stopSup()

	if err := os.WriteFile(staleSock, nil, 0o600); err != nil {
		t.Fatalf("write stale socket file: %v", err)
	}

	got := siblingSockets(daemon.Paths{Socket: selfSock})
	want := []string{"daemon-other.sock"}
	if !reflect.DeepEqual(got, want) {
		t.Fatalf("siblingSockets() = %v, want %v", got, want)
	}

	// Unix connect(2) succeeds once queued in the kernel backlog, so wait
	// briefly for the listener goroutine to drain Accept() before asserting.
	select {
	case <-otherFirst:
	case <-time.After(time.Second):
		t.Fatalf("sibling daemon socket %s received 0 accepted connections after probe dial", otherSock)
	}
	if n := otherAccepted.Load(); n == 0 {
		t.Fatalf("sibling daemon socket %s received 0 connections, expected probe dial", otherSock)
	}

	stopSelf()
	stopSup()
	stopOther()

	if n := supAccepted.Load(); n != 0 {
		t.Fatalf("supervisor socket %s received %d connection(s), want 0", supSock, n)
	}
	if n := selfAccepted.Load(); n != 0 {
		t.Fatalf("self daemon socket %s received %d connection(s), want 0", selfSock, n)
	}
}
