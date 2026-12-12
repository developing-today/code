package ssh

import (
	"os"
	"os/exec"
	"path/filepath"
	"regexp"
	"strings"
	"testing"
)

func TestWebSocketClientMaskKeysUseCryptoRand(t *testing.T) {
	// The pinned upstream revision is gorilla/websocket commit e064f32e3674d9d79a8fd417b5bc06fa5c6cad8f
	// (https://github.com/gorilla/websocket/blob/e064f32e3674d9d79a8fd417b5bc06fa5c6cad8f/conn.go).
	// Inspect the implementation selected by this module's dependency graph,
	// rather than a copied snippet, so a dependency update cannot silently
	// reintroduce math/rand for client frame masks.
	cmd := exec.Command("go", "list", "-f", "{{.Dir}}", "github.com/gorilla/websocket")
	output, err := cmd.Output()
	if err != nil {
		t.Fatalf("locate resolved gorilla/websocket source: %v", err)
	}

	source, err := os.ReadFile(filepath.Join(strings.TrimSpace(string(output)), "conn.go"))
	if err != nil {
		t.Fatalf("read resolved gorilla/websocket conn.go: %v", err)
	}
	conn := string(source)

	checks := []struct {
		name    string
		pattern string
	}{
		{
			name:    "crypto/rand is imported",
			pattern: `(?m)^\s*"crypto/rand"\s*$`,
		},
		{
			name:    "mask reader uses crypto/rand.Reader",
			pattern: `(?m)^var maskRand = rand\.Reader$`,
		},
		{
			name:    "newMaskKey reads mask bytes from the cryptographic reader",
			pattern: `(?s)func newMaskKey\(\) \[4\]byte \{[^}]*io\.ReadFull\(maskRand, k\[:\]\)`,
		},
	}
	for _, check := range checks {
		t.Run(check.name, func(t *testing.T) {
			if !regexp.MustCompile(check.pattern).MatchString(conn) {
				t.Fatalf("resolved gorilla/websocket conn.go does not satisfy %s", check.name)
			}
		})
	}

	if strings.Contains(conn, `"math/rand"`) || strings.Contains(conn, "rand.Uint32()") {
		t.Fatal("resolved gorilla/websocket conn.go uses math/rand for client frame masks")
	}
}
