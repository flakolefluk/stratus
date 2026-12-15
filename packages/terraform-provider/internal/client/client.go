package client

import (
	"bytes"
	"context"
	"encoding/json"
	"fmt"
	"io"
	"net/http"
	"strings"
	"time"
)

// Client talks to the Stratus control-plane JSON:API.
type Client struct {
	Endpoint string
	Token    string
	HTTP     *http.Client
}

// New builds a client for one control plane.
func New(endpoint, token string) *Client {
	return &Client{
		Endpoint: strings.TrimRight(endpoint, "/"),
		Token:    token,
		HTTP:     &http.Client{Timeout: 30 * time.Second},
	}
}

// Application mirrors the fields the provider manages.
type Application struct {
	ID                 int64   `json:"id"`
	OrganizationID     int64   `json:"organization_id"`
	Name               string  `json:"name"`
	Slug               string  `json:"slug"`
	Region             string  `json:"region"`
	Repository         *string `json:"repository"`
	Branch             *string `json:"branch"`
	Runtime            string  `json:"runtime"`
	Framework          *string `json:"framework"`
	BuildCommands      *string `json:"build_commands"`
	Cluster            *string `json:"cluster"`
	ApprovalWebhookURL *string `json:"approval_webhook_url"`
	NotificationsURL   *string `json:"notifications_url"`
	NotificationsEmail *string `json:"notifications_email"`
	NotificationsSlack *string `json:"notifications_slack_url"`
	LogDrainURL        *string `json:"log_drain_url"`
	RootDirectory      *string `json:"root_directory"`
	BuildkitAddr       *string `json:"buildkit_addr"`
	PreviewDBBranch    bool    `json:"preview_database_branch"`
	TrafficAlert5xx    *int64  `json:"traffic_alert_5xx"`
	WakeAlertMs        *int64  `json:"wake_alert_ms"`
}

// CreateApplicationInput is the POST /applications body.
type CreateApplicationInput struct {
	OrganizationID int64   `json:"organization_id"`
	Name           string  `json:"name"`
	Slug           string  `json:"slug"`
	Region         string  `json:"region"`
	Repository     *string `json:"repository,omitempty"`
	Branch         *string `json:"branch,omitempty"`
	Cluster        *string `json:"cluster,omitempty"`
}

// Environment mirrors an environment record; Settings is the raw JSON string.
type Environment struct {
	ID            int64  `json:"id"`
	ApplicationID int64  `json:"application_id"`
	Name          string `json:"name"`
	Slug          string `json:"slug"`
	Branch        string `json:"branch"`
	Status        string `json:"status"`
	Settings      string `json:"settings"`
}

// EnvironmentSettings is the JSON stored in Environment.Settings.
type EnvironmentSettings struct {
	Host  string  `json:"host"`
	Image *string `json:"image"`
}

// CreateEnvironmentInput is the POST body for a new environment.
type CreateEnvironmentInput struct {
	Name   string  `json:"name"`
	Slug   string  `json:"slug"`
	Branch string  `json:"branch"`
	Host   *string `json:"host,omitempty"`
	Image  *string `json:"image,omitempty"`
}

// ListApplications returns every application visible to the token.
func (c *Client) ListApplications(ctx context.Context) ([]Application, error) {
	var applications []Application
	if err := c.do(ctx, http.MethodGet, "/api/applications", nil, &applications); err != nil {
		return nil, err
	}
	return applications, nil
}

// FindApplication returns the application with the given slug, or nil.
func (c *Client) FindApplication(ctx context.Context, slug string) (*Application, error) {
	applications, err := c.ListApplications(ctx)
	if err != nil {
		return nil, err
	}
	for i := range applications {
		if applications[i].Slug == slug {
			return &applications[i], nil
		}
	}
	return nil, nil
}

// CreateApplication creates an application and returns the stored record.
func (c *Client) CreateApplication(ctx context.Context, input CreateApplicationInput) (*Application, error) {
	var application Application
	if err := c.do(ctx, http.MethodPost, "/api/applications", input, &application); err != nil {
		return nil, err
	}
	return &application, nil
}

