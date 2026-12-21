package mcpclient_test

import (
	"context"
	"encoding/json"
	"errors"
	"fmt"
	"strings"
	"sync"
	"testing"

	"github.com/developing-today/code/pkgs/mcpx/internal/mcpclient"
)

func sampleTrace() *mcpclient.CallTrace {
	return &mcpclient.CallTrace{Frames: []mcpclient.CallFrame{
		{Dir: mcpclient.TraceSend, Msg: json.RawMessage(`{"jsonrpc":"2.0","id":1,"method":"tools/list"}`)},
		{Dir: mcpclient.TraceRecv, Msg: json.RawMessage(`{"jsonrpc":"2.0","id":1,"result":{"tools":[]}}`)},
		{Dir: mcpclient.TraceSend, Msg: json.RawMessage(`{"jsonrpc":"2.0","method":"notifications/initialized"}`)},
	}}
}

func TestCallTraceRoundTrip(t *testing.T) {
	data, err := sampleTrace().Marshal()
	if err != nil {
		t.Fatal(err)
	}
	back, err := mcpclient.UnmarshalCallTrace(data)
	if err != nil {
		t.Fatal(err)
	}
	if back.Format != mcpclient.CallTraceFormat {
		t.Fatalf("format = %q, want %q", back.Format, mcpclient.CallTraceFormat)
	}
	want := sampleTrace()
	if len(back.Frames) != len(want.Frames) {
		t.Fatalf("frames = %d, want %d", len(back.Frames), len(want.Frames))
	}
	for i, f := range back.Frames {
		if f.Dir != want.Frames[i].Dir || string(f.Msg) != string(want.Frames[i].Msg) {
			t.Fatalf("frame %d = %s %s, want %s %s", i, f.Dir, f.Msg, want.Frames[i].Dir, want.Frames[i].Msg)
		}
	}
}

func TestUnmarshalCallTraceRejects(t *testing.T) {
	cases := map[string]string{
		"unknown version": `{"format":"mcpx-call-trace/v99","frames":[{"dir":"send","msg":{}}]}`,
		"missing version": `{"frames":[{"dir":"send","msg":{}}]}`,
		"no frames":       `{"format":"mcpx-call-trace/v1","frames":[]}`,
		"bad direction":   `{"format":"mcpx-call-trace/v1","frames":[{"dir":"sideways","msg":{}}]}`,
		"frame not json":  `{"format":"mcpx-call-trace/v1","frames":[{"dir":"send","msg":}]}`,
		"not json at all": `hello`,
	}
	for name, data := range cases {
		if _, err := mcpclient.UnmarshalCallTrace([]byte(data)); err == nil {
			t.Errorf("%s: UnmarshalCallTrace accepted %s", name, data)
		}
	}
}

// stubTransport is a Transport with scripted outcomes, for recorder
// tests that must control exactly which frames the inner transport
// accepts.
type stubTransport struct {
	sendErr error
	recvQ   [][]byte
	recvErr error
}

func (s *stubTransport) Send(context.Context, []byte) error { return s.sendErr }
func (s *stubTransport) Recv() ([]byte, error) {
	if len(s.recvQ) == 0 {
		return nil, s.recvErr
	}
	msg := s.recvQ[0]
	s.recvQ = s.recvQ[1:]
	return msg, nil
}
func (s *stubTransport) Close() error { return nil }
func (s *stubTransport) Info() string { return "stub" }

var _ mcpclient.Transport = (*stubTransport)(nil)

