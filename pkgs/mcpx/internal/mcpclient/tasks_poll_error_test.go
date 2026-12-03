package mcpclient

import (
	"context"
	"encoding/json"
	"errors"
	"io"
	"strings"
	"sync"
	"testing"
	"time"
)

type taskPollTestTransport struct {
	mu        sync.Mutex
	cancelled []string
	recvCh    chan []byte
	closeOnce sync.Once
}

func newTaskPollTestTransport() *taskPollTestTransport {
	return &taskPollTestTransport{
		recvCh: make(chan []byte, 16),
	}
}

func (tr *taskPollTestTransport) Send(_ context.Context, msg []byte) error {
	var req struct {
		ID     json.RawMessage `json:"id"`
		Method string          `json:"method"`
		Params struct {
			TaskID string `json:"taskId"`
		} `json:"params"`
	}
	if err := json.Unmarshal(msg, &req); err != nil {
		return err
	}
	if len(req.ID) == 0 || string(req.ID) == "null" {
		return nil
	}
	var result any
	switch req.Method {
	case "initialize":
		result = map[string]any{
			"protocolVersion": ProtocolVersion,
			"serverInfo":      map[string]any{"name": "fake", "version": "1"},
			"capabilities":    map[string]any{},
		}
	case "tasks/cancel":
		tr.mu.Lock()
		tr.cancelled = append(tr.cancelled, req.Params.TaskID)
		tr.mu.Unlock()
		result = map[string]any{"taskId": req.Params.TaskID, "status": "cancelled"}
	default:
		result = map[string]any{}
	}
	reply, err := json.Marshal(map[string]any{
		"jsonrpc": "2.0",
		"id":      req.ID,
		"result":  result,
	})
	if err != nil {
		return err
	}
	tr.recvCh <- reply
	return nil
}

func (tr *taskPollTestTransport) Recv() ([]byte, error) {
	msg, ok := <-tr.recvCh
	if !ok {
		return nil, io.EOF
	}
	return msg, nil
}

func (tr *taskPollTestTransport) Close() error {
	tr.closeOnce.Do(func() { close(tr.recvCh) })
	return nil
}

func (tr *taskPollTestTransport) Info() string { return "task-poll-test" }

func (tr *taskPollTestTransport) cancelledIDs() []string {
	tr.mu.Lock()
	defer tr.mu.Unlock()
	out := make([]string, len(tr.cancelled))
	copy(out, tr.cancelled)
	return out
}

func newTaskPollTestClient(t *testing.T) (*Client, *taskPollTestTransport) {
	t.Helper()
	tr := newTaskPollTestTransport()
	ctx, cancel := context.WithTimeout(context.Background(), 5*time.Second)
	defer cancel()
	c, err := NewWithOptions(ctx, tr, Options{
		ClientName:    "mcpx",
		ClientVersion: "test",
		Preference:    ForceLegacy,
	})
	if err != nil {
		t.Fatalf("NewWithOptions: %v", err)
	}
	t.Cleanup(func() { _ = c.Close() })
	return c, tr
}

// TestTaskPollErrorClassifiesCallDeadlineBeforeWallClock verifies the
// timer-slack edge case: when the task's per-request context expires with
// context.DeadlineExceeded while the caller context is still live and
// time.Now() is still slightly before deadline, taskPollError must classify
// it as a TTL timeout and send tasks/cancel rather than leaking raw
// context.DeadlineExceeded.
func TestTaskPollErrorClassifiesCallDeadlineBeforeWallClock(t *testing.T) {
	c, tr := newTaskPollTestClient(t)
	futureDeadline := time.Now().Add(time.Minute)

	got := c.taskPollError(context.Background(), context.DeadlineExceeded, "req", "task-slack", futureDeadline, context.DeadlineExceeded)
	if got == nil || !strings.Contains(got.Error(), "did not finish within its TTL") {
		t.Fatalf("taskPollError() = %v, want TTL error", got)
	}
	ids := tr.cancelledIDs()
	if len(ids) != 1 || ids[0] != "task-slack" {
		t.Fatalf("cancelled tasks = %v, want [task-slack]", ids)
	}
}

func TestTaskPollErrorCallerContextWinsAndZeroDeadlinePreservesErr(t *testing.T) {
	t.Run("caller cancellation wins over task deadline", func(t *testing.T) {
		c, tr := newTaskPollTestClient(t)
		ctx, cancel := context.WithCancel(context.Background())
		cancel()

		got := c.taskPollError(ctx, context.DeadlineExceeded, "req", "task-cancel", time.Now().Add(-time.Second), context.DeadlineExceeded)
		if !errors.Is(got, context.Canceled) {
			t.Fatalf("taskPollError() = %v, want context.Canceled", got)
		}
		ids := tr.cancelledIDs()
		if len(ids) != 1 || ids[0] != "task-cancel" {
			t.Fatalf("cancelled tasks = %v, want [task-cancel]", ids)
		}
	})

	t.Run("zero deadline never classifies as TTL", func(t *testing.T) {
		c, tr := newTaskPollTestClient(t)
		sentinel := errors.New("upstream error")

		got := c.taskPollError(context.Background(), context.DeadlineExceeded, "req", "task-zero", time.Time{}, sentinel)
		if !errors.Is(got, sentinel) {
			t.Fatalf("taskPollError() = %v, want %v", got, sentinel)
		}
		if ids := tr.cancelledIDs(); len(ids) != 0 {
			t.Fatalf("cancelled tasks = %v, want none", ids)
		}
	})

	t.Run("non-deadline request error before deadline passes through", func(t *testing.T) {
		c, tr := newTaskPollTestClient(t)
		sentinel := errors.New("rpc failure")

		got := c.taskPollError(context.Background(), nil, "req", "task-err", time.Now().Add(time.Minute), sentinel)
		if !errors.Is(got, sentinel) {
			t.Fatalf("taskPollError() = %v, want %v", got, sentinel)
		}
		if ids := tr.cancelledIDs(); len(ids) != 0 {
			t.Fatalf("cancelled tasks = %v, want none", ids)
		}
	})
}
