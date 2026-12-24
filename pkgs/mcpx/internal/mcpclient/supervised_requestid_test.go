package mcpclient

import (
	"bytes"
	"context"
	"encoding/json"
	"io"
	"math"
	"strings"
	"sync"
	"testing"
	"time"
)

type requestIDSeedTransport struct {
	base   int64
	in     chan []byte
	mu     sync.Mutex
	sent   []json.RawMessage
	closed bool
}

func (t *requestIDSeedTransport) initialRequestID() int64 { return t.base }

func (t *requestIDSeedTransport) Send(_ context.Context, msg []byte) error {
	var req struct {
		ID     int64  `json:"id"`
		Method string `json:"method"`
	}
	if err := json.Unmarshal(msg, &req); err != nil {
		return err
	}
	t.mu.Lock()
	t.sent = append(t.sent, append(json.RawMessage(nil), msg...))
	t.mu.Unlock()
	if req.Method == "server/discover" {
		// Simulate the supervisor replaying a response for the previous
		// attachment's request ID before the current reply.
		stale, _ := json.Marshal(map[string]any{"jsonrpc": "2.0", "id": 1, "result": map[string]any{"stale": true}})
		t.in <- stale
		resp, _ := json.Marshal(map[string]any{
			"jsonrpc": "2.0", "id": req.ID,
			"result": map[string]any{"supportedVersions": []string{"2026-07-28"}, "capabilities": map[string]any{}},
		})
		t.in <- resp
	}
	return nil
}

func (t *requestIDSeedTransport) Recv() ([]byte, error) {
	msg, ok := <-t.in
	if !ok {
		return nil, io.EOF
	}
	return msg, nil
}

func (t *requestIDSeedTransport) Close() error {
	t.mu.Lock()
	defer t.mu.Unlock()
	if !t.closed {
		t.closed = true
		close(t.in)
	}
	return nil
}

func (t *requestIDSeedTransport) Info() string { return "request-id-seed-test" }

func TestRequestIDTrackingWriterTracksOnlyClientRequests(t *testing.T) {
	// Oracle: the resume base is the maximum successfully written client
	// request ID, not an ID in a response, notification, or failed write.
	s := &supervisor{}
	var dst bytes.Buffer
	w := requestIDTrackingWriter{supervisor: s, dst: &dst}
	for _, frame := range []string{
		`{"jsonrpc":"2.0","id":4,"method":"tools/call"}`,
		`{"jsonrpc":"2.0","id":99,"result":{}}`,
		`{"jsonrpc":"2.0","method":"notifications/initialized"}`,
		`{"jsonrpc":"2.0","id":"5","method":"ping"}`,
		`{"jsonrpc":"2.0","id":2,"method":"ping"}`,
	} {
		if _, err := w.Write([]byte(frame)); err != nil {
			t.Fatal(err)
		}
	}
	if s.lastRequestID != 4 {
		t.Fatalf("last request ID = %d, want 4", s.lastRequestID)
	}
}

func TestSupervisorTracksChildRequestIDsAcrossOutputChunks(t *testing.T) {
	// Oracle: a successor client is seeded above complete numeric requests
	// emitted by the child, including a frame split across stdout reads; a
	// response ID and a notification do not advance the base.
	s := &supervisor{}
	s.trackChildRequestIDsLocked([]byte(`{"jsonrpc":"2.0","id":9001,"method":"sampling/createMessage"`))
	if s.lastRequestID != 0 {
		t.Fatalf("partial child request advanced base to %d", s.lastRequestID)
	}
	s.trackChildRequestIDsLocked([]byte("}\n" + `{"jsonrpc":"2.0","id":12000,"result":{}}` + "\n" + `{"jsonrpc":"2.0","method":"notifications/message"}` + "\n"))
	if s.lastRequestID != 9001 {
		t.Fatalf("child request ID base = %d, want 9001", s.lastRequestID)
	}
}

// terminateWhenDetached retries TerminateSupervisorSocket only while the
// supervisor is still processing the async detach of the attachment the test
// just closed. Close returns as soon as the client socket closes, while the
// supervisor clears the attachment from its pumpStdin goroutine, and
// handleTerminate deliberately refuses during that window. A non-refusal
// error or a refusal past the deadline is still fatal, so a supervisor
// genuinely stuck attached fails the test instead of being retried away.
func terminateWhenDetached(sock string) error {
	deadline := time.Now().Add(5 * time.Second)
	for {
		err := TerminateSupervisorSocket(sock)
		if err == nil {
			return nil
		}
		if !IsSupervisorRefusal(err) || !time.Now().Before(deadline) {
			return err
		}
		time.Sleep(10 * time.Millisecond)
	}
}