func TestRecordTransportRecordsAcceptedFramesInOrder(t *testing.T) {
	inner := &stubTransport{recvQ: [][]byte{
		[]byte(`{"jsonrpc":"2.0","id":1,"result":{}}`),
		[]byte(`{"jsonrpc":"2.0","method":"notifications/message"}`),
	}}
	rec := mcpclient.NewRecordTransport(inner)
	ctx := context.Background()

	if err := rec.Send(ctx, []byte(`{"jsonrpc":"2.0","id":1,"method":"tools/list"}`)); err != nil {
		t.Fatal(err)
	}
	if _, err := rec.Recv(); err != nil {
		t.Fatal(err)
	}
	if _, err := rec.Recv(); err != nil {
		t.Fatal(err)
	}
	if err := rec.Send(ctx, []byte(`{"jsonrpc":"2.0","method":"notifications/initialized"}`)); err != nil {
		t.Fatal(err)
	}

	trace := rec.Trace()
	if trace.Format != mcpclient.CallTraceFormat {
		t.Fatalf("format = %q", trace.Format)
	}
	wantDirs := []mcpclient.TraceDir{mcpclient.TraceSend, mcpclient.TraceRecv, mcpclient.TraceRecv, mcpclient.TraceSend}
	if len(trace.Frames) != len(wantDirs) {
		t.Fatalf("frames = %d, want %d", len(trace.Frames), len(wantDirs))
	}
	for i, dir := range wantDirs {
		if trace.Frames[i].Dir != dir {
			t.Fatalf("frame %d dir = %s, want %s", i, trace.Frames[i].Dir, dir)
		}
	}
	if !strings.Contains(rec.Info(), "stub") {
		t.Fatalf("Info = %q, want it to name the wrapped transport", rec.Info())
	}

	// The returned trace is a copy: clearing it must not reach back
	// into the recorder.
	trace.Frames[0].Msg = json.RawMessage(`{}`)
	if got := rec.Trace().Frames[0].Msg; strings.Contains(string(got), `"method":"tools/list"`) == false {
		t.Fatalf("recorder frame changed through the returned trace: %s", got)
	}
}

func TestRecordTransportSkipsFailedFrames(t *testing.T) {
	boom := errors.New("boom")
	ctx := context.Background()

	rec := mcpclient.NewRecordTransport(&stubTransport{sendErr: boom, recvErr: boom})
	if err := rec.Send(ctx, []byte(`{"jsonrpc":"2.0","id":1,"method":"tools/list"}`)); !errors.Is(err, boom) {
		t.Fatalf("Send err = %v, want boom", err)
	}
	if _, err := rec.Recv(); !errors.Is(err, boom) {
		t.Fatalf("Recv err = %v, want boom", err)
	}
	if n := len(rec.Trace().Frames); n != 0 {
		t.Fatalf("recorded %d frames from a transport that accepted none", n)
	}
}

// syncReplyTransport delivers a synchronous reply to a goroutine blocked in
// Recv and waits until the caller signals that Recv has returned before
// returning nil from Send. This deterministically forces the worst-case
// interleaving where Recv finishes recording before Send returns.
type syncReplyTransport struct {
	recvCh   chan []byte
	recvDone chan struct{}
	closed   chan struct{}
	once     sync.Once
}

func newSyncReplyTransport() *syncReplyTransport {
	return &syncReplyTransport{
		recvCh:   make(chan []byte, 1),
		recvDone: make(chan struct{}, 1),
		closed:   make(chan struct{}),
	}
}

func (s *syncReplyTransport) Send(ctx context.Context, msg []byte) error {
	var req struct {
		ID int `json:"id"`
	}
	if err := json.Unmarshal(msg, &req); err != nil {
		return err
	}
	reply := []byte(fmt.Sprintf(`{"jsonrpc":"2.0","id":%d,"result":{"ok":true}}`, req.ID))
	select {
	case s.recvCh <- reply:
	case <-ctx.Done():
		return ctx.Err()
	}
	select {
	case <-s.recvDone:
		return nil
	case <-ctx.Done():
		return ctx.Err()
	}
}

func (s *syncReplyTransport) Recv() ([]byte, error) {
	select {
	case msg := <-s.recvCh:
		return msg, nil
	case <-s.closed:
		return nil, errors.New("closed")
	}
}

func (s *syncReplyTransport) Close() error {
	s.once.Do(func() { close(s.closed) })
	return nil
}

func (s *syncReplyTransport) Info() string { return "sync-reply" }

