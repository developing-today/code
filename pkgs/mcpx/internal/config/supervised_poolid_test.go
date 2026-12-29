package config_test

import (
	"testing"
	"testing/quick"

	"github.com/developing-today/code/pkgs/mcpx/internal/config"
)

func TestPoolIDEffectiveSupervised(t *testing.T) {
	// Oracle: process identity depends on the effective boolean, not the
	// presence/address of Extras or its tri-state configuration pointer.
	property := func(command, arg string) bool {
		no, yes := false, true
		variants := []*config.Extras{nil, {}, {Supervised: &no}, {Supervised: &yes}}
		ids := make([]string, len(variants))
		for i, extras := range variants {
			r := &config.Resolved{Server: &config.Server{Command: command, Args: []string{arg}, Mcpx: extras}}
			ids[i] = r.PoolID()
		}
		return ids[0] == ids[1] && ids[1] == ids[2] && ids[2] != ids[3]
	}
	if err := quick.Check(property, &quick.Config{MaxCount: 1000}); err != nil {
		t.Fatal(err)
	}
}