// UpdateApplication patches an application. Fields in patch must be API names.
func (c *Client) UpdateApplication(ctx context.Context, slug string, patch map[string]any) error {
	return c.do(ctx, http.MethodPatch, "/api/applications/"+slug, patch, nil)
}

// DeleteApplication removes an application and everything it owns.
func (c *Client) DeleteApplication(ctx context.Context, slug string) error {
	return c.do(ctx, http.MethodDelete, "/api/applications/"+slug, nil, nil)
}

// ListEnvironments returns the environments of one application.
func (c *Client) ListEnvironments(ctx context.Context, application string) ([]Environment, error) {
	var environments []Environment
	path := fmt.Sprintf("/api/applications/%s/environments", application)
	if err := c.do(ctx, http.MethodGet, path, nil, &environments); err != nil {
		return nil, err
	}
	return environments, nil
}

// FindEnvironment returns the environment with the given slug, or nil.
func (c *Client) FindEnvironment(ctx context.Context, application, slug string) (*Environment, error) {
	environments, err := c.ListEnvironments(ctx, application)
	if err != nil {
		return nil, err
	}
	for i := range environments {
		if environments[i].Slug == slug {
			return &environments[i], nil
		}
	}
	return nil, nil
}

// CreateEnvironment creates an environment under an application.
func (c *Client) CreateEnvironment(ctx context.Context, application string, input CreateEnvironmentInput) (*Environment, error) {
	var environment Environment
	path := fmt.Sprintf("/api/applications/%s/environments", application)
	if err := c.do(ctx, http.MethodPost, path, input, &environment); err != nil {
		return nil, err
	}
	return &environment, nil
}

// UpdateEnvironment patches an environment. Fields in patch must be API names.
func (c *Client) UpdateEnvironment(ctx context.Context, slug string, patch map[string]any) error {
	return c.do(ctx, http.MethodPatch, "/api/environments/"+slug, patch, nil)
}

// DeleteEnvironment removes an environment.
func (c *Client) DeleteEnvironment(ctx context.Context, slug string) error {
	return c.do(ctx, http.MethodDelete, "/api/environments/"+slug, nil, nil)
}

// Deployment is one environment release attempt.
type Deployment struct {
	ID            int64   `json:"id"`
	EnvironmentID int64   `json:"environment_id"`
	CommitSHA     string  `json:"commit_sha"`
	Status        string  `json:"status"`
	TriggeredBy   string  `json:"triggered_by"`
	Image         *string `json:"image"`
	Digest        *string `json:"digest"`
	FailureReason *string `json:"failure_reason"`
	StartedAt     *string `json:"started_at"`
	FinishedAt    *string `json:"finished_at"`
	ApprovedAt    *string `json:"approved_at"`
	CreatedAt     string  `json:"created_at"`
}

// GetDeployment returns one deployment by id.
func (c *Client) GetDeployment(ctx context.Context, id int64) (*Deployment, error) {
	var deployment Deployment
	if err := c.do(ctx, http.MethodGet, fmt.Sprintf("/api/deployments/%d", id), nil, &deployment); err != nil {
		return nil, err
	}
	return &deployment, nil
}

// EnvironmentDoctor is the environment doctor response.
type EnvironmentDoctor struct {
	Environment string `json:"environment"`
	Doctor      struct {
		Status string `json:"status"`
		Counts struct {
			Blockers int64 `json:"blockers"`
			Warnings int64 `json:"warnings"`
			Info     int64 `json:"info"`
		} `json:"counts"`
	} `json:"doctor"`
}

// GetEnvironmentDoctor checks an environment's configuration.
func (c *Client) GetEnvironmentDoctor(ctx context.Context, environment string) (*EnvironmentDoctor, error) {
	var report EnvironmentDoctor
	path := fmt.Sprintf("/api/environments/%s/doctor", environment)
	if err := c.do(ctx, http.MethodGet, path, nil, &report); err != nil {
		return nil, err
	}
	return &report, nil
}

