package all

import (
	"context"
	"strings"
	"testing"

	"github.com/developing-today/code/src/identity/configuration"
)

func TestStartSshCommandDoesNotReportSuccessWithoutStartingServer(t *testing.T) {
	start := StartAllCmd(context.Background(), &configuration.SshServerConfiguration{})
	start.SetArgs([]string{"ssh"})

	err := start.Execute()
	if err == nil {
		t.Fatal("identity start ssh returned success without starting the SSH server")
	}
	if !strings.Contains(err.Error(), "standalone SSH startup is disabled") {
		t.Fatalf("expected explicit disabled-command error, got %v", err)
	}
}
