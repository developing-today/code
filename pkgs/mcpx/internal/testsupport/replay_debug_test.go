package testsupport

import (
	"context"
	"fmt"
	"runtime"
	"testing"
	"time"
)

// TEMPORARY DEBUG (lane 0900-W, #17221): dump trace + goroutines when
// the first replayed ListTools stalls.
func TestDebugReplayTraceDump(t *testing.T) {
	trace, _, _ := recordSession(t)
	for i, f := range trace.Frames {
		fmt.Printf("FRAME %d dir=%s msg=%s\n", i, f.Dir, string(f.Msg))
	}
	trace.Frames = trace.Frames[:len(trace.Frames)-1]
	rt := NewReplayTransport(trace)
	c := dialReplayClient(t, rt)
	ctx, cancel := context.WithTimeout(context.Background(), 4*time.Second)
	defer cancel()
	_, err := c.ListTools(ctx)
	fmt.Printf("LISTTOOLS err=%v\n", err)
	if err != nil {
		buf := make([]byte, 1<<20)
		n := runtime.Stack(buf, true)
		fmt.Printf("GOROUTINES:\n%s\n", buf[:n])
		t.Fatalf("listtools: %v", err)
	}
}
