package mcpclient

import (
	"bytes"
	"encoding/json"
	"io"
	"net"
	"os"
	"strings"
	"testing"
	"time"

	"github.com/developing-today/code/pkgs/mcpx/internal/defaults"
)

func stdinTestSupervisor(t *testing.T) (*supervisor, *connWriter, net.Conn, *os.File, *os.File) {
	t.Helper()
	stdinR, stdinW, err := os.Pipe()
	if err != nil {
		t.Fatal(err)
	}
	a, b := net.Pipe()
	t.Cleanup(func() {
		_ = a.Close()
		_ = b.Close()
		_ = stdinR.Close()
		_ = stdinW.Close()
	})
	w := &connWriter{conn: a}
	s := &supervisor{attached: w, stdinPumping: true, stateChanged: make(chan struct{}, 1)}
	return s, w, b, stdinR, stdinW
}

func supervisorActionRefusal(t *testing.T, s *supervisor, action string) string {
	t.Helper()
	a, b := net.Pipe()
	defer func() { _ = b.Close() }()
	_ = b.SetDeadline(time.Now().Add(2 * time.Second))
	done := make(chan struct{})
	go func() {
		s.handleAttach(a)
		close(done)
	}()
	if err := json.NewEncoder(b).Encode(supervisorHandshake{Version: SupervisorProtocolVersion, Action: action}); err != nil {
		t.Fatal(err)
	}
	var reply supervisorReply
	if err := json.NewDecoder(b).Decode(&reply); err != nil {
		t.Fatal(err)
	}
	select {
	case <-done:
	case <-time.After(2 * time.Second):
		t.Fatal("refusal did not close its connection")
	}
	return reply.Error
}

func TestSupervisedBlockedStdinReleasesAttachment(t *testing.T) {
	// Oracle: an unread child pipe cannot retain the attachment beyond its
	// write deadline; failed copy => restart-required, never silent reuse.
	s, w, peer, _, stdin := stdinTestSupervisor(t)
	done := make(chan struct{})
	go func() {
		// Larger than supported pipe capacities, so a child that never reads
		// deterministically blocks this write rather than relying on sleeps.
		s.pumpStdin(w, bytes.NewReader(append(bytes.Repeat([]byte("x"), 4<<20), '\n')), stdin, 25*time.Millisecond)
		close(done)
	}()
	select {
	case <-done:
	case <-time.After(2 * time.Second):
		t.Fatal("blocked child stdin retained attachment after deadline")
	}
	s.mu.Lock()
	attached, pumping, dirty := s.attached, s.stdinPumping, s.stdinDirty
	s.mu.Unlock()
	if attached != nil || pumping || !dirty {
		t.Fatalf("after timeout: attached=%v pumping=%v dirty=%v", attached, pumping, dirty)
	}
	_ = peer.SetReadDeadline(time.Now().Add(time.Second))
	if _, err := peer.Read(make([]byte, 1)); err != io.EOF {
		t.Fatalf("daemon connection not closed: %v", err)
	}
	if _, err := stdin.Stat(); err != nil {
		t.Fatalf("detach closed child stdin: %v", err)
	}
	if got := supervisorActionRefusal(t, s, ""); !strings.Contains(got, "contaminated") || !strings.Contains(got, "restart required") {
		t.Fatalf("reattach refusal = %q", got)
	}
}

func TestSupervisedCleanStdinDetachKeepsPipeOpen(t *testing.T) {
	// Oracle: a completed copy releases the slot, leaves stdin usable, and
	// does not contaminate it. Same-child PID survival is additionally covered
	// by TestSupervisedPumpDetachReattach's real supervisor/child test.
	s, w, _, stdinR, stdin := stdinTestSupervisor(t)
	payload := []byte("complete frame\n")
	s.pumpStdin(w, bytes.NewReader(payload), stdin, time.Second)
	if s.attached != nil || s.stdinPumping || s.stdinDirty {
		t.Fatal("clean detach did not leave reusable stdin state")
	}
	if _, err := stdin.Write([]byte("next\n")); err != nil {
		t.Fatalf("child stdin not writable after detach: %v", err)
	}
	got := make([]byte, len(payload)+len("next\n"))
	if _, err := io.ReadFull(stdinR, got); err != nil {
		t.Fatal(err)
	}
	if string(got) != string(payload)+"next\n" {
		t.Fatalf("child input = %q", got)
	}
}

func TestSupervisedStdinCopierReservesSlotAfterOutputDetach(t *testing.T) {
	// Oracle: no attachment/restart/terminate may reuse a child while an old
	// stdin copier can still write, even if the stdout side already detached.
	s, w, _, _, _ := stdinTestSupervisor(t)
	s.detach(w)
	if got := supervisorActionRefusal(t, s, ""); got != "already attached" {
		t.Fatalf("attach while old stdin pump active = %q", got)
	}
	if err := s.restartChild(); err == nil || err.Error() != "already attached" {
		t.Fatalf("restart while old stdin pump active = %v", err)
	}
	if got := supervisorActionRefusal(t, s, "terminate"); !strings.Contains(got, "in use") {
		t.Fatalf("terminate while old stdin pump active = %q", got)
	}
	if s.closing {
		t.Fatal("refused terminate started closing supervisor")
	}
}

type failingReader struct {
	prefix []byte
	err    error
}

func (r *failingReader) Read(p []byte) (int, error) {
	if len(r.prefix) > 0 {
		n := copy(p, r.prefix)
		r.prefix = r.prefix[n:]
		return n, nil
	}
	return 0, r.err
}

func TestSupervisedSourceReadErrorDoesNotContaminateStdin(t *testing.T) {
	// Oracle (#26579): a read error on the detaching daemon's socket (such as
	// net.ErrClosed when stdout detaches first or ECONNRESET when the peer
	// closes with unread bytes) happens strictly in attachment-local memory
	// before any byte is written to the child pipe. It must release the
	// attachment cleanly without setting stdinDirty.
	for _, tc := range []struct {
		name string
		src  io.Reader
	}{
		{name: "net_err_closed", src: &failingReader{prefix: []byte(`{"partial"`), err: net.ErrClosed}},
		{name: "conn_reset", src: &failingReader{err: io.ErrUnexpectedEOF}},
		{name: "oversized_frame", src: bytes.NewReader(append(bytes.Repeat([]byte("x"), int(defaults.StdioMaxLine)), '\n'))},
	} {
		t.Run(tc.name, func(t *testing.T) {
			s, w, _, stdinR, stdin := stdinTestSupervisor(t)
			s.pumpStdin(w, tc.src, stdin, time.Second)

			s.mu.Lock()
			attached, pumping, dirty := s.attached, s.stdinPumping, s.stdinDirty
			s.mu.Unlock()
			if attached != nil || pumping || dirty {
				t.Fatalf("after %s: attached=%v pumping=%v dirty=%v (want nil, false, false)", tc.name, attached, pumping, dirty)
			}
			// Verify no partial bytes leaked into child stdin and pipe stays usable.
			if _, err := stdin.Write([]byte("clean\n")); err != nil {
				t.Fatalf("child stdin not writable after %s: %v", tc.name, err)
			}
			buf := make([]byte, len("clean\n"))
			if _, err := io.ReadFull(stdinR, buf); err != nil {
				t.Fatalf("read child stdin: %v", err)
			}
			if string(buf) != "clean\n" {
				t.Fatalf("child stdin = %q, want %q", buf, "clean\n")
			}
		})
	}
}