func TestRecordTransportOrdersSendBeforeSynchronousReply(t *testing.T) {
	// Oracle: even when the inner transport delivers the reply and Recv()
	// completes BEFORE inner.Send() returns nil, RecordTransport MUST record
	// every TraceSend(id) strictly before its causal TraceRecv(id).
	const rounds = 50
	inner := newSyncReplyTransport()
	defer func() {
		if err := inner.Close(); err != nil {
			t.Errorf("close inner transport: %v", err)
		}
	}()
	rec := mcpclient.NewRecordTransport(inner)

	ctx := context.Background()
	errCh := make(chan error, 1)
	go func() {
		for i := 1; i <= rounds; i++ {
			if _, err := rec.Recv(); err != nil {
				errCh <- err
				return
			}
			inner.recvDone <- struct{}{}
		}
		errCh <- nil
	}()

	for i := 1; i <= rounds; i++ {
		req := []byte(fmt.Sprintf(`{"jsonrpc":"2.0","id":%d,"method":"ping"}`, i))
		if err := rec.Send(ctx, req); err != nil {
			t.Fatalf("round %d Send: %v", i, err)
		}
	}
	if err := <-errCh; err != nil {
		t.Fatalf("Recv loop: %v", err)
	}

	trace := rec.Trace()
	if got, want := len(trace.Frames), 2*rounds; got != want {
		t.Fatalf("recorded %d frames, want %d", got, want)
	}
	for i := 0; i < rounds; i++ {
		sendFrame := trace.Frames[2*i]
		recvFrame := trace.Frames[2*i+1]
		if sendFrame.Dir != mcpclient.TraceSend || recvFrame.Dir != mcpclient.TraceRecv {
			t.Fatalf("round %d causal order inverted: frame[%d]=%s (%s), frame[%d]=%s (%s)",
				i+1, 2*i, sendFrame.Dir, sendFrame.Msg, 2*i+1, recvFrame.Dir, recvFrame.Msg)
		}
		wantID := fmt.Sprintf(`"id":%d`, i+1)
		if !strings.Contains(string(sendFrame.Msg), wantID) || !strings.Contains(string(recvFrame.Msg), wantID) {
			t.Fatalf("round %d id mismatch: send=%s recv=%s", i+1, sendFrame.Msg, recvFrame.Msg)
		}
	}
}

type gatedSendTransport struct {
	mu       sync.Mutex
	handlers map[string]func(ctx context.Context, msg []byte) error
	recvCh   chan []byte
}

func (g *gatedSendTransport) Send(ctx context.Context, msg []byte) error {
	var env struct {
		ID string `json:"id"`
	}
	_ = json.Unmarshal(msg, &env)
	g.mu.Lock()
	h := g.handlers[env.ID]
	g.mu.Unlock()
	if h != nil {
		return h(ctx, msg)
	}
	return nil
}

func (g *gatedSendTransport) Recv() ([]byte, error) {
	msg, ok := <-g.recvCh
	if !ok {
		return nil, errors.New("closed")
	}
	return msg, nil
}

func (g *gatedSendTransport) Close() error { return nil }
func (g *gatedSendTransport) Info() string { return "gated" }

