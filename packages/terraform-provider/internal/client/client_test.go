package client

import (
	"context"
	"encoding/json"
	"net/http"
	"net/http/httptest"
	"testing"
)

func TestClientSendsTheTokenAndPaths(t *testing.T) {
	var seen []string
	server := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		seen = append(seen, r.Method+" "+r.URL.Path)
		if r.Header.Get("Authorization") != "Bearer probe-token" {
			t.Errorf("authorization = %q", r.Header.Get("Authorization"))
		}
		w.Header().Set("Content-Type", "application/json")
		switch r.Method {
		case http.MethodGet:
			_ = json.NewEncoder(w).Encode([]Application{{ID: 1, Name: "Siren", Slug: "siren", Region: "local", Runtime: "laravel-rust"}})
		case http.MethodPost:
			_ = json.NewEncoder(w).Encode(Application{ID: 2, Name: "Probe", Slug: "probe", OrganizationID: 1, Region: "local"})
		case http.MethodPatch, http.MethodDelete:
			w.WriteHeader(http.StatusNoContent)
		}
	}))
	defer server.Close()

	api := New(server.URL+"/", "probe-token")
	ctx := context.Background()

	applications, err := api.ListApplications(ctx)
	if err != nil || len(applications) != 1 || applications[0].Slug != "siren" {
		t.Fatalf("list = %+v, %v", applications, err)
	}

	created, err := api.CreateApplication(ctx, CreateApplicationInput{OrganizationID: 1, Name: "Probe", Slug: "probe", Region: "local"})
	if err != nil || created.Slug != "probe" {
		t.Fatalf("create = %+v, %v", created, err)
	}

	if err := api.UpdateApplication(ctx, "probe", map[string]any{"branch": "release"}); err != nil {
		t.Fatalf("update: %v", err)
	}
	if err := api.DeleteApplication(ctx, "probe"); err != nil {
		t.Fatalf("delete: %v", err)
	}

	want := []string{
		"GET /api/applications",
		"POST /api/applications",
		"PATCH /api/applications/probe",
		"DELETE /api/applications/probe",
	}
	if len(seen) != len(want) {
		t.Fatalf("requests = %v", seen)
	}
	for i := range want {
		if seen[i] != want[i] {
			t.Errorf("request %d = %q, want %q", i, seen[i], want[i])
		}
	}
}

func TestClientSurfacesAPIErrors(t *testing.T) {
	server := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		w.WriteHeader(http.StatusConflict)
		_, _ = w.Write([]byte(`{"message":"application slug is already used"}`))
	}))
	defer server.Close()

	api := New(server.URL, "")
	_, err := api.CreateApplication(context.Background(), CreateApplicationInput{OrganizationID: 1, Name: "x", Slug: "x", Region: "local"})
	if err == nil {
		t.Fatal("expected an error")
	}
	apiErr, ok := err.(*APIError)
	if !ok {
		t.Fatalf("error type = %T", err)
	}
	if apiErr.Status != http.StatusConflict || apiErr.NotFound() {
		t.Fatalf("error = %+v", apiErr)
	}
}

func TestFindEnvironmentListsByApplication(t *testing.T) {
	server := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		if r.URL.Path != "/api/applications/siren/environments" {
			t.Errorf("path = %q", r.URL.Path)
		}
		_ = json.NewEncoder(w).Encode([]Environment{
			{ID: 1, Name: "Staging", Slug: "staging", Branch: "main", Status: "active"},
			{ID: 2, Name: "Production", Slug: "production", Branch: "main", Status: "active"},
		})
	}))
	defer server.Close()

	api := New(server.URL, "")
	environment, err := api.FindEnvironment(context.Background(), "siren", "production")
	if err != nil || environment == nil || environment.Name != "Production" {
		t.Fatalf("environment = %+v, %v", environment, err)
	}

	missing, err := api.FindEnvironment(context.Background(), "siren", "nope")
	if err != nil || missing != nil {
		t.Fatalf("missing = %+v, %v", missing, err)
	}
}

