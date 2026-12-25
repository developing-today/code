package daemon

import (
	"io"
	"log"
	"path/filepath"
	"testing"

	"github.com/developing-today/code/pkgs/mcpx/internal/config"
)

// publish() must not invent a daemon key for a config with no sources:
// FingerprintConfig hashes an empty list to the non-empty SHA-256 prefix
// e3b0c44298fc, while Paths.ForConfig("") names the unkeyed socket and
// info file. A published record carrying that digest advertises a keyed
// daemon that does not exist (#23259).
func TestPublishDaemonKeyMatchesNamingMode(t *testing.T) {
	isolate(t)

	newServer := func(t *testing.T, paths Paths, cfg *config.Config) *Server {
		t.Helper()
		srv, err := NewServer(Options{
			Config:  cfg,
			Paths:   paths,
			Version: "test",
			Logger:  log.New(io.Discard, "", 0),
		})
		if err != nil {
			t.Fatal(err)
		}
		t.Cleanup(srv.reg.Close)
		return srv
	}

	t.Run("unkeyed config publishes an empty daemon key", func(t *testing.T) {
		state := t.TempDir()
		base := Paths{
			State:  state,
			Cache:  filepath.Join(state, "cache"),
			Socket: filepath.Join(state, "daemon.sock"),
			Info:   filepath.Join(state, "daemon.json"),
		}
		cfg := &config.Config{MCPServers: map[string]*config.Server{}}
		srv := newServer(t, base, cfg)
		if err := srv.publish(); err != nil {
			t.Fatal(err)
		}
		info, err := base.ReadInfo()
		if err != nil {
			t.Fatal(err)
		}
		if info.DaemonKey != "" {
			t.Errorf("DaemonKey = %q, want empty for a config with no sources", info.DaemonKey)
		}
		if got := base.ForConfig(info.DaemonKey); got.Socket != base.Socket || got.Info != base.Info {
			t.Errorf("ForConfig(%q) renames the daemon: socket %q info %q, want unkeyed %q %q",
				info.DaemonKey, got.Socket, got.Info, base.Socket, base.Info)
		}
	})

	t.Run("keyed config publishes the sources fingerprint", func(t *testing.T) {
		state := t.TempDir()
		base := Paths{
			State:  state,
			Cache:  filepath.Join(state, "cache"),
			Socket: filepath.Join(state, "daemon.sock"),
			Info:   filepath.Join(state, "daemon.json"),
		}
		cfgPath := writeConfig(t, t.TempDir(), emptyConfig)
		want := FingerprintConfig([]string{cfgPath})
		keyed := base.ForConfig(want)
		cfg := &config.Config{
			Path:       cfgPath,
			Sources:    []string{cfgPath},
			MCPServers: map[string]*config.Server{},
		}
		srv := newServer(t, keyed, cfg)
		if err := srv.publish(); err != nil {
			t.Fatal(err)
		}
		info, err := keyed.ReadInfo()
		if err != nil {
			t.Fatal(err)
		}
		if info.DaemonKey != want {
			t.Errorf("DaemonKey = %q, want %q", info.DaemonKey, want)
		}
		if got := base.ForConfig(info.DaemonKey); got.Socket != keyed.Socket || got.Info != keyed.Info {
			t.Errorf("ForConfig(%q) names socket %q info %q, want keyed %q %q",
				info.DaemonKey, got.Socket, got.Info, keyed.Socket, keyed.Info)
		}
	})
}