func TestRecordTransportFailedSendOmitsSlotWithoutBlockingLaterFrames(t *testing.T) {
	// Oracle: a reserved Send slot that fails with an error or panics MUST be
	// rolled back and omitted from Trace() without blocking or leaving holes
	// before later committed Send/Recv frames.
	t.Run("error", func(t *testing.T) {
		boom := errors.New("send-a-failed")
		aStarted := make(chan struct{})
		aRelease := make(chan struct{})
		inner := &gatedSendTransport{
			recvCh: make(chan []byte, 1),
			handlers: map[string]func(context.Context, []byte) error{
				"A": func(context.Context, []byte) error {
					close(aStarted)
					<-aRelease
					return boom
				},
				"B": func(context.Context, []byte) error {
					return nil
				},
			},
		}
		rec := mcpclient.NewRecordTransport(inner)
		ctx := context.Background()

		aErrCh := make(chan error, 1)
		go func() {
			aErrCh <- rec.Send(ctx, []byte(`{"jsonrpc":"2.0","id":"A","method":"fail"}`))
		}()
		<-aStarted

		if err := rec.Send(ctx, []byte(`{"jsonrpc":"2.0","id":"B","method":"ok"}`)); err != nil {
			t.Fatalf("Send B: %v", err)
		}
		inner.recvCh <- []byte(`{"jsonrpc":"2.0","id":"B","result":{}}`)
		if _, err := rec.Recv(); err != nil {
			t.Fatalf("Recv B: %v", err)
		}

		close(aRelease)
		if err := <-aErrCh; !errors.Is(err, boom) {
			t.Fatalf("Send A err = %v, want %v", err, boom)
		}

		trace := rec.Trace()
		if len(trace.Frames) != 2 {
			t.Fatalf("frames = %d, want 2 (only Send B and Recv B): %+v", len(trace.Frames), trace.Frames)
		}
		if trace.Frames[0].Dir != mcpclient.TraceSend || !strings.Contains(string(trace.Frames[0].Msg), `"id":"B"`) {
			t.Fatalf("frame[0] = %s %s, want Send B", trace.Frames[0].Dir, trace.Frames[0].Msg)
		}
		if trace.Frames[1].Dir != mcpclient.TraceRecv || !strings.Contains(string(trace.Frames[1].Msg), `"id":"B"`) {
			t.Fatalf("frame[1] = %s %s, want Recv B", trace.Frames[1].Dir, trace.Frames[1].Msg)
		}
	})

	t.Run("panic", func(t *testing.T) {
		inner := &gatedSendTransport{
			recvCh: make(chan []byte, 1),
			handlers: map[string]func(context.Context, []byte) error{
				"A": func(context.Context, []byte) error {
					panic("inner transport panic")
				},
			},
		}
		rec := mcpclient.NewRecordTransport(inner)
		ctx := context.Background()

		var panicked bool
		func() {
			defer func() {
				if recover() != nil {
					panicked = true
				}
			}()
			_ = rec.Send(ctx, []byte(`{"jsonrpc":"2.0","id":"A","method":"panic"}`))
		}()
		if !panicked {
			t.Fatal("expected inner Send panic to propagate")
		}

		if err := rec.Send(ctx, []byte(`{"jsonrpc":"2.0","id":"B","method":"ok"}`)); err != nil {
			t.Fatalf("Send B after panic: %v", err)
		}
		inner.recvCh <- []byte(`{"jsonrpc":"2.0","id":"B","result":{}}`)
		if _, err := rec.Recv(); err != nil {
			t.Fatalf("Recv B after panic: %v", err)
		}

		trace := rec.Trace()
		if len(trace.Frames) != 2 {
			t.Fatalf("frames = %d, want 2: %+v", len(trace.Frames), trace.Frames)
		}
		if !strings.Contains(string(trace.Frames[0].Msg), `"id":"B"`) || !strings.Contains(string(trace.Frames[1].Msg), `"id":"B"`) {
			t.Fatalf("unexpected frames after panic rollback: %+v", trace.Frames)
		}
	})
}

func TestRecordTransportConcurrentTraceNeverLeaksPendingSlots(t *testing.T) {
	// Oracle: Trace() called while Send A is mid-flight MUST NOT expose pending
	// slot A; after A commits, A MUST appear strictly before B; after A fails, A
	// MUST remain absent.
	for _, tc := range []struct {
		name    string
		sendErr error
	}{
		{name: "succeeds", sendErr: nil},
		{name: "fails", sendErr: errors.New("late-fail")},
	} {
		t.Run(tc.name, func(t *testing.T) {
			aStarted := make(chan struct{})
			aRelease := make(chan struct{})
			inner := &gatedSendTransport{
				recvCh: make(chan []byte, 1),
				handlers: map[string]func(context.Context, []byte) error{
					"A": func(context.Context, []byte) error {
						close(aStarted)
						<-aRelease
						return tc.sendErr
					},
				},
			}
			rec := mcpclient.NewRecordTransport(inner)
			ctx := context.Background()

			aDone := make(chan error, 1)
			go func() {
				aDone <- rec.Send(ctx, []byte(`{"jsonrpc":"2.0","id":"A","method":"a"}`))
			}()
			<-aStarted

			if err := rec.Send(ctx, []byte(`{"jsonrpc":"2.0","id":"B","method":"b"}`)); err != nil {
				t.Fatalf("Send B: %v", err)
			}

			mid := rec.Trace()
			if len(mid.Frames) != 1 || !strings.Contains(string(mid.Frames[0].Msg), `"id":"B"`) {
				t.Fatalf("mid-flight Trace() leaked pending slot or missed B: %+v", mid.Frames)
			}

			close(aRelease)
			if err := <-aDone; !errors.Is(err, tc.sendErr) {
				t.Fatalf("Send A err = %v, want %v", err, tc.sendErr)
			}

			after := rec.Trace()
			if tc.sendErr == nil {
				if len(after.Frames) != 2 {
					t.Fatalf("post-commit frames = %d, want 2", len(after.Frames))
				}
				if !strings.Contains(string(after.Frames[0].Msg), `"id":"A"`) ||
					!strings.Contains(string(after.Frames[1].Msg), `"id":"B"`) {
					t.Fatalf("post-commit order wrong: [0]=%s [1]=%s", after.Frames[0].Msg, after.Frames[1].Msg)
				}
			} else {
				if len(after.Frames) != 1 || !strings.Contains(string(after.Frames[0].Msg), `"id":"B"`) {
					t.Fatalf("post-fail Trace() unexpected frames: %+v", after.Frames)
				}
			}
		})
	}
}

