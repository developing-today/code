package mcpclient

// Spec-gen conformance vectors for #27631 (parent epic #27622), Series 2
// of 3, SSE half: malformed and edge-case server-sent-events frames as
// they arrive from the HTTP transport (docs/http-api.md's event stream
// is the same framing readSSE consumes on the /mcp surface).
//
// Oracle: the SSE line grammar readSSE implements -- data lines join
// with "\n", ":" lines are comments, unknown fields are ignored, an id
// containing NUL is ignored (per the SSE specification, cited in
// readSSE), a data-less event is a priming event and delivers nothing,
// and the final event is flushed at EOF even without its blank line.
// The retry-field rows are the stream-level companions to
// TestParseSSERetry's value table in sse_retry_test.go.

import (
	"context"
	"strings"
	"testing"
	"time"
)

func TestSpecGen27631SSEFrameFixtures(t *testing.T) {
	cases := []struct {
		name     string
		stream   string
		wantData []string
		wantID   string
		wantWait time.Duration
	}{
		{"single data line", "data: {\"a\":1}\n\n", []string{`{"a":1}`}, "", 0},
		{"multi-line data joins with newline", "data: {\"a\":\ndata: 1}\n\n", []string{"{\"a\":\n1}"}, "", 0},
		{"comment keepalive ignored", ": ping\ndata: x\n\n", []string{"x"}, "", 0},
		{"unknown field ignored", "foo: bar\ndata: x\n\n", []string{"x"}, "", 0},
		{"event field does not gate delivery", "event: message\ndata: x\n\n", []string{"x"}, "", 0},
		{"data with no space after colon", "data:x\n\n", []string{"x"}, "", 0},
		{"CRLF line endings", "data: x\r\n\r\n", []string{"x"}, "", 0},
		{"two events in order", "data: one\n\ndata: two\n\n", []string{"one", "two"}, "", 0},
		{"final event flushed at EOF without blank line", "data: x", []string{"x"}, "", 0},
		{"empty stream delivers nothing", "", nil, "", 0},
		{"priming event delivers nothing but sets the cursor", "id: 7\ndata: \n\n", nil, "7", 0},
		{"id is carried on the stream state", "id: 42\ndata: x\n\n", []string{"x"}, "42", 0},
		{"id containing NUL is ignored", "id: a\x00b\ndata: x\n\n", []string{"x"}, "", 0},
		{"non-integer retry is ignored", "retry: 1.5\ndata: x\n\n", []string{"x"}, "", 0},
		{"retry below the ceiling is honoured", "retry: 250\ndata: x\n\n", []string{"x"}, "", 250 * time.Millisecond},
	}
	for _, c := range cases {
		t.Run(c.name, func(t *testing.T) {
			tr := &HTTPTransport{incoming: make(chan inbound, 8), closed: make(chan struct{})}
			st, err := tr.readSSE(context.TODO(), strings.NewReader(c.stream), nil)
			if err != nil {
				t.Fatalf("readSSE: %v", err)
			}
			var got []string
			for {
				select {
				case in := <-tr.incoming:
					got = append(got, string(in.b))
				default:
					goto drained
				}
			}
		drained:
			if strings.Join(got, "|") != strings.Join(c.wantData, "|") {
				t.Errorf("delivered = %q, want %q", got, c.wantData)
			}
			if st.lastID != c.wantID {
				t.Errorf("lastID = %q, want %q", st.lastID, c.wantID)
			}
			if st.retry != c.wantWait {
				t.Errorf("retry = %v, want %v", st.retry, c.wantWait)
			}
		})
	}
}
