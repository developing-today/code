package testsupport

import (
	"context"
	"errors"
	"testing"
	"time"

	"github.com/developing-today/code/pkgs/mcpx/internal/mcpclient"
)

// The transport contract Send carries a context because Send is
// synchronous: a caller reaches its own timeout only if Send returns
// when the context ends (mcpclient's TestAHungServerDoesNotOutliveTheCallTimeout
// states the rule for the HTTP transport). ReplayTransport's Send
// waits on the recorded interleave — while the recording's next frame
// is a server frame nobody has consumed, or any other stall in the
// lock-step — and that wait must honour the context too. #17221's
// ubuntu stress failure was a first call that sat out its whole 10s
// context inside the replay because the wait could not be cancelled.
//
// The oracle for every case here is the context, not the clock: each
// Send runs on a goroutine and the test fails if it has not returned
// shortly after its context ends.

// blockedSendTrace returns a recording whose first frame is a server
// frame, so any client Send must wait until a Recv consumes it.
func blockedSendTrace() *mcpclient.CallTrace {
	return &mcpclient.CallTrace{Frames: []mcpclient.CallFrame{
		{Dir: mcpclient.TraceRecv, Msg: []byte(`{"jsonrpc":"2.0","id":1,"result":{}}`)},
		{Dir: mcpclient.TraceSend, Msg: []byte(`{"jsonrpc":"2.0","id":1,"method":"ping"}`)},
	}}
}

var pingFrame = []byte(`{"jsonrpc":"2.0","id":1,"method":"ping"}`)

func sendAsync(rt *ReplayTransport, ctx context.Context, msg []byte) chan error {
	done := make(chan error, 1)
	go func() { done <- rt.Send(ctx, msg) }()
	return done
}

func TestReplaySendHonoursContextDeadlineWhileWaitingOnTheInterleave(t *testing.T) {
	rt := NewReplayTransport(blockedSendTrace())
	defer func() { _ = rt.Close() }()

	ctx, cancel := context.WithTimeout(context.Background(), 200*time.Millisecond)
	defer cancel()
	select {
	case err := <-sendAsync(rt, ctx, pingFrame):
		if !errors.Is(err, context.DeadlineExceeded) {
			t.Fatalf("Send err = %v, want context.DeadlineExceeded", err)
		}
	case <-time.After(5 * time.Second):
		t.Fatal("Send outlived its context while waiting on the interleave")
	}
}

func TestReplaySendHonoursContextCancelWhileWaitingOnTheInterleave(t *testing.T) {
	rt := NewReplayTransport(blockedSendTrace())
	defer func() { _ = rt.Close() }()

	ctx, cancel := context.WithCancel(context.Background())
	done := sendAsync(rt, ctx, pingFrame)
	// Let Send settle into its wait, then cancel: the wait must end
	// with the context's error, not with the interleave.
	time.Sleep(100 * time.Millisecond)
	cancel()
	select {
	case err := <-done:
		if !errors.Is(err, context.Canceled) {
			t.Fatalf("Send err = %v, want context.Canceled", err)
		}
	case <-time.After(5 * time.Second):
		t.Fatal("Send outlived its context while waiting on the interleave")
	}
}

func TestReplaySendContextExpiryDoesNotPoisonTheReplay(t *testing.T) {
	rt := NewReplayTransport(blockedSendTrace())
	defer func() { _ = rt.Close() }()

	ctx, cancel := context.WithTimeout(context.Background(), 100*time.Millisecond)
	defer cancel()
	if err := rt.Send(ctx, pingFrame); !errors.Is(err, context.DeadlineExceeded) {
		t.Fatalf("Send err = %v, want context.DeadlineExceeded", err)
	}
	// The caller's deadline is not a divergence: the recording is
	// intact, the owed server frame still Recvs, and a fresh Send of
	// the recorded client frame still matches.
	msg, err := rt.Recv()
	if err != nil {
		t.Fatalf("Recv after a context-expired Send: %v", err)
	}
	if string(msg) != `{"jsonrpc":"2.0","id":1,"result":{}}` {
		t.Fatalf("Recv = %s, want the recorded server frame", msg)
	}
	if err := rt.Send(context.Background(), pingFrame); err != nil {
		t.Fatalf("Send after Recv unblocked the interleave: %v", err)
	}
	if err := rt.Finish(); err != nil {
		t.Fatalf("Finish after the completed interleave: %v", err)
	}
}

func TestReplaySendWaitingOnTheInterleaveStillCompletesWhenRecvLands(t *testing.T) {
	rt := NewReplayTransport(blockedSendTrace())
	defer func() { _ = rt.Close() }()

	ctx, cancel := context.WithTimeout(context.Background(), 10*time.Second)
	defer cancel()
	done := sendAsync(rt, ctx, pingFrame)
	// Give Send a moment to reach its wait, then consume the server
	// frame: the interleave advances and the waiting Send must match
	// its recorded frame and return success, not the context error.
	time.Sleep(100 * time.Millisecond)
	if _, err := rt.Recv(); err != nil {
		t.Fatalf("Recv: %v", err)
	}
	select {
	case err := <-done:
		if err != nil {
			t.Fatalf("Send err = %v, want nil once the interleave advanced", err)
		}
	case <-time.After(5 * time.Second):
		t.Fatal("Send never returned after the interleave advanced")
	}
	if err := rt.Finish(); err != nil {
		t.Fatalf("Finish: %v", err)
	}
}
