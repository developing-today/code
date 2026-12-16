package mcpclient

import (
	"context"
	"encoding/json"
	"errors"
	"testing"
)

type serverRequestReplyTransport struct {
	sent chan []byte
}

func (t *serverRequestReplyTransport) Send(_ context.Context, msg []byte) error {
	t.sent <- append([]byte(nil), msg...)
	return nil
}

func (*serverRequestReplyTransport) Recv() ([]byte, error) { return nil, context.Canceled }
func (*serverRequestReplyTransport) Close() error          { return nil }
func (*serverRequestReplyTransport) Info() string          { return "server-request-reply-test" }

type failedRecoveryTransport struct{}

func (failedRecoveryTransport) Send(context.Context, []byte) error {
	return errors.New("replacement initialize failed")
}

func (failedRecoveryTransport) Recv() ([]byte, error) { return nil, context.Canceled }
func (failedRecoveryTransport) Close() error          { return nil }
func (failedRecoveryTransport) Info() string          { return "failed-recovery-test" }
func (failedRecoveryTransport) forgetSession() bool   { return true }

func TestOldServerRequestReplyCannotCrossLegacyRecoveryWithReusedIDPreservesResumeOrigin(t *testing.T) {
	transport := &HTTPTransport{sessionGeneration: 1}
	oldOrigin := context.WithValue(context.Background(), inboundGenerationKey{}, uint64(0))
	resumed := transport.inboundContext(oldOrigin)
	if got := resumed.Value(inboundGenerationKey{}); got != uint64(0) {
		t.Fatalf("resumed GET origin generation = %v, want original POST generation 0", got)
	}
}

func TestOldServerRequestReplyCannotCrossLegacyRecoveryWithReusedIDRejectsLateAdmission(t *testing.T) {
	transport := &serverRequestReplyTransport{sent: make(chan []byte, 1)}
	c := &Client{t: transport, asked: map[string]*askedReq{}}
	c.serverRequestMu.Lock()
	c.serverRequestGeneration = 1
	c.serverRequestMu.Unlock()
	oldOrigin := context.WithValue(context.Background(), inboundGenerationKey{}, uint64(0))
	c.handleServerRequest(oldOrigin, json.RawMessage(`17`), "elicitation/create", json.RawMessage(`{}`))
	c.mu.Lock()
	admitted := len(c.asked)
	c.mu.Unlock()
	if admitted != 0 {
		t.Fatalf("old-session request admitted after recovery: %d", admitted)
	}
}

func TestLegacySession404RecoveryFailureKeepsServerRequestAdmissionClosed(t *testing.T) {
	var oldCancelled bool
	old := &askedReq{
		generation: 0,
		cancel:     func() { oldCancelled = true },
	}
	c := &Client{
		t:             failedRecoveryTransport{},
		pending:       map[int64]chan *rpcResponse{},
		asked:         map[string]*askedReq{idKey(json.RawMessage(`17`)): old},
		clientName:    "mcpx",
		clientVersion: "test",
	}

	if c.reinitializeLegacy(context.Background(), 0, false) {
		t.Fatal("recovery succeeded despite the replacement initialize failing")
	}
	c.serverRequestMu.Lock()
	recovering := c.serverRequestRecovering
	generation := c.serverRequestGeneration
	c.serverRequestMu.Unlock()
	if !recovering || generation != 1 {
		t.Fatalf("failed recovery state = recovering:%v generation:%d, want true and 1", recovering, generation)
	}
	if !oldCancelled || !old.cancelled {
		t.Fatal("failed recovery did not retire the old server request")
	}

	c.handleServerRequest(nil, json.RawMessage(`17`), "elicitation/create", json.RawMessage(`{"mode":"form"}`))
	c.mu.Lock()
	remaining := len(c.asked)
	c.mu.Unlock()
	if remaining != 0 {
		t.Fatalf("failed recovery admitted %d ambiguous server requests", remaining)
	}
}

func TestOldServerRequestReplyCannotCrossLegacyRecoveryWithReusedID(t *testing.T) {
	transport := &serverRequestReplyTransport{sent: make(chan []byte, 2)}
	key := idKey(json.RawMessage(`17`))
	var oldCancelled bool
	old := &askedReq{
		generation: 0,
		cancel:     func() { oldCancelled = true },
	}
	c := &Client{
		t:     transport,
		asked: map[string]*askedReq{key: old},
	}

	// Simulate the legacy replacement boundary: retire old-generation
	// handlers before accepting a reused request id on the new session.
	c.serverRequestMu.Lock()
	c.serverRequestRecovering = true
	c.serverRequestGeneration++
	c.retireAskedRequestsLocked()
	c.serverRequestRecovering = false
	c.serverRequestMu.Unlock()
	if !oldCancelled || !old.cancelled {
		t.Fatal("legacy replacement did not cancel the old server request")
	}

	newRequest := &askedReq{generation: c.serverRequestGeneration}
	c.mu.Lock()
	c.asked[key] = newRequest
	c.mu.Unlock()

	// This is the late completion of the old handler, which may ignore its
	// cancelled context. Its old answer must neither be sent nor delete the
	// replacement request that reused the id.
	c.finishServerRequest(key, json.RawMessage(`17`), old, map[string]any{"answer": "old"}, nil)
	select {
	case got := <-transport.sent:
		t.Fatalf("old-generation reply was sent after recovery: %s", got)
	default:
	}
	c.mu.Lock()
	stillCurrent := c.asked[key] == newRequest
	c.mu.Unlock()
	if !stillCurrent {
		t.Fatal("old handler removed the new request that reused its id")
	}

	c.finishServerRequest(key, json.RawMessage(`17`), newRequest, map[string]any{"answer": "new"}, nil)
	select {
	case raw := <-transport.sent:
		var got struct {
			ID     json.RawMessage `json:"id"`
			Result struct {
				Answer string `json:"answer"`
			} `json:"result"`
		}
		if err := json.Unmarshal(raw, &got); err != nil {
			t.Fatalf("decode reply %s: %v", raw, err)
		}
		if string(got.ID) != "17" || got.Result.Answer != "new" {
			t.Fatalf("reply = %s, want request id 17 with only the new answer", raw)
		}
	default:
		t.Fatal("new-generation request received no reply")
	}
	select {
	case extra := <-transport.sent:
		t.Fatalf("unexpected second reply after reused id: %s", extra)
	default:
	}
}