// ReverbStatus is the managed WebSocket state for an environment.
type ReverbStatus struct {
	Enabled        bool     `json:"enabled"`
	Name           string   `json:"name"`
	Hosts          []string `json:"hosts"`
	Replicas       *int64   `json:"replicas"`
	AllowedOrigins []string `json:"allowed_origins"`
	ReadyReplicas  *int64   `json:"ready_replicas"`
	URL            *string  `json:"url"`
	Image          *string  `json:"image"`
}

// AttachReverbInput is the POST body for managed Reverb.
type AttachReverbInput struct {
	Host           *string `json:"host,omitempty"`
	Replicas       *int64  `json:"replicas,omitempty"`
	AllowedOrigins *string `json:"allowed_origins,omitempty"`
}

// GetReverb returns managed Reverb state for an environment.
func (c *Client) GetReverb(ctx context.Context, environment string) (*ReverbStatus, error) {
	var status ReverbStatus
	path := fmt.Sprintf("/api/environments/%s/reverb", environment)
	if err := c.do(ctx, http.MethodGet, path, nil, &status); err != nil {
		return nil, err
	}
	return &status, nil
}

// AttachReverb creates or updates the environment's Reverb resource.
func (c *Client) AttachReverb(ctx context.Context, environment string, input AttachReverbInput) (*ReverbStatus, error) {
	var status ReverbStatus
	path := fmt.Sprintf("/api/environments/%s/reverb", environment)
	if err := c.do(ctx, http.MethodPost, path, input, &status); err != nil {
		return nil, err
	}
	return &status, nil
}

// DetachReverb removes the environment's Reverb resource.
func (c *Client) DetachReverb(ctx context.Context, environment string) error {
	path := fmt.Sprintf("/api/environments/%s/reverb", environment)
	return c.do(ctx, http.MethodDelete, path, nil, nil)
}

// OrganizationSecrets lists shared organization secret keys.
type OrganizationSecrets struct {
	Organization string   `json:"organization"`
	Keys         []string `json:"keys"`
}

// ListOrganizationSecretKeys returns organization-wide secret key names.
func (c *Client) ListOrganizationSecretKeys(ctx context.Context, organization string) ([]string, error) {
	var response OrganizationSecrets
	path := fmt.Sprintf("/api/organizations/%s/secrets", organization)
	if err := c.do(ctx, http.MethodGet, path, nil, &response); err != nil {
		return nil, err
	}
	return response.Keys, nil
}

// SetOrganizationSecrets merges organization-wide secrets.
func (c *Client) SetOrganizationSecrets(ctx context.Context, organization string, values map[string]string) error {
	path := fmt.Sprintf("/api/organizations/%s/secrets", organization)
	return c.do(ctx, http.MethodPut, path, map[string]any{"secrets": values}, nil)
}

// DeleteOrganizationSecret removes one organization-wide secret.
func (c *Client) DeleteOrganizationSecret(ctx context.Context, organization, key string) error {
	path := fmt.Sprintf("/api/organizations/%s/secrets/%s", organization, key)
	return c.do(ctx, http.MethodDelete, path, nil, nil)
}

// CreateOrganizationInput is the POST /organizations body.
type CreateOrganizationInput struct {
	Name                  string  `json:"name"`
	Slug                  string  `json:"slug"`
	MaxApplications       *int64  `json:"max_applications,omitempty"`
	MaxEnvironments       *int64  `json:"max_environments,omitempty"`
	MaxDatabases          *int64  `json:"max_databases,omitempty"`
	MaxCaches             *int64  `json:"max_caches,omitempty"`
	MaxQueues             *int64  `json:"max_queues,omitempty"`
	MaxPreviews           *int64  `json:"max_previews,omitempty"`
	MaxComputeSeconds     *int64  `json:"max_compute_seconds,omitempty"`
	MaxDatabaseGiBSeconds *int64  `json:"max_database_gib_seconds,omitempty"`
	MaxCacheMiBSeconds    *int64  `json:"max_cache_mib_seconds,omitempty"`
	MaxQueueWorkerSeconds *int64  `json:"max_queue_worker_seconds,omitempty"`
	NotificationURL       *string `json:"notification_url,omitempty"`
	NotificationEmail     *string `json:"notification_email,omitempty"`
	UsageAlertThreshold   *int64  `json:"usage_alert_threshold,omitempty"`
	ExportBucket          *string `json:"export_bucket,omitempty"`
	APIIPAllowlist        *string `json:"api_ip_allowlist,omitempty"`
	APIRequestBudget      *int64  `json:"api_request_budget,omitempty"`
}