func TestRecordTransportDeepCopiesPayloads(t *testing.T) {
	// Oracle: mutating caller input slices (during or after Send), mutating
	// Recv's returned slice, or mutating bytes inside trace.Frames[i].Msg MUST
	// NEVER mutate recorded bytes returned by subsequent rec.Trace() calls.
	origReq := `{"jsonrpc":"2.0","id":1,"method":"tools/list"}`
	origResp := `{"jsonrpc":"2.0","id":1,"result":{"tools":[]}}`
	recvBuf := []byte(origResp)

	inner := &gatedSendTransport{
		recvCh: make(chan []byte, 1),
		handlers: map[string]func(context.Context, []byte) error{
			"": func(_ context.Context, msg []byte) error {
				// Mutate caller buffer during Send to verify copy happens before inner.Send.
				if len(msg) > 0 {
					msg[0] = 'X'
				}
				return nil
			},
		},
	}
	rec := mcpclient.NewRecordTransport(inner)

	reqBuf := []byte(origReq)
	if err := rec.Send(context.Background(), reqBuf); err != nil {
		t.Fatalf("Send: %v", err)
	}
	for i := range reqBuf {
		reqBuf[i] = 'Z'
	}

	inner.recvCh <- recvBuf
	gotRecv, err := rec.Recv()
	if err != nil {
		t.Fatalf("Recv: %v", err)
	}
	for i := range gotRecv {
		gotRecv[i] = 'Y'
	}

	firstTrace := rec.Trace()
	if len(firstTrace.Frames) != 2 {
		t.Fatalf("frames = %d, want 2", len(firstTrace.Frames))
	}
	// Mutate returned trace slices in-place.
	firstTrace.Frames[0].Msg[0] = '!'
	firstTrace.Frames[1].Msg[0] = '?'

	secondTrace := rec.Trace()
	if string(secondTrace.Frames[0].Msg) != origReq {
		t.Fatalf("recorded Send mutated: got %q, want %q", secondTrace.Frames[0].Msg, origReq)
	}
	if string(secondTrace.Frames[1].Msg) != origResp {
		t.Fatalf("recorded Recv mutated: got %q, want %q", secondTrace.Frames[1].Msg, origResp)
	}
}

type stressInstantTransport struct {
	recvCh chan []byte
	closed chan struct{}
	once   sync.Once
}

func (s *stressInstantTransport) Send(_ context.Context, msg []byte) error {
	var req struct {
		ID   int  `json:"id"`
		Fail bool `json:"fail"`
	}
	if err := json.Unmarshal(msg, &req); err != nil {
		return err
	}
	if req.Fail {
		return errors.New("injected failure")
	}
	s.recvCh <- []byte(fmt.Sprintf(`{"jsonrpc":"2.0","id":%d,"result":{}}`, req.ID))
	return nil
}

func (s *stressInstantTransport) Recv() ([]byte, error) {
	select {
	case msg := <-s.recvCh:
		return msg, nil
	case <-s.closed:
		return nil, errors.New("closed")
	}
}

func (s *stressInstantTransport) Close() error {
	s.once.Do(func() { close(s.closed) })
	return nil
}

func (s *stressInstantTransport) Info() string { return "stress-instant" }

