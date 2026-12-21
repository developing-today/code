package cli

import (
	"bytes"
	"context"
	"encoding/json"
	"errors"
	"fmt"
	"os"

	"github.com/tailscale/hujson"
)

// CmdUninstall removes only mcpx's recognized project registration for one
// named harness: OpenCode (opencode.jsonc/opencode.json) or Claude Code
// (.mcp.json). Exactly one harness argument is accepted. The entire
// argument contract is validated before reading or changing files.
func (a *App) CmdUninstall(_ context.Context, args []string) error {
	if len(args) != 1 {
		return errors.New("usage: mcpx uninstall opencode|claude (run from the project root)")
	}
	switch args[0] {
	case "opencode":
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
	case "claude":
		path := claudeCodeProjectConfigPath()
		changed, err := uninstallClaudeConfig(path)
		if err != nil {
			return err
		}
		if changed {
			fmt.Printf("removed mcpx from %s\n", path)
		} else {
			fmt.Printf("no mcpx registration in %s; unchanged\n", path)
		}
		return nil
	default:
		return errors.New("usage: mcpx uninstall opencode|claude (run from the project root)")
	}
}

// uninstallClaudeConfig removes only the exact mcpServers.mcpx entry
// `mcpx install claude` writes from the project .mcp.json. .mcp.json is
// strict JSON (not JSONC): the file is parsed with encoding/json only.
// An absent file or an absent entry is a no-op and creates nothing; a
// customized entry is refused and left unchanged; unrelated content
// (other servers, other top-level keys) and the file itself are
// preserved — an emptied mcpServers object is retained, mirroring the
// OpenCode path. A changed file is rewritten in install's canonical
// form: two-space indent, encoding/json key order, trailing newline.
func uninstallClaudeConfig(path string) (bool, error) {
	original, err := os.ReadFile(path)
	if errors.Is(err, os.ErrNotExist) {
		return false, nil
	}
	if err != nil {
		return false, fmt.Errorf("read Claude Code config %s: %w", path, err)
	}
	var top map[string]any
	decoder := json.NewDecoder(bytes.NewReader(original))
	decoder.UseNumber()
	if err := decoder.Decode(&top); err != nil {
		return false, fmt.Errorf("parse Claude Code config %s: %w", path, err)
	}
	if top == nil {
		return false, fmt.Errorf("parse Claude Code config %s: top-level value must be an object", path)
	}
	if decoder.More() {
		return false, fmt.Errorf("parse Claude Code config %s: unexpected content after the top-level object", path)
	}
	servers, ok := top["mcpServers"].(map[string]any)
	if top["mcpServers"] != nil && !ok {
		return false, fmt.Errorf("parse Claude Code config %s: mcpServers must be an object", path)
	}
	existing, ok := servers[claudeCodeServerName]
	if !ok {
		return false, nil
	}
	if !sameClaudeServer(existing) {
		return false, fmt.Errorf("uninstall from Claude Code config %s: mcpServers.%s is customized, differs from mcpx install and was left unchanged", path, claudeCodeServerName)
	}
	delete(servers, claudeCodeServerName)
	rewritten, err := json.MarshalIndent(top, "", "  ")
	if err != nil {
		return false, fmt.Errorf("prepare Claude Code config %s: %w", path, err)
	}
	rewritten = append(rewritten, '\n')
	info, err := os.Stat(path)
	if err != nil {
		return false, fmt.Errorf("stat Claude Code config %s: %w", path, err)
	}
	if err := atomicWriteConfig(path, rewritten, info.Mode().Perm()); err != nil {
		return false, fmt.Errorf("write Claude Code config %s: %w", path, err)
	}
	return true, nil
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
