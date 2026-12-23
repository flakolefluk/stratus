package client

import (
	"context"
	"errors"
	"fmt"
	"net/http"
)

// Database is a managed or attached Postgres/MySQL resource.
type Database struct {
	Name   string          `json:"name"`
	Spec   DatabaseSpec    `json:"spec"`
	Status *DatabaseStatus `json:"status"`
}

// DatabaseSpec mirrors the CR spec the API returns (camelCase).
type DatabaseSpec struct {
	Application       string   `json:"application"`
	External          bool     `json:"external"`
	ExternalProvider  *string  `json:"externalProvider"`
	Engine            string   `json:"engine"`
	Version           string   `json:"version"`
	StorageGb         int64    `json:"storageGb"`
	Extensions        []string `json:"extensions"`
	Retention         *int64   `json:"retention"`
	BackupSchedule    *string  `json:"backupSchedule"`
	PoolSize          *int64   `json:"poolSize"`
	SleepAfterSeconds *int64   `json:"sleepAfterSeconds"`
	ReadReplicas      *int64   `json:"readReplicas"`
}

// DatabaseStatus reports readiness and the connection endpoint.
type DatabaseStatus struct {
	Ready    bool    `json:"ready"`
	Sleeping bool    `json:"sleeping"`
	Host     *string `json:"host"`
	Port     *int32  `json:"port"`
}

// CreateDatabaseInput is the POST body for a database.
type CreateDatabaseInput struct {
	Name              string   `json:"name"`
	Engine            *string  `json:"engine,omitempty"`
	Version           *string  `json:"version,omitempty"`
	StorageGb         *int64   `json:"storage_gb,omitempty"`
	Extensions        []string `json:"extensions,omitempty"`
	Retention         *int64   `json:"retention,omitempty"`
	BackupSchedule    *string  `json:"backup_schedule,omitempty"`
	SleepAfterSeconds *int64   `json:"sleep_after_seconds,omitempty"`
	PoolSize          *int64   `json:"pool_size,omitempty"`
	ReadReplicas      *int64   `json:"read_replicas,omitempty"`
	External          *bool    `json:"external,omitempty"`
	URL               *string  `json:"url,omitempty"`
	Provider          *string  `json:"provider,omitempty"`
}

// Cache is a managed or attached Redis/Valkey resource.
type Cache struct {
	Name   string       `json:"name"`
	Spec   CacheSpec    `json:"spec"`
	Status *CacheStatus `json:"status"`
}

// CacheSpec mirrors the CR spec the API returns (camelCase).
type CacheSpec struct {
	Application       string  `json:"application"`
	SizeMb            int64   `json:"sizeMb"`
	EvictionPolicy    string  `json:"evictionPolicy"`
	External          bool    `json:"external"`
	ExternalProvider  *string `json:"externalProvider"`
	SleepAfterSeconds *int64  `json:"sleepAfterSeconds"`
	Host              *string `json:"-"`
}

// CacheStatus reports readiness and the connection endpoint.
type CacheStatus struct {
	Ready    bool    `json:"ready"`
	Sleeping bool    `json:"sleeping"`
	Host     *string `json:"host"`
	Port     *int32  `json:"port"`
}

// CreateCacheInput is the POST body for a cache.
type CreateCacheInput struct {
	Name              string  `json:"name"`
	SizeMb            *int64  `json:"size_mb,omitempty"`
	EvictionPolicy    *string `json:"eviction_policy,omitempty"`
	SleepAfterSeconds *int64  `json:"sleep_after_seconds,omitempty"`
	External          *bool   `json:"external,omitempty"`
	URL               *string `json:"url,omitempty"`
	Provider          *string `json:"provider,omitempty"`
}

// Bucket is an external S3 bucket attached to an application.
type Bucket struct {
	ID            int64  `json:"id"`
	Name          string `json:"name"`
	Endpoint      string `json:"endpoint"`
	Region        string `json:"region"`
	BucketName    string `json:"bucket_name"`
	PathStyle     bool   `json:"path_style"`
	ApplicationID int64  `json:"application_id"`
}

// CreateBucketInput is the POST body for a bucket.
type CreateBucketInput struct {
	Name            string  `json:"name"`
	Endpoint        *string `json:"endpoint,omitempty"`
	BucketName      string  `json:"bucket_name"`
	Region          *string `json:"region,omitempty"`
	PathStyle       *bool   `json:"path_style,omitempty"`
	AccessKeyID     string  `json:"access_key_id"`
	SecretAccessKey string  `json:"secret_access_key"`
}

// UpdateBucketInput patches a bucket and can rotate its credentials.
type UpdateBucketInput struct {
	Endpoint        *string `json:"endpoint,omitempty"`
	BucketName      *string `json:"bucket_name,omitempty"`
	Region          *string `json:"region,omitempty"`
	PathStyle       *bool   `json:"path_style,omitempty"`
	AccessKeyID     *string `json:"access_key_id,omitempty"`
	SecretAccessKey *string `json:"secret_access_key,omitempty"`
}

