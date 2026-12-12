package daemon

import (
	"os"
	"path/filepath"
	"testing"

	"github.com/developing-today/code/pkgs/mcpx/internal/config"
)

func TestServerPublishDaemonKeyMatchesPathsNamingMode(t *testing.T) {
	state := t.TempDir()
	t.Setenv("MCPX_STATE_DIR", state)

	configPath := filepath.Join(t.TempDir(), ".mcpx.json")
	if err := os.WriteFile(configPath, []byte("{}"), 0o600); err != nil {
		t.Fatal(err)
	}

	tests := []struct {
		name    string
		sources []string
	}{
		{name: "unkeyed", sources: nil},
		{name: "keyed", sources: []string{configPath}},
	}

	for _, tt := range tests {
		t.Run(tt.name, func(t *testing.T) {
			wantKey := ""
			if len(tt.sources) > 0 {
				wantKey = FingerprintConfig(tt.sources)
			}
			base := Paths{
				State:  state,
				Cache:  state,
				Socket: filepath.Join(state, "daemon.sock"),
				Info:   filepath.Join(state, "daemon.json"),
			}
			paths := base.ForConfig(wantKey)
			srv := &Server{
				cfg:   &config.Config{Path: configPath, Sources: tt.sources},
				paths: paths,
				reg:   &Registry{},
			}

			if err := srv.publish(); err != nil {
				t.Fatal(err)
			}
			info, err := paths.ReadInfo()
			if err != nil {
				t.Fatal(err)
			}
			if info.DaemonKey != wantKey {
				t.Errorf("published daemon key = %q, want %q", info.DaemonKey, wantKey)
			}
			wantPaths := base.ForConfig(info.DaemonKey)
			if paths.Socket != wantPaths.Socket || paths.Info != wantPaths.Info {
				t.Errorf("published info path mode does not match daemon key: paths=%+v key=%q want=%+v", paths, info.DaemonKey, wantPaths)
			}
		})
	}
}