func TestRecordTransportConcurrentStressProperty(t *testing.T) {
	// Oracle (property): across 100 concurrent rounds mixing succeeding instant-
	// reply sends, failing sends, and concurrent Trace() readers, every succeeded
	// ID k appears once as TraceSend and once as TraceRecv with
	// index(TraceSend(k)) < index(TraceRecv(k)), and zero failed IDs ever appear.
	const (
		rounds     = 100
		numSenders = 8
	)
	for r := 0; r < rounds; r++ {
		inner := &stressInstantTransport{
			recvCh: make(chan []byte, numSenders),
			closed: make(chan struct{}),
		}
		rec := mcpclient.NewRecordTransport(inner)

		wantOK := 0
		failedIDs := make(map[int]bool)
		for id := 1; id <= numSenders; id++ {
			if id%3 == 0 {
				failedIDs[id] = true
			} else {
				wantOK++
			}
		}

		recvErrCh := make(chan error, 1)
		go func() {
			for i := 0; i < wantOK; i++ {
				if _, err := rec.Recv(); err != nil {
					recvErrCh <- err
					return
				}
			}
			recvErrCh <- nil
		}()

		stopReaders := make(chan struct{})
		readerErrCh := make(chan error, 1)
		go func() {
			for {
				select {
				case <-stopReaders:
					readerErrCh <- nil
					return
				default:
					snap := rec.Trace()
					for _, f := range snap.Frames {
						if !json.Valid(f.Msg) {
							readerErrCh <- fmt.Errorf("round %d: invalid JSON in mid-flight Trace(): %q", r, f.Msg)
							return
						}
						var env struct {
							ID int `json:"id"`
						}
						if err := json.Unmarshal(f.Msg, &env); err == nil && failedIDs[env.ID] {
							readerErrCh <- fmt.Errorf("round %d: failed id %d leaked into mid-flight Trace()", r, env.ID)
							return
						}
					}
				}
			}
		}()

		var wg sync.WaitGroup
		for id := 1; id <= numSenders; id++ {
			wg.Add(1)
			go func(id int) {
				defer wg.Done()
				fail := failedIDs[id]
				msg := []byte(fmt.Sprintf(`{"jsonrpc":"2.0","id":%d,"fail":%t}`, id, fail))
				err := rec.Send(context.Background(), msg)
				if fail && err == nil {
					t.Errorf("round %d id %d: expected Send failure", r, id)
				}
				if !fail && err != nil {
					t.Errorf("round %d id %d: unexpected Send err: %v", r, id, err)
				}
			}(id)
		}
		wg.Wait()
		if err := <-recvErrCh; err != nil {
			close(stopReaders)
			_ = inner.Close()
			t.Fatalf("round %d recv: %v", r, err)
		}
		close(stopReaders)
		if err := <-readerErrCh; err != nil {
			_ = inner.Close()
			t.Fatal(err)
		}
		_ = inner.Close()

		trace := rec.Trace()
		if got, want := len(trace.Frames), 2*wantOK; got != want {
			t.Fatalf("round %d: frames = %d, want %d", r, got, want)
		}
		sendIdx := make(map[int]int, wantOK)
		recvIdx := make(map[int]int, wantOK)
		for i, f := range trace.Frames {
			var env struct {
				ID int `json:"id"`
			}
			if err := json.Unmarshal(f.Msg, &env); err != nil {
				t.Fatalf("round %d frame %d unmarshal: %v", r, i, err)
			}
			if failedIDs[env.ID] {
				t.Fatalf("round %d frame %d: failed id %d present in final trace", r, i, env.ID)
			}
			switch f.Dir {
			case mcpclient.TraceSend:
				if prev, dup := sendIdx[env.ID]; dup {
					t.Fatalf("round %d: duplicate TraceSend for id %d at %d and %d", r, env.ID, prev, i)
				}
				sendIdx[env.ID] = i
			case mcpclient.TraceRecv:
				if prev, dup := recvIdx[env.ID]; dup {
					t.Fatalf("round %d: duplicate TraceRecv for id %d at %d and %d", r, env.ID, prev, i)
				}
				recvIdx[env.ID] = i
			}
		}
		for id := 1; id <= numSenders; id++ {
			if failedIDs[id] {
				continue
			}
			si, okS := sendIdx[id]
			ri, okR := recvIdx[id]
			if !okS || !okR {
				t.Fatalf("round %d id %d missing frame (send=%v recv=%v)", r, id, okS, okR)
			}
			if si >= ri {
				t.Fatalf("round %d id %d causal inversion: TraceSend@%d >= TraceRecv@%d", r, id, si, ri)
			}
		}
	}
}
