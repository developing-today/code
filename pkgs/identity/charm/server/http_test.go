package server_test

import (
	"encoding/json"
	"fmt"
	"net/http"
	"testing"

	charm "github.com/charmbracelet/charm/proto"
	"github.com/charmbracelet/charm/testserver"
	"gopkg.in/go-jose/go-jose.v2"
)

func TestHTTPDiscoveryAndAuthenticatedUserRoutes(t *testing.T) {
	cl := testserver.SetupTestServer(t)
	baseURL := fmt.Sprintf("http://%s:%d", cl.Config.Host, cl.Config.HTTPPort)

	// User routes remain protected by the JWT middleware. Charm's existing
	// missing-bearer response is 400 Bad Request.
	unauthenticated, err := http.Get(baseURL + "/v1/id/1")
	if err != nil {
		t.Fatalf("request protected user route without auth: %v", err)
	}
	_ = unauthenticated.Body.Close()
	if unauthenticated.StatusCode != http.StatusBadRequest {
		t.Fatalf("unauthenticated user route status = %s, want 400", unauthenticated.Status)
	}

	// OpenID discovery remains public and points clients at the versioned
	// public JWKS route used by Charm clients.
	discovery, err := http.Get(baseURL + "/.well-known/openid-configuration")
	if err != nil {
		t.Fatalf("request OpenID discovery: %v", err)
	}
	if discovery.StatusCode != http.StatusOK {
		_ = discovery.Body.Close()
		t.Fatalf("OpenID discovery status = %s, want 200", discovery.Status)
	}
	var provider struct {
		JWKSURL string `json:"jwks_uri"`
	}
	if err := json.NewDecoder(discovery.Body).Decode(&provider); err != nil {
		_ = discovery.Body.Close()
		t.Fatalf("decode OpenID discovery: %v", err)
	}
	_ = discovery.Body.Close()
	wantJWKSURL := baseURL + "/v1/public/jwks"
	if provider.JWKSURL != wantJWKSURL {
		t.Fatalf("OpenID jwks_uri = %q, want %q", provider.JWKSURL, wantJWKSURL)
	}

	// Both public JWKS aliases remain unauthenticated and publish the same
	// signing key, including the CORS header Charm's browser clients use.
	var wantKeyID string
	for _, path := range []string{"/.well-known/jwks.json", "/v1/public/jwks"} {
		resp, err := http.Get(baseURL + path)
		if err != nil {
			t.Fatalf("request JWKS %s: %v", path, err)
		}
		if resp.StatusCode != http.StatusOK {
			_ = resp.Body.Close()
			t.Fatalf("JWKS %s status = %s, want 200", path, resp.Status)
		}
		if got := resp.Header.Get("Access-Control-Allow-Origin"); got != "*" {
			_ = resp.Body.Close()
			t.Errorf("JWKS %s CORS origin = %q, want *", path, got)
		}
		var keySet jose.JSONWebKeySet
		if err := json.NewDecoder(resp.Body).Decode(&keySet); err != nil {
			_ = resp.Body.Close()
			t.Fatalf("decode JWKS %s: %v", path, err)
		}
		_ = resp.Body.Close()
		if len(keySet.Keys) != 1 || keySet.Keys[0].KeyID == "" {
			t.Fatalf("JWKS %s keys = %#v, want one key with a key id", path, keySet.Keys)
		}
		if wantKeyID == "" {
			wantKeyID = keySet.Keys[0].KeyID
		} else if keySet.Keys[0].KeyID != wantKeyID {
			t.Errorf("JWKS %s key id = %q, want alias key id %q", path, keySet.Keys[0].KeyID, wantKeyID)
		}
	}

	// SSH auth still supplies the identity used by the protected HTTP user
	// endpoint; the returned user must be the key registered by Auth().
	auth, err := cl.Auth()
	if err != nil {
		t.Fatalf("authenticate over SSH: %v", err)
	}
	resp, err := cl.AuthedRawRequest("GET", "/v1/id/1")
	if err != nil {
		t.Fatalf("request authenticated user route: %v", err)
	}
	defer resp.Body.Close()
	var user charm.User
	if err := json.NewDecoder(resp.Body).Decode(&user); err != nil {
		t.Fatalf("decode authenticated user: %v", err)
	}
	if user.CharmID != auth.ID {
		t.Errorf("authenticated user charm_id = %q, want %q", user.CharmID, auth.ID)
	}
	if user.PublicKey == nil || user.PublicKey.Key == "" {
		t.Errorf("authenticated user public key = %#v, want registered key", user.PublicKey)
	}
}

func TestHTTPAccess(t *testing.T) {
	cl := testserver.SetupTestServer(t)
	_, err := cl.Auth()
	if err != nil {
		t.Fatalf("auth error: %s", err)
	}

	_, err = cl.AuthedRawRequest("GET", "/v1/fs/../../db/charm_sqlite.db")
	if err == nil {
		t.Fatalf("expected access error, got nil")
	}
}
