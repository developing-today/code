package server_test

import (
	"crypto/ed25519"
	"encoding/json"
	"fmt"
	"net/http"
	"strings"
	"testing"
	"time"

	"github.com/charmbracelet/charm/testserver"
	jwt "github.com/golang-jwt/jwt/v4"
	"gopkg.in/go-jose/go-jose.v2"
)

func TestSSHJWTCommandSignsRegisteredUserClaims(t *testing.T) {
	client := testserver.SetupTestServer(t)

	// Auth registers the client's public key with the Charm database before
	// the explicit jwt SSH command uses it to identify the user.
	auth, err := client.Auth()
	if err != nil {
		t.Fatalf("register SSH key: %v", err)
	}
	if auth.ID == "" || auth.PublicKey == "" {
		t.Fatalf("registered user is incomplete: id=%q public_key_empty=%t", auth.ID, auth.PublicKey == "")
	}

	const audience = "wish-v2-ssh-test"
	encoded, err := client.JWT(audience)
	if err != nil {
		t.Fatalf("request JWT over SSH: %v", err)
	}

	resp, err := http.Get(fmt.Sprintf("http://%s:%d/.well-known/jwks.json", client.Config.Host, client.Config.HTTPPort))
	if err != nil {
		t.Fatalf("fetch JWT verification keys: %v", err)
	}
	defer resp.Body.Close()
	if resp.StatusCode != http.StatusOK {
		t.Fatalf("fetch JWT verification keys: status %s", resp.Status)
	}
	var keySet jose.JSONWebKeySet
	if err := json.NewDecoder(resp.Body).Decode(&keySet); err != nil {
		t.Fatalf("decode JWT verification keys: %v", err)
	}

	claims := &jwt.RegisteredClaims{}
	parsed, err := jwt.ParseWithClaims(encoded, claims, func(token *jwt.Token) (any, error) {
		if token.Method != jwt.SigningMethodEdDSA {
			return nil, fmt.Errorf("unexpected JWT signing method %q", token.Method.Alg())
		}
		kid, ok := token.Header["kid"].(string)
		if !ok || kid == "" {
			return nil, fmt.Errorf("JWT has no key id")
		}
		for _, key := range keySet.Keys {
			if key.KeyID != kid {
				continue
			}
			publicKey, ok := key.Key.(ed25519.PublicKey)
			if !ok {
				return nil, fmt.Errorf("JWKS key %q has type %T, want ed25519.PublicKey", kid, key.Key)
			}
			return publicKey, nil
		}
		return nil, fmt.Errorf("JWT key id %q is absent from JWKS", kid)
	})
	if err != nil {
		t.Fatalf("verify JWT with published key: %v", err)
	}
	if !parsed.Valid {
		t.Fatal("JWT signature is invalid")
	}

	if claims.Subject != auth.ID {
		t.Errorf("JWT subject = %q, want registered user %q", claims.Subject, auth.ID)
	}
	wantIssuer := fmt.Sprintf("http://%s:%d", client.Config.Host, client.Config.HTTPPort)
	if claims.Issuer != wantIssuer {
		t.Errorf("JWT issuer = %q, want %q", claims.Issuer, wantIssuer)
	}
	if !contains(claims.Audience, audience) {
		t.Errorf("JWT audience = %v, want %q", claims.Audience, audience)
	}
	if claims.ExpiresAt == nil || !claims.ExpiresAt.After(time.Now()) || claims.ExpiresAt.After(time.Now().Add(time.Hour+time.Minute)) {
		t.Errorf("JWT expiry = %v, want a time within the next hour", claims.ExpiresAt)
	}
}

func contains(values []string, want string) bool {
	for _, value := range values {
		if strings.TrimSpace(value) == want {
			return true
		}
	}
	return false
}