// ListDatabases returns the databases of an application.
func (c *Client) ListDatabases(ctx context.Context, application string) ([]Database, error) {
	var databases []Database
	if err := c.do(ctx, http.MethodGet, fmt.Sprintf("/api/applications/%s/databases", application), nil, &databases); err != nil {
		return nil, err
	}
	return databases, nil
}

// FindDatabase returns the database with the given name, or nil.
func (c *Client) FindDatabase(ctx context.Context, application, name string) (*Database, error) {
	databases, err := c.ListDatabases(ctx, application)
	if err != nil {
		return nil, err
	}
	for i := range databases {
		if databases[i].Name == name {
			return &databases[i], nil
		}
	}
	return nil, nil
}

// CreateDatabase provisions or attaches a database.
func (c *Client) CreateDatabase(ctx context.Context, application string, input CreateDatabaseInput) (*Database, error) {
	var database Database
	path := fmt.Sprintf("/api/applications/%s/databases", application)
	if err := c.do(ctx, http.MethodPost, path, input, &database); err != nil {
		return nil, err
	}
	return &database, nil
}

// UpdateDatabase patches a database.
func (c *Client) UpdateDatabase(ctx context.Context, name string, patch map[string]any) error {
	return c.do(ctx, http.MethodPatch, "/api/databases/"+name, patch, nil)
}

// DeleteDatabase removes a database.
func (c *Client) DeleteDatabase(ctx context.Context, name string) error {
	return c.do(ctx, http.MethodDelete, "/api/databases/"+name, nil, nil)
}

// ListCaches returns the caches of an application.
func (c *Client) ListCaches(ctx context.Context, application string) ([]Cache, error) {
	var caches []Cache
	if err := c.do(ctx, http.MethodGet, fmt.Sprintf("/api/applications/%s/caches", application), nil, &caches); err != nil {
		return nil, err
	}
	return caches, nil
}

// FindCache returns the cache with the given name, or nil.
func (c *Client) FindCache(ctx context.Context, application, name string) (*Cache, error) {
	caches, err := c.ListCaches(ctx, application)
	if err != nil {
		return nil, err
	}
	for i := range caches {
		if caches[i].Name == name {
			return &caches[i], nil
		}
	}
	return nil, nil
}

// CreateCache provisions or attaches a cache.
func (c *Client) CreateCache(ctx context.Context, application string, input CreateCacheInput) (*Cache, error) {
	var cache Cache
	path := fmt.Sprintf("/api/applications/%s/caches", application)
	if err := c.do(ctx, http.MethodPost, path, input, &cache); err != nil {
		return nil, err
	}
	return &cache, nil
}

// UpdateCache patches a cache.
func (c *Client) UpdateCache(ctx context.Context, name string, patch map[string]any) error {
	return c.do(ctx, http.MethodPatch, "/api/caches/"+name, patch, nil)
}

// DeleteCache removes a cache.
func (c *Client) DeleteCache(ctx context.Context, name string) error {
	return c.do(ctx, http.MethodDelete, "/api/caches/"+name, nil, nil)
}

// ListBuckets returns the buckets attached to an application.
func (c *Client) ListBuckets(ctx context.Context, application string) ([]Bucket, error) {
	var buckets []Bucket
	if err := c.do(ctx, http.MethodGet, fmt.Sprintf("/api/applications/%s/buckets", application), nil, &buckets); err != nil {
		return nil, err
	}
	return buckets, nil
}

// FindBucket returns the bucket with the given name, or nil.
func (c *Client) FindBucket(ctx context.Context, application, name string) (*Bucket, error) {
	buckets, err := c.ListBuckets(ctx, application)
	if err != nil {
		return nil, err
	}
	for i := range buckets {
		if buckets[i].Name == name {
			return &buckets[i], nil
		}
	}
	return nil, nil
}

// CreateBucket attaches an S3 bucket.
func (c *Client) CreateBucket(ctx context.Context, application string, input CreateBucketInput) (*Bucket, error) {
	var bucket Bucket
	path := fmt.Sprintf("/api/applications/%s/buckets", application)
	if err := c.do(ctx, http.MethodPost, path, input, &bucket); err != nil {
		return nil, err
	}
	return &bucket, nil
}

// UpdateBucket patches a bucket.
func (c *Client) UpdateBucket(ctx context.Context, name string, patch UpdateBucketInput) error {
	return c.do(ctx, http.MethodPatch, "/api/buckets/"+name, patch, nil)
}

// DeleteBucket removes a bucket attachment.
func (c *Client) DeleteBucket(ctx context.Context, name string) error {
	return c.do(ctx, http.MethodDelete, "/api/buckets/"+name, nil, nil)
}

// IgnoreNotFound converts a 404 into nil, for delete paths.
func IgnoreNotFound(err error) error {
	var apiErr *APIError
	if errors.As(err, &apiErr) && apiErr.NotFound() {
		return nil
	}
	return err
}

// Queue is a worker attachment for an environment.
type Queue struct {
	Name   string       `json:"name"`
	Spec   QueueSpec    `json:"spec"`
	Status *QueueStatus `json:"status"`
}