// CreateOrganization creates a tenant.
func (c *Client) CreateOrganization(ctx context.Context, input CreateOrganizationInput) (*Organization, error) {
	var organization Organization
	if err := c.do(ctx, http.MethodPost, "/api/organizations", input, &organization); err != nil {
		return nil, err
	}
	return &organization, nil
}

// UpdateOrganization patches organization settings.
func (c *Client) UpdateOrganization(ctx context.Context, slug string, patch map[string]any) error {
	return c.do(ctx, http.MethodPatch, "/api/organizations/"+slug, patch, nil)
}

// DeleteOrganization removes a tenant. The API refuses when applications remain.
func (c *Client) DeleteOrganization(ctx context.Context, slug string) error {
	return c.do(ctx, http.MethodDelete, "/api/organizations/"+slug, nil, nil)
}

// Cluster is a registered data-plane cluster.
type Cluster struct {
	ID            int64   `json:"id"`
	Name          string  `json:"name"`
	APIURL        string  `json:"apiUrl"`
	Namespace     string  `json:"namespace"`
	GatewayURL    *string `json:"gatewayUrl"`
	EdgeNamespace string  `json:"edgeNamespace"`
}

type clusterList struct {
	Data []Cluster `json:"data"`
}

// CreateClusterInput is the POST /clusters body.
type CreateClusterInput struct {
	Name          string  `json:"name"`
	APIURL        string  `json:"api_url"`
	Namespace     *string `json:"namespace,omitempty"`
	GatewayURL    *string `json:"gateway_url,omitempty"`
	EdgeNamespace *string `json:"edge_namespace,omitempty"`
	Kubeconfig    string  `json:"kubeconfig"`
}

// ListClusters returns the registered clusters.
func (c *Client) ListClusters(ctx context.Context) ([]Cluster, error) {
	var response clusterList
	if err := c.do(ctx, http.MethodGet, "/api/clusters", nil, &response); err != nil {
		return nil, err
	}
	return response.Data, nil
}

// FindCluster returns a cluster by name, or nil.
func (c *Client) FindCluster(ctx context.Context, name string) (*Cluster, error) {
	clusters, err := c.ListClusters(ctx)
	if err != nil {
		return nil, err
	}
	for i := range clusters {
		if clusters[i].Name == name {
			return &clusters[i], nil
		}
	}
	return nil, nil
}

// CreateCluster registers a cluster and seals its kubeconfig.
func (c *Client) CreateCluster(ctx context.Context, input CreateClusterInput) (*Cluster, error) {
	var cluster Cluster
	if err := c.do(ctx, http.MethodPost, "/api/clusters", input, &cluster); err != nil {
		return nil, err
	}
	return &cluster, nil
}

// DeleteCluster removes a cluster registration.
func (c *Client) DeleteCluster(ctx context.Context, name string) error {
	return c.do(ctx, http.MethodDelete, "/api/clusters/"+name, nil, nil)
}

// EnvironmentVariables is the non-secret variable response.
type EnvironmentVariables struct {
	Environment string            `json:"environment"`
	Variables   map[string]string `json:"variables"`
	Effective   map[string]string `json:"effective"`
}

// EnvironmentSecrets lists secret keys; values are never returned.
type EnvironmentSecrets struct {
	Environment string   `json:"environment"`
	Keys        []string `json:"keys"`
}

// ListEnvironmentVariables returns non-secret variables with real values.
func (c *Client) ListEnvironmentVariables(ctx context.Context, environment string) (map[string]string, error) {
	var response EnvironmentVariables
	path := fmt.Sprintf("/api/environments/%s/variables?reveal=true", environment)
	if err := c.do(ctx, http.MethodGet, path, nil, &response); err != nil {
		return nil, err
	}
	if response.Effective != nil {
		return response.Effective, nil
	}
	return response.Variables, nil
}