func TestTokenPaths(t *testing.T) {
	var paths []string
	server := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		paths = append(paths, r.Method+" "+r.URL.Path)
		w.Header().Set("Content-Type", "application/json")
		switch {
		case r.Method == http.MethodGet && r.URL.Path == "/api/tokens":
			_ = json.NewEncoder(w).Encode([]Token{{ID: 7, Name: "probe", Scopes: "read", Actor: "human"}})
		case r.Method == http.MethodPost && r.URL.Path == "/api/tokens":
			_ = json.NewEncoder(w).Encode(CreatedToken{Token: Token{ID: 8, Name: "probe", Scopes: "read", Actor: "human"}, Plaintext: "stratus_probe"})
		case r.Method == http.MethodPatch && r.URL.Path == "/api/tokens/8":
			w.WriteHeader(http.StatusNoContent)
		case r.Method == http.MethodDelete && r.URL.Path == "/api/tokens/8":
			w.WriteHeader(http.StatusNoContent)
		}
	}))
	defer server.Close()

	api := New(server.URL, "token")
	ctx := context.Background()

	tokens, err := api.ListTokens(ctx)
	if err != nil || len(tokens) != 1 || tokens[0].ID != 7 {
		t.Fatalf("tokens = %+v, %v", tokens, err)
	}
	created, err := api.CreateToken(ctx, CreateTokenInput{Name: "probe", Scopes: []string{"read"}})
	if err != nil || created.ID != 8 || created.Plaintext != "stratus_probe" {
		t.Fatalf("created = %+v, %v", created, err)
	}
	if err := api.UpdateToken(ctx, 8, map[string]any{"name": "renamed"}); err != nil {
		t.Fatalf("update: %v", err)
	}
	if err := api.DeleteToken(ctx, 8); err != nil {
		t.Fatalf("delete: %v", err)
	}

	want := []string{
		"GET /api/tokens",
		"POST /api/tokens",
		"PATCH /api/tokens/8",
		"DELETE /api/tokens/8",
	}
	if len(paths) != len(want) {
		t.Fatalf("paths = %v", paths)
	}
	for i := range want {
		if paths[i] != want[i] {
			t.Errorf("path %d = %q, want %q", i, paths[i], want[i])
		}
	}
}

