package ssh

import (
	"context"
	"testing"

	"github.com/developing-today/code/src/identity/configuration"
	"github.com/spf13/cobra"
)

// Regression test for #23354: `identity start ssh` used to be a no-op.
// The leaf command must enter the SSH startup path with the command's
// context/config and return when that startup path returns (cancellation).
func TestStartSshCmdEntersStartupPath(t *testing.T) {
	orig := runSshOnly
	t.Cleanup(func() { runSshOnly = orig })

	ctx, cancel := context.WithCancel(context.Background())
	config := &configuration.SshServerConfiguration{}
	called := false
	runSshOnly = func(gotCtx context.Context, gotConfig *configuration.SshServerConfiguration, cmd *cobra.Command, args []string) {
		called = true
		if gotCtx != ctx {
			t.Errorf("startup received wrong context")
		}
		if gotConfig != config {
			t.Errorf("startup received wrong config")
		}
		<-gotCtx.Done() // block like the real server until cancellation
	}

	cmd := StartSshCmd(ctx, config)
	done := make(chan struct{})
	go func() {
		defer close(done)
		cmd.Run(cmd, nil)
	}()
	cancel()
	<-done
	if !called {
		t.Fatal("identity start ssh returned without entering the SSH startup path")
	}
}