// SetEnvironmentVariables merges variables into an environment.
func (c *Client) SetEnvironmentVariables(ctx context.Context, environment string, values map[string]string) error {
	path := fmt.Sprintf("/api/environments/%s/variables", environment)
	return c.do(ctx, http.MethodPut, path, map[string]any{"variables": values}, nil)
}

// DeleteEnvironmentVariable removes one variable.
func (c *Client) DeleteEnvironmentVariable(ctx context.Context, environment, key string) error {
	path := fmt.Sprintf("/api/environments/%s/variables/%s", environment, key)
	return c.do(ctx, http.MethodDelete, path, nil, nil)
}

// ListEnvironmentSecretKeys returns the secret key names for an environment.
func (c *Client) ListEnvironmentSecretKeys(ctx context.Context, environment string) ([]string, error) {
	var response EnvironmentSecrets
	path := fmt.Sprintf("/api/environments/%s/secrets", environment)
	if err := c.do(ctx, http.MethodGet, path, nil, &response); err != nil {
		return nil, err
	}
	return response.Keys, nil
}

// SetEnvironmentSecrets merges secrets and restarts the environment.
func (c *Client) SetEnvironmentSecrets(ctx context.Context, environment string, values map[string]string) error {
	path := fmt.Sprintf("/api/environments/%s/secrets", environment)
	return c.do(ctx, http.MethodPut, path, map[string]any{"secrets": values}, nil)
}

// DeleteEnvironmentSecret removes one secret and restarts the environment.
func (c *Client) DeleteEnvironmentSecret(ctx context.Context, environment, key string) error {
	path := fmt.Sprintf("/api/environments/%s/secrets/%s", environment, key)
	return c.do(ctx, http.MethodDelete, path, nil, nil)
}

// Preview is a pull-request environment.
type Preview struct {
	ID            int64  `json:"id"`
	ApplicationID int64  `json:"application_id"`
	EnvironmentID int64  `json:"environment_id"`
	PullRequest   int64  `json:"pull_request"`
	Branch        string `json:"branch"`
	Host          string `json:"host"`
	Status        string `json:"status"`
}

// CreatePreviewInput is the POST body for an application preview.
type CreatePreviewInput struct {
	PullRequest    int64             `json:"pull_request"`
	Branch         string            `json:"branch"`
	Environment    *string           `json:"environment,omitempty"`
	Image          *string           `json:"image,omitempty"`
	Host           *string           `json:"host,omitempty"`
	DatabaseBranch *bool             `json:"database_branch,omitempty"`
	Env            map[string]string `json:"env,omitempty"`
	Replicas       *int64            `json:"replicas,omitempty"`
	ScaleToZero    *bool             `json:"scale_to_zero,omitempty"`
	SleepTimeout   *int64            `json:"sleep_timeout_seconds,omitempty"`
}

// ListPreviews returns the previews of an application.
func (c *Client) ListPreviews(ctx context.Context, application string) ([]Preview, error) {
	var previews []Preview
	path := fmt.Sprintf("/api/applications/%s/previews", application)
	if err := c.do(ctx, http.MethodGet, path, nil, &previews); err != nil {
		return nil, err
	}
	return previews, nil
}

// FindPreview returns a preview by id.
func (c *Client) FindPreview(ctx context.Context, application string, id int64) (*Preview, error) {
	previews, err := c.ListPreviews(ctx, application)
	if err != nil {
		return nil, err
	}
	for i := range previews {
		if previews[i].ID == id {
			return &previews[i], nil
		}
	}
	return nil, nil
}

// FindPreviewByPullRequest returns a preview by application and PR number.
func (c *Client) FindPreviewByPullRequest(ctx context.Context, application string, pullRequest int64) (*Preview, error) {
	previews, err := c.ListPreviews(ctx, application)
	if err != nil {
		return nil, err
	}
	for i := range previews {
		if previews[i].PullRequest == pullRequest {
			return &previews[i], nil
		}
	}
	return nil, nil
}