func TestManagedResourcePaths(t *testing.T) {
	var paths []string
	server := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		paths = append(paths, r.Method+" "+r.URL.Path)
		w.Header().Set("Content-Type", "application/json")
		switch r.URL.Path {
		case "/api/applications/probe/databases":
			_ = json.NewEncoder(w).Encode([]Database{{Name: "probe-db", Spec: DatabaseSpec{Application: "probe", Engine: "postgres", Version: "external", External: true}}})
		case "/api/applications/probe/caches":
			_ = json.NewEncoder(w).Encode([]Cache{{Name: "probe-cache", Spec: CacheSpec{Application: "probe", EvictionPolicy: "allkeys-lru", External: true}}})
		case "/api/applications/probe/buckets":
			_ = json.NewEncoder(w).Encode([]Bucket{{Name: "probe-bucket", Endpoint: "http://s3", Region: "us-east-1", BucketName: "probe"}})
		case "/api/environments/probe-staging/domains":
			_ = json.NewEncoder(w).Encode([]Domain{{ID: 7, EnvironmentID: 2, Hostname: "app.example.test", Kind: "custom", Status: "active"}})
		case "/api/buckets/probe-bucket", "/api/domains/app.example.test":
			w.WriteHeader(http.StatusNoContent)
		}
	}))
	defer server.Close()

	api := New(server.URL, "token")
	ctx := context.Background()

	database, err := api.FindDatabase(ctx, "probe", "probe-db")
	if err != nil || database == nil || !database.Spec.External {
		t.Fatalf("database = %+v, %v", database, err)
	}
	cache, err := api.FindCache(ctx, "probe", "probe-cache")
	if err != nil || cache == nil || cache.Spec.EvictionPolicy != "allkeys-lru" {
		t.Fatalf("cache = %+v, %v", cache, err)
	}
	bucket, err := api.FindBucket(ctx, "probe", "probe-bucket")
	if err != nil || bucket == nil || bucket.Region != "us-east-1" {
		t.Fatalf("bucket = %+v, %v", bucket, err)
	}
	if err := api.DeleteBucket(ctx, "probe-bucket"); err != nil {
		t.Fatalf("delete bucket: %v", err)
	}
	domain, err := api.FindDomain(ctx, "probe-staging", "app.example.test")
	if err != nil || domain == nil || domain.Status != "active" {
		t.Fatalf("domain = %+v, %v", domain, err)
	}
	if err := api.DeleteDomain(ctx, "app.example.test"); err != nil {
		t.Fatalf("delete domain: %v", err)
	}

	want := []string{
		"GET /api/applications/probe/databases",
		"GET /api/applications/probe/caches",
		"GET /api/applications/probe/buckets",
		"DELETE /api/buckets/probe-bucket",
		"GET /api/environments/probe-staging/domains",
		"DELETE /api/domains/app.example.test",
	}
	if len(paths) != len(want) {
		t.Fatalf("paths = %v", paths)
	}
	for i := range want {
		if paths[i] != want[i] {
			t.Errorf("path %d = %q, want %q", i, paths[i], want[i])
		}
	}
}

func TestManagedResourceProviderInputs(t *testing.T) {
	var bodies []map[string]any
	server := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		if r.Method != http.MethodPost {
			t.Fatalf("method = %s", r.Method)
		}
		var body map[string]any
		if err := json.NewDecoder(r.Body).Decode(&body); err != nil {
			t.Fatalf("decode body: %v", err)
		}
		bodies = append(bodies, body)
		w.Header().Set("Content-Type", "application/json")
		provider, _ := body["provider"].(string)
		switch r.URL.Path {
		case "/api/applications/probe/databases":
			_ = json.NewEncoder(w).Encode(Database{Name: "probe-db", Spec: DatabaseSpec{Application: "probe", Engine: "postgres", Version: "external", External: true, ExternalProvider: &provider}})
		case "/api/applications/probe/caches":
			_ = json.NewEncoder(w).Encode(Cache{Name: "probe-cache", Spec: CacheSpec{Application: "probe", EvictionPolicy: "allkeys-lru", External: true, ExternalProvider: &provider}})
		default:
			http.NotFound(w, r)
		}
	}))
	defer server.Close()

	api := New(server.URL, "token")
	ctx := context.Background()
	external := true
	databaseURL := "postgres://probe:probe@127.0.0.1:5432/probe"
	neon := "neon"
	database, err := api.CreateDatabase(ctx, "probe", CreateDatabaseInput{Name: "probe-db", External: &external, URL: &databaseURL, Provider: &neon})
	if err != nil || database == nil || database.Spec.ExternalProvider == nil || *database.Spec.ExternalProvider != "neon" {
		t.Fatalf("database = %+v, %v", database, err)
	}
	cacheURL := "rediss://:pw@cache.example.test:6379/0"
	upstash := "upstash"
	cache, err := api.CreateCache(ctx, "probe", CreateCacheInput{Name: "probe-cache", External: &external, URL: &cacheURL, Provider: &upstash})
	if err != nil || cache == nil || cache.Spec.ExternalProvider == nil || *cache.Spec.ExternalProvider != "upstash" {
		t.Fatalf("cache = %+v, %v", cache, err)
	}
	if len(bodies) != 2 || bodies[0]["provider"] != "neon" || bodies[1]["provider"] != "upstash" {
		t.Fatalf("bodies = %#v", bodies)
	}
}
