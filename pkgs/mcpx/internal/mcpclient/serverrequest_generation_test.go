package mcpclient

import (
	"context"
	"encoding/json"
	"errors"
	"strings"
	"sync"
	"testing"
	"time"
)

// generationTransport is a fake legacy session transport for #26626: it
// records everything the client sends, answers initialize on its receive
// channel, and can forget its session on demand, as an HTTP transport
// does when the upstream drops it.
type generationTransport struct {
	mu         sync.Mutex
	sent       [][]byte
	recvCh     chan []byte
	sessionID  string
	sessionGen uint64
}

func newGenerationTransport() *generationTransport {
	return &generationTransport{
		recvCh:     make(chan []byte, 16),
		sessionID:  "sess-1",
		sessionGen: 1,
	}
}

func (t *generationTransport) Send(_ context.Context, msg []byte) error {
	cp := append([]byte(nil), msg...)
	t.mu.Lock()
	t.sent = append(t.sent, cp)
	t.mu.Unlock()
	var probe struct {
		ID     *int64 `json:"id"`
		Method string `json:"method"`
	}
	if json.Unmarshal(cp, &probe) == nil && probe.Method == "initialize" && probe.ID != nil {
		resp, _ := json.Marshal(map[string]any{
			"jsonrpc": "2.0",
			"id":      *probe.ID,
			"result": map[string]any{
				"protocolVersion": "2025-06-18",
				"capabilities":    map[string]any{},
				"serverInfo":      map[string]any{"name": "fake", "version": "0"},
			},
		})
		t.recvCh <- resp
	}
	return nil
}

func (t *generationTransport) Recv() ([]byte, error) {
	msg, ok := <-t.recvCh
	if !ok {
		return nil, errors.New("transport closed")
	}
	return msg, nil
}

func (t *generationTransport) Close() error { return nil }
func (t *generationTransport) Info() string { return "generation-fake" }

func (t *generationTransport) sessionIdentity() legacySessionIdentity {
	t.mu.Lock()
	defer t.mu.Unlock()
	return legacySessionIdentity{id: t.sessionID, generation: t.sessionGen}
}

// forgetSession reports the session forgotten, as the HTTP transport's
// does once the upstream has dropped it.
func (t *generationTransport) forgetSession() bool {
	t.mu.Lock()
	defer t.mu.Unlock()
	t.sessionGen++
	t.sessionID = "sess-2"
	return true
}

// replies returns the recorded sends that are JSON-RPC replies (they
// carry a result or an error for an id, and no method).
func (t *generationTransport) replies() []string {
	t.mu.Lock()
	defer t.mu.Unlock()
	var out []string
	for _, m := range t.sent {
		var probe struct {
			ID     json.RawMessage `json:"id"`
			Method string          `json:"method"`
			Result json.RawMessage `json:"result"`
			Error  json.RawMessage `json:"error"`
		}
		if json.Unmarshal(m, &probe) == nil && probe.Method == "" && len(probe.ID) > 0 &&
			(len(probe.Result) > 0 || len(probe.Error) > 0) {
			out = append(out, string(m))
		}
	}
	return out
}

// TestOldSessionServerRequestReplyDoesNotCrossRecovery is the #26626
// oracle: a server request answered slowly on the old legacy session
// must send no reply once the session has been replaced, even when the
// handler finishes successfully after the replacement and the server
// reuses the same request id; a new-generation request with that id
// receives only its own answer.
func TestOldSessionServerRequestReplyDoesNotCrossRecovery(t *testing.T) {
	ft := newGenerationTransport()
	c := &Client{
		t:        ft,
		pending:  map[int64]chan *rpcResponse{},
		closeCh:  make(chan struct{}),
		loopDone: make(chan struct{}),
	}
	c.setupRequestLimits(Options{})
	go c.recvLoop()

	started := make(chan struct{})
	release := make(chan struct{})
	oldCtxDone := make(chan struct{})
	var once sync.Once
	c.onElicit = func(ctx context.Context, method string, params json.RawMessage) (any, error) {
		once.Do(func() {
			close(started)
			go func() {
				<-ctx.Done()
				close(oldCtxDone)
			}()
			<-release
		})
		return map[string]any{"role": "assistant", "model": "fake",
			"content": map[string]any{"type": "text", "text": "answer"}}, nil
	}

	params := json.RawMessage(`{"messages":[],"maxTokens":1}`)
	c.handleServerRequest(context.Background(), json.RawMessage(`7`), "sampling/createMessage", params)
	select {
	case <-started:
	case <-time.After(5 * time.Second):
		t.Fatal("old-generation handler never started")
	}

	// Replace the session, as a legacy recovery does after the
	// upstream forgets it.
	recovered, _, err := c.reinitializeLegacy(context.Background(), ft.sessionIdentity(), false, true)
	if err != nil || !recovered {
		t.Fatalf("reinitializeLegacy = (%v, %v), want recovery", recovered, err)
	}
	if got := c.reinitGen.Load(); got != 1 {
		t.Fatalf("reinitGen = %d, want 1 after one recovery", got)
	}

	// Retirement must have ended the old handler's context.
	select {
	case <-oldCtxDone:
	case <-time.After(5 * time.Second):
		t.Fatal("old-generation handler context was not cancelled by the recovery")
	}

	// The old handler now finishes successfully. Its reply must not be
	// sent: on the new session, id 7 is no longer its question.
	close(release)
	deadline := time.Now().Add(750 * time.Millisecond)
	for time.Now().Before(deadline) {
		if rs := ft.replies(); len(rs) > 0 {
			t.Fatalf("old-generation reply crossed the recovery: %v", rs)
		}
		time.Sleep(10 * time.Millisecond)
	}

	// A new-generation request reusing id 7 gets its own answer, and
	// only its own.
	c.SetElicitHandler(func(ctx context.Context, method string, params json.RawMessage) (any, error) {
		return map[string]any{"role": "assistant", "model": "fake",
			"content": map[string]any{"type": "text", "text": "new answer"}}, nil
	})
	c.handleServerRequest(context.Background(), json.RawMessage(`7`), "sampling/createMessage", params)
	deadline = time.Now().Add(5 * time.Second)
	for {
		rs := ft.replies()
		if len(rs) == 1 {
			if !strings.Contains(rs[0], "new answer") {
				t.Fatalf("reply for reused id = %s, want the new generation's answer", rs[0])
			}
			break
		}
		if len(rs) > 1 {
			t.Fatalf("replies for reused id = %v, want exactly the new one", rs)
		}
		if time.Now().After(deadline) {
			t.Fatal("new-generation request was never answered")
		}
		time.Sleep(10 * time.Millisecond)
	}
}
