package testsupport

import (
	"context"
	"fmt"
	"runtime"
	"testing"
	"time"
)

// TEMPORARY DEBUG (lane 0900-W, #17221): mirror of
// TestReplayTruncatedTraceFailsTheCall with goroutine dumps on error.
func TestDebugReplayTraceDump(t *testing.T) {
	dump := func(stage string, err error) {
		fmt.Printf("STALL stage=%s err=%v\n", stage, err)
		buf := make([]byte, 1<<20)
		n := runtime.Stack(buf, true)
		fmt.Printf("GOROUTINES:\n%s\n", buf[:n])
	}
	trace, _, _ := recordSession(t)
	trace.Frames = trace.Frames[:len(trace.Frames)-1]
	rt := NewReplayTransport(trace)
	c := dialReplayClient(t, rt)
	ctx, cancel := context.WithTimeout(context.Background(), 10*time.Second)
	defer cancel()
	if _, err := c.ListTools(ctx); err != nil {
		dump("listtools", err)
		t.Fatal(err)
	}
	first, err := c.CallTool(ctx, "echo", map[string]any{"message": "hello"})
	if err != nil {
		dump("call1", err)
		t.Fatal(err)
	}
	short, shortCancel := context.WithTimeout(context.Background(), 2*time.Second)
	defer shortCancel()
	if _, err := c.CallTool(short, "echo", map[string]any{"message": callText(t, first) + " again"}); err == nil {
		t.Fatal("CallTool succeeded under a trace missing its response")
	}
	_ = c.Close()
}
