package charm

import (
	"os"
	"os/exec"
	"path/filepath"
	"strings"
	"testing"
)

// TestWishV1AbsentFromModuleGraph uses the Go tool's resolved module list as
// its oracle: identity must not retain the vulnerable Wish v1 module after
// the Charm Cloud server moves to the v2 stack.
func TestWishV1AbsentFromModuleGraph(t *testing.T) {
	moduleRoot := findModuleRoot(t)
	cmd := exec.Command("go", "list", "-m", "-f", "{{.Path}}", "all")
	cmd.Dir = moduleRoot
	output, err := cmd.CombinedOutput()
	if err != nil {
		t.Fatalf("go list -m all: %v\n%s", err, output)
	}
	for _, module := range strings.Fields(string(output)) {
		if module == "github.com/charmbracelet/wish" {
			t.Fatalf("identity module graph still contains vulnerable Wish v1 module %q", module)
		}
	}
}

func findModuleRoot(t *testing.T) string {
	t.Helper()
	dir, err := os.Getwd()
	if err != nil {
		t.Fatal(err)
	}
	for {
		if _, err := os.Stat(filepath.Join(dir, "go.mod")); err == nil {
			return dir
		}
		parent := filepath.Dir(dir)
		if parent == dir {
			t.Fatal("could not find identity go.mod from test working directory")
		}
		dir = parent
	}
}
