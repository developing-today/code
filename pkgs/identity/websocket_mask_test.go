package main

import (
	"os"
	"path/filepath"
	"runtime"
	"strconv"
	"strings"
	"testing"
)

// Regression test for #22868: the identity SSH command resolves
// github.com/gorilla/websocket through github.com/centrifugal/centrifuge-go.
// gorilla/websocket v1.5.3 generates WebSocket client frame mask keys with
// math/rand (newMaskKey calls rand.Uint32(); GHSA-w67g-5rqw-f597 /
// GO-2026-6278). Upstream fixed it in commit d67f41855da4, which switches the
// mask source to crypto/rand.Reader (var maskRand = rand.Reader); no tagged
// release contains that commit yet, so the first fixed revision is the
// pseudo-version v1.5.4-0.20240701034025-d67f41855da4. This test pins the
// dependency at or above that revision and fails if it is ever downgraded
// to v1.5.3 (or the lockfile stops matching).
const (
	gorillaWebsocketModule = "github.com/gorilla/websocket"
	// minGorillaWebsocketVersion is the first revision whose mask keys come
	// from crypto/rand.
	minGorillaWebsocketVersion = "v1.5.4-0.20240701034025-d67f41855da4"
)

func TestGorillaWebsocketMaskKeyUsesCryptoRand(t *testing.T) {
	_, testFile, _, ok := runtime.Caller(0)
	if !ok {
		t.Fatal("could not locate test source")
	}
	dir := filepath.Dir(testFile)

	goMod, err := os.ReadFile(filepath.Join(dir, "go.mod"))
	if err != nil {
		t.Fatal(err)
	}
	version := ""
	for _, line := range strings.Split(string(goMod), "\n") {
		fields := strings.Fields(strings.TrimSpace(line))
		if len(fields) >= 2 && fields[0] == gorillaWebsocketModule {
			version = fields[1]
			break
		}
	}
	if version == "" {
		t.Fatalf("go.mod has no require line for %s", gorillaWebsocketModule)
	}
	if compareSemver(version, minGorillaWebsocketVersion) < 0 {
		t.Fatalf("github.com/gorilla/websocket %s predates the crypto/rand mask-key fix (%s): v1.5.3 generates frame mask keys with math/rand, see #22868",
			version, minGorillaWebsocketVersion)
	}

	goSum, err := os.ReadFile(filepath.Join(dir, "go.sum"))
	if err != nil {
		t.Fatal(err)
	}
	if !strings.Contains(string(goSum), gorillaWebsocketModule+" "+version+" h1:") ||
		!strings.Contains(string(goSum), gorillaWebsocketModule+" "+version+"/go.mod h1:") {
		t.Fatalf("go.sum has no lock entries for %s %s; run go mod tidy", gorillaWebsocketModule, version)
	}
}

// compareSemver compares two semantic versions (vMAJOR.MINOR.PATCH with an
// optional -prerelease suffix, as in go.mod pseudo-versions). It returns -1,
// 0, or 1. A release sorts above the same core with a prerelease; prerelease
// identifiers compare numerically when numeric, lexically otherwise, with
// numeric identifiers sorting below alphanumeric ones.
func compareSemver(a, b string) int {
	aCore, aPre := splitSemver(a)
	bCore, bPre := splitSemver(b)
	for i := 0; i < 3; i++ {
		if aCore[i] != bCore[i] {
			if aCore[i] < bCore[i] {
				return -1
			}
			return 1
		}
	}
	if aPre == bPre {
		return 0
	}
	if aPre == "" {
		return 1
	}
	if bPre == "" {
		return -1
	}
	aIDs := strings.Split(aPre, ".")
	bIDs := strings.Split(bPre, ".")
	for i := 0; i < len(aIDs) && i < len(bIDs); i++ {
		if aIDs[i] == bIDs[i] {
			continue
		}
		aNum, aErr := strconv.Atoi(aIDs[i])
		bNum, bErr := strconv.Atoi(bIDs[i])
		switch {
		case aErr == nil && bErr == nil:
			if aNum < bNum {
				return -1
			}
			return 1
		case aErr == nil:
			return -1
		case bErr == nil:
			return 1
		default:
			if aIDs[i] < bIDs[i] {
				return -1
			}
			return 1
		}
	}
	switch {
	case len(aIDs) < len(bIDs):
		return -1
	case len(aIDs) > len(bIDs):
		return 1
	default:
		return 0
	}
}

func splitSemver(v string) ([3]int, string) {
	var core [3]int
	v = strings.TrimPrefix(v, "v")
	if i := strings.IndexByte(v, '-'); i >= 0 {
		pre := v[i+1:]
		v = v[:i]
		for j, part := range strings.Split(v, ".") {
			if j < 3 {
				core[j], _ = strconv.Atoi(part)
			}
		}
		return core, pre
	}
	for j, part := range strings.Split(v, ".") {
		if j < 3 {
			core[j], _ = strconv.Atoi(part)
		}
	}
	return core, ""
}
