package cmd

import (
	"bytes"
	"os"
	"path/filepath"
	"testing"

	"github.com/charmbracelet/charm/testserver"
)

// NOTE: these tests drive the commands through RootCmd. Calling
// Execute() on a subcommand delegates to the root command in cobra,
// which then runs the root's own RunE (printing help) instead of the
// subcommand — the subcommand's SetArgs/SetIn/SetOut are ignored.

func TestImportKeysFromStdin(t *testing.T) {
	c := testserver.SetupTestServer(t)

	var r bytes.Buffer
	RootCmd.SetArgs([]string{"backup-keys", "-o", "-"})
	RootCmd.SetOut(&r)
	if err := RootCmd.Execute(); err != nil {
		t.Fatal(err)
	}

	dd, _ := c.DataPath()
	if err := os.RemoveAll(dd); err != nil {
		t.Fatal(err)
	}

	RootCmd.SetIn(&r)
	RootCmd.SetArgs([]string{"import-keys", "-f", "-"})
	if err := RootCmd.Execute(); err != nil {
		t.Fatal(err)
	}

	if _, err := os.Stat(filepath.Join(dd, "charm_ed25519")); err != nil {
		t.Fatal(err)
	}
	if _, err := os.Stat(filepath.Join(dd, "charm_ed25519.pub")); err != nil {
		t.Fatal(err)
	}
}

func TestImportKeysFromFile(t *testing.T) {
	c := testserver.SetupTestServer(t)

	f := filepath.Join(t.TempDir(), "backup.tar")

	RootCmd.SetArgs([]string{"backup-keys", "-o", f})
	if err := RootCmd.Execute(); err != nil {
		t.Fatal(err)
	}

	dd, _ := c.DataPath()
	if err := os.RemoveAll(dd); err != nil {
		t.Fatal(err)
	}

	RootCmd.SetArgs([]string{"import-keys", "-f", f})
	if err := RootCmd.Execute(); err != nil {
		t.Fatal(err)
	}

	if _, err := os.Stat(filepath.Join(dd, "charm_ed25519")); err != nil {
		t.Fatal(err)
	}
	if _, err := os.Stat(filepath.Join(dd, "charm_ed25519.pub")); err != nil {
		t.Fatal(err)
	}
}