// CreatePreview creates a pull-request environment.
func (c *Client) CreatePreview(ctx context.Context, application string, input CreatePreviewInput) (*Preview, error) {
	var preview Preview
	path := fmt.Sprintf("/api/applications/%s/previews", application)
	if err := c.do(ctx, http.MethodPost, path, input, &preview); err != nil {
		return nil, err
	}
	return &preview, nil
}

// UpdatePreview patches preview environment settings.
func (c *Client) UpdatePreview(ctx context.Context, id int64, patch map[string]any) error {
	return c.do(ctx, http.MethodPatch, fmt.Sprintf("/api/previews/%d", id), patch, nil)
}

// DeletePreview removes a preview and its environment.
func (c *Client) DeletePreview(ctx context.Context, id int64) error {
	return c.do(ctx, http.MethodDelete, fmt.Sprintf("/api/previews/%d", id), nil, nil)
}

// Token is an API credential summary. Plaintext is only returned on create.
type Token struct {
	ID                int64   `json:"id"`
	Name              string  `json:"name"`
	Scopes            string  `json:"scopes"`
	Actor             string  `json:"actor"`
	BudgetRequests    *int64  `json:"budget_requests"`
	RequireApproval   bool    `json:"require_approval"`
	ExpiresAt         *string `json:"expires_at"`
	Organization      *string `json:"organization"`
	Application       *string `json:"application"`
	Environment       *string `json:"environment"`
	AllowedClients    *string `json:"allowed_clients"`
	AllowedIPs        *string `json:"allowed_ips"`
	RateLimitOverride *int64  `json:"rate_limit_override"`
	BudgetUsed        int64   `json:"budget_used"`
	BudgetRemaining   *int64  `json:"budget_remaining"`
	LastUsedClient    *string `json:"last_used_client"`
	CreatedAt         string  `json:"created_at"`
}

// CreatedToken is the create response; Token is plaintext and shown once.
type CreatedToken struct {
	Token
	Plaintext string `json:"token"`
}

// CreateTokenInput is the POST /tokens body.
type CreateTokenInput struct {
	Name              string   `json:"name"`
	Scopes            []string `json:"scopes,omitempty"`
	Actor             *string  `json:"actor,omitempty"`
	BudgetRequests    *int64   `json:"budget_requests,omitempty"`
	RequireApproval   *bool    `json:"require_approval,omitempty"`
	Organization      *string  `json:"organization,omitempty"`
	Application       *string  `json:"application,omitempty"`
	Environment       *string  `json:"environment,omitempty"`
	AllowedClients    *string  `json:"allowed_clients,omitempty"`
	AllowedIPs        *string  `json:"allowed_ips,omitempty"`
	RateLimitOverride *int64   `json:"rate_limit_override,omitempty"`
}

// ListTokens returns every token visible to the caller.
func (c *Client) ListTokens(ctx context.Context) ([]Token, error) {
	var tokens []Token
	if err := c.do(ctx, http.MethodGet, "/api/tokens", nil, &tokens); err != nil {
		return nil, err
	}
	return tokens, nil
}

// FindToken returns the token with the given id, or nil.
func (c *Client) FindToken(ctx context.Context, id int64) (*Token, error) {
	tokens, err := c.ListTokens(ctx)
	if err != nil {
		return nil, err
	}
	for i := range tokens {
		if tokens[i].ID == id {
			return &tokens[i], nil
		}
	}
	return nil, nil
}

// FindTokenByName returns the token with the given name, or nil.
func (c *Client) FindTokenByName(ctx context.Context, name string) (*Token, error) {
	tokens, err := c.ListTokens(ctx)
	if err != nil {
		return nil, err
	}
	for i := range tokens {
		if tokens[i].Name == name {
			return &tokens[i], nil
		}
	}
	return nil, nil
}

// CreateToken mints an API token.
func (c *Client) CreateToken(ctx context.Context, input CreateTokenInput) (*CreatedToken, error) {
	var token CreatedToken
	if err := c.do(ctx, http.MethodPost, "/api/tokens", input, &token); err != nil {
		return nil, err
	}
	return &token, nil
}

