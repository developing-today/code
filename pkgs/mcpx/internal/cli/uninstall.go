package cli

import (
	"context"
	"errors"
	"fmt"
	"os"

	"github.com/tailscale/hujson"
)

// CmdUninstall removes only mcpx's recognized OpenCode project registration.
// The entire argument contract is validated before reading or changing files.
func (a *App) CmdUninstall(_ context.Context, args []string) error {
	if len(args) != 1 || args[0] != "opencode" {
		return errors.New("usage: mcpx uninstall opencode (run from the OpenCode project root)")
	}
	path, err := openCodeProjectConfigPath()
	if err != nil {
		return err
	}
	changed, err := uninstallOpenCodeConfig(path)
	if err != nil {
		return err
	}
	if changed {
		fmt.Printf("removed mcpx from %s; lower-precedence registrations, if any, are unchanged\n", path)
	} else {
		fmt.Printf("no mcpx registration in %s; unchanged\n", path)
	}
	return nil
}

// uninstallOpenCodeConfig edits one entry, retaining empty parent objects and
// the file itself. Equality is semantic but exact: extra fields are customized.
func uninstallOpenCodeConfig(path string) (bool, error) {
	original, err := os.ReadFile(path)
	if errors.Is(err, os.ErrNotExist) {
		return false, nil
	}
	if err != nil {
		return false, fmt.Errorf("read OpenCode config %s: %w", path, err)
	}
	root, err := hujson.Parse(original)
	if err != nil {
		return false, fmt.Errorf("parse OpenCode config %s: %w", path, err)
	}
	standard := root.Clone()
	standard.Standardize()
	top, err := decodeConfigObject(standard.Pack())
	if err != nil {
		return false, fmt.Errorf("read OpenCode config %s: %w", path, err)
	}
	mcpRaw, ok := top["mcp"]
	if !ok {
		return false, nil
	}
	mcp, err := decodeConfigObject(mcpRaw)
	if err != nil {
		return false, fmt.Errorf("OpenCode config %s: mcp must be an object: %w", path, err)
	}
	serversRaw, ok := mcp["servers"]
	if !ok {
		return false, nil
	}
	servers, err := decodeConfigObject(serversRaw)
	if err != nil {
		return false, fmt.Errorf("OpenCode config %s: mcp.servers must be an object: %w", path, err)
	}
	existing, ok := servers[openCodeServerName]
	if !ok {
		return false, nil
	}
	if !sameOpenCodeServer(existing) {
		return false, fmt.Errorf("OpenCode config %s has a customized mcp.servers.%s; it differs from mcpx install and was left unchanged", path, openCodeServerName)
	}
	// JSON decoding and JSON Pointer editing can disagree on duplicate keys.
	// Refuse ambiguous ownership rather than deleting the wrong occurrence.
	for _, pointer := range []string{"", "/mcp", "/mcp/servers", "/mcp/servers/mcpx"} {
		value := root.Find(pointer)
		if value == nil {
			return false, fmt.Errorf("OpenCode config %s has ambiguous server registration; left unchanged", path)
		}
		if object, ok := value.Value.(*hujson.Object); ok {
			seen := make(map[string]bool)
			for _, member := range object.Members {
				name := member.Name.Value.(hujson.Literal).String()
				if seen[name] {
					return false, fmt.Errorf("OpenCode config %s has duplicate key %q; left unchanged", path, name)
				}
				seen[name] = true
			}
		}
	}
	if err := root.Patch([]byte(`[{"op":"remove","path":"/mcp/servers/mcpx"}]`)); err != nil {
		return false, fmt.Errorf("update OpenCode config %s: %w", path, err)
	}
	info, err := os.Stat(path)
	if err != nil {
		return false, fmt.Errorf("stat OpenCode config %s: %w", path, err)
	}
	// Do not Format: unrelated formatting and JSONC comments belong to the user.
	if err := atomicWriteConfig(path, root.Pack(), info.Mode().Perm()); err != nil {
		return false, fmt.Errorf("write OpenCode config %s: %w", path, err)
	}
	return true, nil
}
