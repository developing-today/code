package cli

import (
	"context"
	"encoding/json"
	"errors"
	"fmt"
	"os"
	"path/filepath"
	"reflect"

	"github.com/tailscale/hujson"
)

const openCodeServerName = "mcpx"

var openCodeServerConfig = map[string]any{
	"type":     "local",
	"command":  []any{"mcpx", "serve"},
	"codemode": false,
}

// CmdInstall adds mcpx as a local MCP server to the current OpenCode project.
func (a *App) CmdInstall(_ context.Context, args []string) error {
	if len(args) != 1 || args[0] != "opencode" {
		return errors.New("usage: mcpx install opencode (run from the OpenCode project root)")
	}
	path, err := openCodeProjectConfigPath()
	if err != nil {
		return err
	}
	changed, err := installOpenCodeConfig(path)
	if err != nil {
		return err
	}
	if changed {
		fmt.Printf("added mcpx to %s; OpenCode will start it as a local MCP server\n", path)
	} else {
		fmt.Printf("mcpx is already configured in %s\n", path)
	}
	return nil
}

func openCodeProjectConfigPath() (string, error) {
	// Walk highest precedence first. The first declared mcpx server governs,
	// even when inherited from a lower config; returning its file lets the
	// installer refuse a conflict or leave an identical entry byte-for-byte
	// unchanged instead of shadowing it in the selected config.
	selected := ""
	for _, path := range []string{
		filepath.Join(".opencode", "opencode.jsonc"),
		filepath.Join(".opencode", "opencode.json"),
		"opencode.jsonc",
		"opencode.json",
	} {
		raw, err := os.ReadFile(path)
		if errors.Is(err, os.ErrNotExist) {
			continue
		}
		if err != nil {
			return "", fmt.Errorf("read OpenCode config %s: %w", path, err)
		}
		if selected == "" {
			selected = path
		}
		standard, err := hujson.Standardize(raw)
		if err != nil {
			return "", fmt.Errorf("parse OpenCode config %s: %w", path, err)
		}
		top, err := decodeConfigObject(standard)
		if err != nil {
			return "", fmt.Errorf("read OpenCode config %s: %w", path, err)
		}
		mcpRaw, ok := top["mcp"]
		if !ok {
			continue
		}
		mcp, err := decodeConfigObject(mcpRaw)
		if err != nil {
			return "", fmt.Errorf("OpenCode config %s: mcp must be an object: %w", path, err)
		}
		serversRaw, ok := mcp["servers"]
		if !ok {
			continue
		}
		servers, err := decodeConfigObject(serversRaw)
		if err != nil {
			return "", fmt.Errorf("OpenCode config %s: mcp.servers must be an object: %w", path, err)
		}
		if _, ok := servers[openCodeServerName]; ok {
			return path, nil
		}
	}
	if selected != "" {
		return selected, nil
	}
	return "opencode.jsonc", nil
}

// installOpenCodeConfig is deliberately limited to one declared server entry.
// HuJSON edits retain comments and trailing commas from the host's config.
func installOpenCodeConfig(path string) (bool, error) {
	original, err := os.ReadFile(path)
	if err != nil && !errors.Is(err, os.ErrNotExist) {
		return false, fmt.Errorf("read OpenCode config %s: %w", path, err)
	}
	if errors.Is(err, os.ErrNotExist) {
		original = []byte("{}\n")
	}
	root, err := hujson.Parse(original)
	if err != nil {
		return false, fmt.Errorf("parse OpenCode config %s: %w", path, err)
	}
	standard := root.Clone()
	standard.Standardize()
	var top map[string]json.RawMessage
	if err := json.Unmarshal(standard.Pack(), &top); err != nil || top == nil {
		if err == nil {
			err = errors.New("top-level value must be an object")
		}
		return false, fmt.Errorf("read OpenCode config %s: %w", path, err)
	}

	patchPath := "/mcp"
	patchValue := map[string]any{
		"servers": map[string]any{openCodeServerName: openCodeServerConfig},
	}
	if mcpRaw, ok := top["mcp"]; ok {
		mcp, err := decodeConfigObject(mcpRaw)
		if err != nil {
			return false, fmt.Errorf("OpenCode config %s: mcp must be an object: %w", path, err)
		}
		patchPath = "/mcp/servers"
		patchValue = map[string]any{openCodeServerName: openCodeServerConfig}
		if serversRaw, ok := mcp["servers"]; ok {
			servers, err := decodeConfigObject(serversRaw)
			if err != nil {
				return false, fmt.Errorf("OpenCode config %s: mcp.servers must be an object: %w", path, err)
			}
			if existing, ok := servers[openCodeServerName]; ok {
				if sameOpenCodeServer(existing) {
					return false, nil
				}
				return false, fmt.Errorf("OpenCode config %s already has mcp.servers.%s; it differs from mcpx install and was left unchanged", path, openCodeServerName)
			}
			patchPath = "/mcp/servers/" + openCodeServerName
			patchValue = openCodeServerConfig
		}
	}

	patch, err := json.Marshal([]map[string]any{{"op": "add", "path": patchPath, "value": patchValue}})
	if err != nil {
		return false, fmt.Errorf("prepare OpenCode config %s: %w", path, err)
	}
	if err := root.Patch(patch); err != nil {
		return false, fmt.Errorf("update OpenCode config %s: %w", path, err)
	}
	root.Format()
	mode := os.FileMode(0o600)
	if info, err := os.Stat(path); err == nil {
		mode = info.Mode().Perm()
	}
	if err := atomicWriteConfig(path, root.Pack(), mode); err != nil {
		return false, fmt.Errorf("write OpenCode config %s: %w", path, err)
	}
	return true, nil
}

func decodeConfigObject(raw json.RawMessage) (map[string]json.RawMessage, error) {
	var object map[string]json.RawMessage
	if err := json.Unmarshal(raw, &object); err != nil {
		return nil, err
	}
	if object == nil {
		return nil, errors.New("value must be an object")
	}
	return object, nil
}

func sameOpenCodeServer(raw json.RawMessage) bool {
	var got any
	if err := json.Unmarshal(raw, &got); err != nil {
		return false
	}
	wantBytes, _ := json.Marshal(openCodeServerConfig)
	var want any
	if err := json.Unmarshal(wantBytes, &want); err != nil {
		return false
	}
	return reflect.DeepEqual(got, want)
}

func atomicWriteConfig(path string, data []byte, mode os.FileMode) error {
	dir := filepath.Dir(path)
	temp, err := os.CreateTemp(dir, ".mcpx-install-*.tmp")
	if err != nil {
		return err
	}
	tempPath := temp.Name()
	// After a successful rename the temp path is gone and Remove fails
	// with ENOENT, which is the expected outcome, so its error is ignored.
	defer func() { _ = os.Remove(tempPath) }()
	if err := temp.Chmod(mode); err != nil {
		_ = temp.Close()
		return err
	}
	if _, err := temp.Write(data); err != nil {
		_ = temp.Close()
		return err
	}
	if err := temp.Sync(); err != nil {
		_ = temp.Close()
		return err
	}
	if err := temp.Close(); err != nil {
		return err
	}
	return os.Rename(tempPath, path)
}