// UpdateToken patches a token policy.
func (c *Client) UpdateToken(ctx context.Context, id int64, patch map[string]any) error {
	return c.do(ctx, http.MethodPatch, fmt.Sprintf("/api/tokens/%d", id), patch, nil)
}

// DeleteToken revokes a token.
func (c *Client) DeleteToken(ctx context.Context, id int64) error {
	return c.do(ctx, http.MethodDelete, fmt.Sprintf("/api/tokens/%d", id), nil, nil)
}

// Domain is a custom hostname attached to an environment.
type Domain struct {
	ID            int64  `json:"id"`
	EnvironmentID int64  `json:"environment_id"`
	Hostname      string `json:"hostname"`
	Kind          string `json:"kind"`
	Status        string `json:"status"`
}

// ListDomains returns the custom domains of an environment.
func (c *Client) ListDomains(ctx context.Context, environment string) ([]Domain, error) {
	var domains []Domain
	path := fmt.Sprintf("/api/environments/%s/domains", environment)
	if err := c.do(ctx, http.MethodGet, path, nil, &domains); err != nil {
		return nil, err
	}
	return domains, nil
}

// FindDomain returns the domain with the given hostname in an environment, or nil.
func (c *Client) FindDomain(ctx context.Context, environment, hostname string) (*Domain, error) {
	domains, err := c.ListDomains(ctx, environment)
	if err != nil {
		return nil, err
	}
	for i := range domains {
		if domains[i].Hostname == hostname {
			return &domains[i], nil
		}
	}
	return nil, nil
}

// CreateDomain attaches a custom hostname to an environment.
func (c *Client) CreateDomain(ctx context.Context, environment, hostname string) (*Domain, error) {
	var domain Domain
	path := fmt.Sprintf("/api/environments/%s/domains", environment)
	if err := c.do(ctx, http.MethodPost, path, map[string]string{"hostname": hostname}, &domain); err != nil {
		return nil, err
	}
	return &domain, nil
}

// DeleteDomain removes a custom hostname.
func (c *Client) DeleteDomain(ctx context.Context, hostname string) error {
	return c.do(ctx, http.MethodDelete, "/api/domains/"+hostname, nil, nil)
}

func (c *Client) do(ctx context.Context, method, path string, body, out any) error {
	var payload io.Reader
	if body != nil {
		encoded, err := json.Marshal(body)
		if err != nil {
			return fmt.Errorf("encode request: %w", err)
		}
		payload = bytes.NewReader(encoded)
	}

	request, err := http.NewRequestWithContext(ctx, method, c.Endpoint+path, payload)
	if err != nil {
		return fmt.Errorf("build request: %w", err)
	}
	request.Header.Set("Accept", "application/json")
	if body != nil {
		request.Header.Set("Content-Type", "application/json")
	}
	if c.Token != "" {
		request.Header.Set("Authorization", "Bearer "+c.Token)
	}

	response, err := c.HTTP.Do(request)
	if err != nil {
		return fmt.Errorf("%s %s: %w", method, path, err)
	}
	defer response.Body.Close()

	raw, err := io.ReadAll(io.LimitReader(response.Body, 4<<20))
	if err != nil {
		return fmt.Errorf("read response: %w", err)
	}

	if response.StatusCode < 200 || response.StatusCode > 299 {
		return &APIError{Method: method, Path: path, Status: response.StatusCode, Body: strings.TrimSpace(string(raw))}
	}

	if out == nil || len(bytes.TrimSpace(raw)) == 0 {
		return nil
	}
	if err := json.Unmarshal(raw, out); err != nil {
		return fmt.Errorf("decode response: %w", err)
	}
	return nil
}

// APIError is a non-2xx response from the control plane.
type APIError struct {
	Method string
	Path   string
	Status int
	Body   string
}

func (e *APIError) Error() string {
	return fmt.Sprintf("%s %s returned %d: %s", e.Method, e.Path, e.Status, e.Body)
}

// NotFound reports whether the error is a 404.
func (e *APIError) NotFound() bool {
	return e.Status == http.StatusNotFound
}
