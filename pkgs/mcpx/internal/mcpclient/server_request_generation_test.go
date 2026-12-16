package mcpclient

import (
	"context"
	"encoding/json"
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
