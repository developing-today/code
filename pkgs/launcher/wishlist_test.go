package main

import (
	"testing"

	"charm.land/ssh"
	"charm.land/wish/v2"
)

// Oracle: wishlist's Endpoint.Valid/ShouldListen truth table (config.go in
// charmbracelet/wishlist v0.15.2) — an endpoint is valid iff it has a name
// and (middlewares or an address); it is served iff it has middlewares.
func TestEndpointValidAndShouldListen(t *testing.T) {
	mw := []wish.Middleware{func(h ssh.Handler) ssh.Handler { return h }}
	cases := []struct {
		name       string
		endpoint   Endpoint
		valid      bool
		shouldList bool
	}{
		{"middlewares only", Endpoint{Name: "bubbletea", Middlewares: mw}, true, true},
		{"address only", Endpoint{Name: "app2", Address: "app.addr:2222"}, true, false},
		{"middlewares and address", Endpoint{Name: "x", Address: "h:22", Middlewares: mw}, true, true},
		{"name only is ignored", Endpoint{Name: "entries without middlewares and addresses are ignored"}, false, false},
		{"address without name is ignored", Endpoint{Address: "entries without names are ignored"}, false, false},
		{"empty", Endpoint{}, false, false},
	}
	for _, tc := range cases {
		if got := tc.endpoint.Valid(); got != tc.valid {
			t.Errorf("%s: Valid() = %v, want %v", tc.name, got, tc.valid)
		}
		if got := tc.endpoint.ShouldListen(); got != tc.shouldList {
			t.Errorf("%s: ShouldListen() = %v, want %v", tc.name, got, tc.shouldList)
		}
	}
}

// Oracle: wishlist's default authentication order is publickey then
// keyboard-interactive; an explicit preference list is returned verbatim.
func TestEndpointAuthentications(t *testing.T) {
	def := Endpoint{}.Authentications()
	if len(def) != 2 || def[0] != authModePublicKey || def[1] != authModeKeyboardInteractive {
		t.Fatalf("default Authentications() = %v, want [publickey keyboard-interactive]", def)
	}
	custom := Endpoint{PreferredAuthentications: []string{authModePassword}}.Authentications()
	if len(custom) != 1 || custom[0] != authModePassword {
		t.Fatalf("custom Authentications() = %v, want [password]", custom)
	}
}

// Oracle: wishlist's Environment — SetEnv wins over host env, host env is
// admitted only via SendEnv globs plus the OpenSSH defaults LC_* and LANG.
func TestEndpointEnvironment(t *testing.T) {
	e := Endpoint{
		SendEnv: []string{"FOO"},
		SetEnv:  []string{"BAR=set", "FOO=setenv"},
	}
	env := e.Environment("FOO=host", "BAR=host", "LANG=en_US", "LC_ALL=C", "SECRET=nope")
	want := map[string]string{"FOO": "setenv", "BAR": "set", "LANG": "en_US", "LC_ALL": "C"}
	if len(env) != len(want) {
		t.Fatalf("Environment() = %v, want %v", env, want)
	}
	for k, v := range want {
		if env[k] != v {
			t.Errorf("Environment()[%q] = %q, want %q (full: %v)", k, env[k], v, env)
		}
	}
}

// Oracle: splitJump parses [user@]host[:port], defaulting the port to 22.
func TestSplitJump(t *testing.T) {
	cases := []struct{ in, user, addr string }{
		{"bastion", "", "bastion:22"},
		{"bastion:2222", "", "bastion:2222"},
		{"me@bastion", "me", "bastion:22"},
		{"me@bastion:2222", "me", "bastion:2222"},
	}
	for _, tc := range cases {
		u, a := splitJump(tc.in)
		if u != tc.user || a != tc.addr {
			t.Errorf("splitJump(%q) = (%q, %q), want (%q, %q)", tc.in, u, a, tc.user, tc.addr)
		}
	}
}
