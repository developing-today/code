package mcpclient

import (
	"bytes"
	"errors"
	"io"
	"strings"
	"testing"
	"testing/quick"
)

func TestSupervisedStdinFramesAttachmentBoundary(t *testing.T) {
	// Oracle: complete frames survive byte-for-byte; no unterminated suffix
	// from any prior attachment appears in the child's next input.
	property := func(prefix, suffix []byte, chunk uint8) bool {
		prefix = bytes.ReplaceAll(prefix, []byte{'\n'}, []byte{'x'})
		suffix = bytes.ReplaceAll(suffix, []byte{'\n'}, []byte{'x'})
		first := append(append(append([]byte{}, prefix...), '\n'), suffix...)
		var child bytes.Buffer
		if err := copyStdinFrames(&child, &fragmentReader{data: first, chunk: int(chunk) + 1}, len(first)+1); err != nil {
			return false
		}
		if err := copyStdinFrames(&child, strings.NewReader("next\n"), 32); err != nil {
			return false
		}
		want := append(append(append([]byte{}, prefix...), '\n'), []byte("next\n")...)
		return bytes.Equal(child.Bytes(), want)
	}
	if err := quick.Check(property, &quick.Config{MaxCount: 1000}); err != nil {
		t.Fatal(err)
	}
}

type fragmentReader struct {
	data  []byte
	chunk int
}

func (r *fragmentReader) Read(p []byte) (int, error) {
	if len(r.data) == 0 {
		return 0, io.EOF
	}
	if len(p) > r.chunk {
		p = p[:r.chunk]
	}
	n := copy(p, r.data)
	r.data = r.data[n:]
	return n, nil
}

func TestSupervisedStdinFrameLimit(t *testing.T) {
	// Oracle: the exact bound is accepted, oversized frames never reach stdin,
	// including when their prefix spans the bufio reader's internal buffer.
	for _, n := range []int{8, 8192} {
		var child bytes.Buffer
		if err := copyStdinFrames(&child, strings.NewReader(strings.Repeat("x", n-1)+"\n"), n); err != nil || child.Len() != n {
			t.Fatalf("exact bound %d: bytes=%d err=%v", n, child.Len(), err)
		}
		child.Reset()
		if err := copyStdinFrames(&child, strings.NewReader(strings.Repeat("x", n)+"\n"), n); err == nil || child.Len() != 0 {
			t.Fatalf("over bound %d: bytes=%d err=%v", n, child.Len(), err)
		}
	}
}

type shortFrameWriter struct{}

func (shortFrameWriter) Write(p []byte) (int, error) { return len(p) - 1, nil }

func TestSupervisedStdinFramesRejectShortWrite(t *testing.T) {
	// Oracle: a successful short child-pipe write is still contamination,
	// never silently followed by another attachment's bytes.
	if err := copyStdinFrames(shortFrameWriter{}, strings.NewReader("frame\n"), 32); !errors.Is(err, io.ErrShortWrite) {
		t.Fatalf("short write = %v", err)
	}
}