// QueueSpec mirrors the CR spec the API returns (camelCase).
type QueueSpec struct {
	Application string   `json:"application"`
	Environment string   `json:"environment"`
	Name        string   `json:"name"`
	MaxWorkers  int64    `json:"maxWorkers"`
	MinWorkers  int64    `json:"minWorkers"`
	Fifo        bool     `json:"fifo"`
	KeepAwake   bool     `json:"keepAwake"`
	Command     []string `json:"command"`
	AlertDepth  *int64   `json:"alertDepth"`
}

// QueueStatus reports the worker count.
type QueueStatus struct {
	Ready          bool   `json:"ready"`
	DesiredWorkers *int64 `json:"desiredWorkers"`
}

// CreateQueueInput is the POST body for a queue.
type CreateQueueInput struct {
	Name        string   `json:"name"`
	Environment string   `json:"environment"`
	QueueName   *string  `json:"queue_name,omitempty"`
	MaxWorkers  *int64   `json:"max_workers,omitempty"`
	MinWorkers  *int64   `json:"min_workers,omitempty"`
	AlertDepth  *int64   `json:"alert_depth,omitempty"`
	Fifo        *bool    `json:"fifo,omitempty"`
	KeepAwake   *bool    `json:"keep_awake,omitempty"`
	Command     []string `json:"command,omitempty"`
}

// ListQueues returns the queues of an application.
func (c *Client) ListQueues(ctx context.Context, application string) ([]Queue, error) {
	var queues []Queue
	if err := c.do(ctx, http.MethodGet, fmt.Sprintf("/api/applications/%s/queues", application), nil, &queues); err != nil {
		return nil, err
	}
	return queues, nil
}

// FindQueue returns the queue with the given name, or nil.
func (c *Client) FindQueue(ctx context.Context, application, name string) (*Queue, error) {
	queues, err := c.ListQueues(ctx, application)
	if err != nil {
		return nil, err
	}
	for i := range queues {
		if queues[i].Name == name {
			return &queues[i], nil
		}
	}
	return nil, nil
}

// CreateQueue attaches a worker queue.
func (c *Client) CreateQueue(ctx context.Context, application string, input CreateQueueInput) (*Queue, error) {
	var queue Queue
	path := fmt.Sprintf("/api/applications/%s/queues", application)
	if err := c.do(ctx, http.MethodPost, path, input, &queue); err != nil {
		return nil, err
	}
	return &queue, nil
}

// UpdateQueue patches a queue.
func (c *Client) UpdateQueue(ctx context.Context, name string, patch map[string]any) error {
	return c.do(ctx, http.MethodPatch, "/api/queues/"+name, patch, nil)
}

// DeleteQueue removes a queue.
func (c *Client) DeleteQueue(ctx context.Context, name string) error {
	return c.do(ctx, http.MethodDelete, "/api/queues/"+name, nil, nil)
}

// Organization is a tenant boundary with quotas and API policy settings.
type Organization struct {
	ID                    int64   `json:"id"`
	Name                  string  `json:"name"`
	Slug                  string  `json:"slug"`
	MaxApplications       *int64  `json:"max_applications"`
	MaxEnvironments       *int64  `json:"max_environments"`
	MaxDatabases          *int64  `json:"max_databases"`
	MaxCaches             *int64  `json:"max_caches"`
	MaxQueues             *int64  `json:"max_queues"`
	MaxPreviews           *int64  `json:"max_previews"`
	MaxComputeSeconds     *int64  `json:"max_compute_seconds"`
	MaxDatabaseGiBSeconds *int64  `json:"max_database_gib_seconds"`
	MaxCacheMiBSeconds    *int64  `json:"max_cache_mib_seconds"`
	MaxQueueWorkerSeconds *int64  `json:"max_queue_worker_seconds"`
	NotificationURL       *string `json:"notification_url"`
	NotificationEmail     *string `json:"notification_email"`
	UsageAlertThreshold   int64   `json:"usage_alert_threshold"`
	ExportBucket          *string `json:"export_bucket"`
	AuditRetentionDays    *int64  `json:"audit_retention_days"`
	APIIPAllowlist        *string `json:"api_ip_allowlist"`
	APIRequestBudget      *int64  `json:"api_request_budget"`
}

// ListOrganizations returns every organization visible to the token.
func (c *Client) ListOrganizations(ctx context.Context) ([]Organization, error) {
	var organizations []Organization
	if err := c.do(ctx, http.MethodGet, "/api/organizations", nil, &organizations); err != nil {
		return nil, err
	}
	return organizations, nil
}

// FindOrganization returns the organization with the given slug, or nil.
func (c *Client) FindOrganization(ctx context.Context, slug string) (*Organization, error) {
	organizations, err := c.ListOrganizations(ctx)
	if err != nil {
		return nil, err
	}
	for i := range organizations {
		if organizations[i].Slug == slug {
			return &organizations[i], nil
		}
	}
	return nil, nil
}