func TestSupervisorPreservesRequestIDBaseAcrossAttachments(t *testing.T) {
	// Oracle: after a server request and then a client request reach a persistent
	// child, each successor attachment starts above both observed IDs.
	dir := t.TempDir()
	sock := SupervisorSocketPath(dir, "request-ids")
	runDone := make(chan error, 1)
	go func() {
		runDone <- RunSupervisor(SupervisorOptions{
			SocketPath: sock,
			Command:    "sh",
			Args:       []string{"-c", `printf '%s\n' '{"jsonrpc":"2.0","id":9001,"method":"sampling/createMessage"}'; while IFS= read -r line; do printf '%s\n' "$line"; done`},
		})
	}()
	defer func() {
		select {
		case runErr := <-runDone:
			if runErr != nil {
				t.Errorf("supervisor: %v", runErr)
			}
			return
		default:
		}
		if err := terminateWhenDetached(sock); err != nil {
			t.Errorf("terminate supervisor: %v", err)
		}
		select {
		case runErr := <-runDone:
			if runErr != nil {
				t.Errorf("supervisor: %v", runErr)
			}
		case <-time.After(3 * time.Second):
			t.Error("supervisor did not exit after termination")
		}
	}()

	opts := SupervisedOptions{Name: "test", StateDir: dir, Command: "sh", Args: []string{"-c", `printf '%s\n' '{"jsonrpc":"2.0","id":9001,"method":"sampling/createMessage"}'; while IFS= read -r line; do printf '%s\n' "$line"; done`}}
	attach := func() *SupervisedTransport {
		t.Helper()
		deadline := time.Now().Add(3 * time.Second)
		var lastErr error
		for time.Now().Before(deadline) {
			tr, err := attachSupervisor(sock, opts, "")
			if err == nil {
				return tr
			}
			lastErr = err
			select {
			case runErr := <-runDone:
				t.Fatalf("supervisor exited before attach: %v", runErr)
			default:
			}
			time.Sleep(5 * time.Millisecond)
		}
		t.Fatalf("supervisor did not accept attachment: %v", lastErr)
		return nil
	}
	first := attach()
	if got, err := first.Recv(); err != nil || !bytes.Contains(got, []byte(`"id":9001`)) {
		t.Fatalf("child request = %s, %v", got, err)
	}
	if err := first.Close(); err != nil {
		t.Fatal(err)
	}
	second := attach()
	if got := second.initialRequestID(); got != 9001 {
		t.Fatalf("reattach request ID base = %d, want 9001", got)
	}
	frame := []byte(`{"jsonrpc":"2.0","id":9002,"method":"ping"}`)
	if err := second.Send(context.Background(), frame); err != nil {
		t.Fatal(err)
	}
	if got, err := second.Recv(); err != nil || !bytes.Equal(got, frame) {
		t.Fatalf("echo = %s, %v", got, err)
	}
	if err := second.Close(); err != nil {
		t.Fatal(err)
	}
	third := attach()
	defer func() { _ = third.Close() }()
	if got := third.initialRequestID(); got != 9002 {
		t.Fatalf("successor request ID base = %d, want 9002", got)
	}
}

func TestClientRequestIDExhaustionBoundary(t *testing.T) {
	// Oracle: the last positive ID is issued once; exhaustion is permanent.
	client := &Client{}
	client.nextID.Store(math.MaxInt64 - 1)
	if id, err := client.allocateRequestID(); err != nil || id != math.MaxInt64 {
		t.Fatalf("last ID = %d, %v", id, err)
	}
	for attempt := 0; attempt < 2; attempt++ {
		if _, err := client.allocateRequestID(); err == nil || client.nextID.Load() != math.MaxInt64 {
			t.Fatal("exhaustion must not wrap the counter")
		}
	}
}

func TestClientRejectsExhaustedRequestIDs(t *testing.T) {
	// Oracle: an exhausted or invalid inherited watermark never wraps or
	// sends a request, including repeated attempts on successor clients.
	for _, base := range []int64{math.MaxInt64, -1, math.MinInt64} {
		for attachment := 0; attachment < 2; attachment++ {
			tr := &requestIDSeedTransport{}
			client := &Client{t: tr, pending: make(map[int64]chan *rpcResponse)}
			client.nextID.Store(base)
			ctx, cancel := context.WithCancel(context.Background())
			cancel() // Keep the pre-fix regression bounded if it sends anyway.
			for attempt := 0; attempt < 2; attempt++ {
				_, callErr := client.roundTripOnce(ctx, "ping", nil)
				_, probe, done := client.begin(ctx, "server/discover", nil)
				probeErr := (<-probe).sendErr
				<-done
				l := &listener{c: client}
				_, subscription, stop := l.open(ListenFilter{})
				listenErr := (<-subscription).sendErr
				stop()
				for path, err := range map[string]error{"call": callErr, "probe": probeErr, "listen": listenErr} {
					if err == nil || !strings.Contains(err.Error(), "request ID space exhausted") {
						t.Fatalf("base %d attachment %d %s: error = %v", base, attachment, path, err)
					}
				}
				if client.nextID.Load() != base || len(tr.sent) != 0 || l.id != "" {
					t.Fatalf("base %d: exhausted counter changed, request sent, or listener registered", base)
				}
			}
		}
	}
}

func TestClientSeedsRequestIDsFromTransport(t *testing.T) {
	// Oracle: a successor client starts above the supervisor's highest
	// complete request frame, so a buffered old response cannot satisfy a
	// new request that reuses the same numeric ID.
	tr := &requestIDSeedTransport{base: 41, in: make(chan []byte, 2)}
	client, err := NewWithPreference(context.Background(), tr, "test", "1", ForceModern)
	if err != nil {
		t.Fatal(err)
	}
	defer func() { _ = client.Close() }()

	tr.mu.Lock()
	defer tr.mu.Unlock()
	if len(tr.sent) == 0 {
		t.Fatal("client sent no probe")
	}
	var first struct {
		ID int64 `json:"id"`
	}
	if err := json.Unmarshal(tr.sent[0], &first); err != nil {
		t.Fatal(err)
	}
	if first.ID != 42 {
		t.Fatalf("first request ID = %d, want 42", first.ID)
	}
}
