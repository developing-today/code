package mcpclient

import (
	"fmt"
	"io"
	"net"
	"os"
	"syscall"
	"testing"
)

// Oracle: a dropped peer is stale. A deadline on an open peer, a permission
// failure or a protocol refusal must never authorize socket removal.
func TestSupervisorScanClassifiesWrappedSocketErrors(t *testing.T) {
	for _, tc := range []struct {
		err   error
		stale bool
	}{
		{syscall.ENOTCONN, true},
		{syscall.ECONNRESET, true},
		{syscall.EPIPE, true},
		{io.EOF, true},
		{os.ErrDeadlineExceeded, false},
		{syscall.EACCES, false},
		{&supervisorRefusal{msg: "supervisor in use"}, false},
	} {
		err := fmt.Errorf("supervisor terminate: %w", &net.OpError{
			Op: "write", Net: "unix", Err: os.NewSyscallError("write", tc.err),
		})
		if got := isStaleSocketErr(err); got != tc.stale {
			t.Errorf("isStaleSocketErr(%v) = %v, want %v", err, got, tc.stale)
		}
	}
}
