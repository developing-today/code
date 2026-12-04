package e2e_test

import (
	"bytes"
	"encoding/json"
	"os"
	"path/filepath"
	"testing"
)

// The protocol pin, checked in (#1990 item 6).
//
// /v1/protocol reports the revisions mcpx serves and the one its client
// speaks, but it reports them from the very tables the code reads
// (spec.Revisions, mcpserver.Supported, mcpclient.ProtocolVersion), so a
// test that compares the report against those tables -- the existing
// TestTheProtocolMatrixIsServedFromTheTableTheCodeReads -- cannot catch an
// unreviewed change to the tables themselves. This test compares the
// report against testdata/protocol_golden.json instead: any change to the
// served revision list, the client's protocol version, or the feature
// matrix lands as a reviewed diff in the golden file, or the test fails.
//
// The golden holds only the pin. It deliberately omits the parts of the
// report that are not the pin: asClient.servers (what the configured
// servers happened to negotiate at runtime), asServer.nativeElicit (a
// daemon setting, not a protocol version), and spec (the operator's
// revision *policy* -- order and strictness an operator may narrow at
// runtime, already covered by TestTheDaemonReportsItsRevisionPolicy).
//
// Regenerate after an intentional protocol change with:
//
//	MCPX_UPDATE_PROTOCOL_GOLDEN=1 go test ./internal/e2e -run TestTheProtocolReportMatchesTheCheckedInGolden
func TestTheProtocolReportMatchesTheCheckedInGolden(t *testing.T) {
	e := newEnv(t, oneServer)
	e.run("refresh")
	resp, err := e.socketClient(t).Get("http://mcpx/v1/protocol")
	if err != nil {
		t.Fatal(err)
	}
	defer func() { _ = resp.Body.Close() }()
	body := decodeJSON(t, resp.Body)

	asServer, _ := body["asServer"].(map[string]any)
	asClient, _ := body["asClient"].(map[string]any)
	if asServer == nil || asClient == nil {
		t.Fatalf("the protocol report should carry asServer and asClient sections:\n%s", firstN(dumpJSON(t, body), 400))
	}
	delete(asServer, "nativeElicit")
	delete(asClient, "servers")
	pin := map[string]any{"asServer": asServer, "asClient": asClient}

	got, err := json.MarshalIndent(pin, "", "  ")
	if err != nil {
		t.Fatal(err)
	}
	got = append(got, '\n')

	path := filepath.Join("testdata", "protocol_golden.json")
	if os.Getenv("MCPX_UPDATE_PROTOCOL_GOLDEN") == "1" {
		if err := os.WriteFile(path, got, 0o644); err != nil {
			t.Fatal(err)
		}
		return
	}
	raw, err := os.ReadFile(path)
	if err != nil {
		t.Fatalf("%v (regenerate with MCPX_UPDATE_PROTOCOL_GOLDEN=1)", err)
	}
	// Compare canonical renderings, so the checked-in file's own formatting
	// is not part of the pin -- its content is.
	var want any
	if err := json.Unmarshal(raw, &want); err != nil {
		t.Fatalf("the golden file does not parse: %v", err)
	}
	wantCanon, err := json.MarshalIndent(want, "", "  ")
	if err != nil {
		t.Fatal(err)
	}
	wantCanon = append(wantCanon, '\n')
	if !bytes.Equal(got, wantCanon) {
		t.Fatalf("the protocol report no longer matches %s.\nIf this change is intentional, regenerate with MCPX_UPDATE_PROTOCOL_GOLDEN=1 and review the golden diff in the same change.\n\ngot:\n%s\nwant:\n%s", path, got, wantCanon)
	}
}
