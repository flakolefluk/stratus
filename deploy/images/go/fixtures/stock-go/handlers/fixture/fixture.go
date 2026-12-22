package fixture

import (
	"encoding/json"
	"os"
	"path/filepath"
	"runtime"
	"strconv"
	"time"

	laravel "go.laravel.com"
	"go.laravel.com/config"
	"go.laravel.com/db"
	"go.laravel.com/queue"
	"go.laravel.com/web"

	"app/jobs"
)

const SchedulerDescription = "fixture:heartbeat every minute"

func release() string {
	if value := os.Getenv("FIXTURE_RELEASE"); value != "" {
		return value
	}
	return "unset"
}

func appBasePath() string {
	if value := os.Getenv("APP_BASE_PATH"); value != "" {
		return value
	}
	return "."
}

type manifestEntry struct {
	File    string `json:"file"`
	IsEntry bool   `json:"isEntry"`
}

// frontendAssets reports whether Vite built resources/js/app.tsx into
// public/build and the entry asset exists in the deployed tree.
func frontendAssets() (bool, string) {
	manifestPath := filepath.Join(appBasePath(), "public", "build", "manifest.json")
	data, err := os.ReadFile(manifestPath)
	if err != nil {
		return false, ""
	}
	entries := map[string]manifestEntry{}
	if err := json.Unmarshal(data, &entries); err != nil {
		return false, ""
	}
	entry, ok := entries["resources/js/app.tsx"]
	if !ok || entry.File == "" {
		for _, candidate := range entries {
			if candidate.IsEntry {
				entry = candidate
				ok = true
				break
			}
		}
	}
	if !ok || entry.File == "" {
		return false, ""
	}
	if _, err := os.Stat(filepath.Join(appBasePath(), "public", "build", entry.File)); err != nil {
		return false, entry.File
	}
	return true, entry.File
}

func Show(r *web.Request) *web.Response {
	cfg := config.From(r)
	frontendBuilt, frontendEntry := frontendAssets()
	payload := map[string]any{
		"framework":        "laravel-go",
		"laravel":          laravel.Version,
		"go":               runtime.Version(),
		"release":          release(),
		"app_env":          string(cfg.App.Env),
		"app_debug":        cfg.App.Debug,
		"app_url":          cfg.App.URL,
		"queue_connection": cfg.Queue.Default,
		"cache_store":      cfg.Cache.Store,
		"session_driver":   cfg.Session.Driver,
		"scheduler":        SchedulerDescription,
		"frontend_built":   frontendBuilt,
		"frontend_entry":   frontendEntry,
	}

	migrations, err := db.Table("migrations").Count(r)
	if err != nil {
		payload["db_ok"] = false
		payload["db_error"] = err.Error()
		payload["failed_jobs"] = 0
		payload["events"] = []string{}
		response := web.JSON(payload)
		response.Status = 500
		return response
	}

	events, eventsErr := db.Table("fixture_events").OrderBy("id").Pluck[string](r, "event")
	if eventsErr != nil {
		payload["db_ok"] = false
		payload["db_error"] = eventsErr.Error()
		payload["migrations"] = migrations
		payload["failed_jobs"] = 0
		payload["events"] = []string{}
		response := web.JSON(payload)
		response.Status = 500
		return response
	}
	if events == nil {
		events = []string{}
	}

	failedJobs, err := db.Table("failed_jobs").Count(r)
	if err != nil {
		payload["db_ok"] = false
		payload["db_error"] = err.Error()
		payload["migrations"] = migrations
		payload["events"] = events
		payload["failed_jobs"] = 0
		response := web.JSON(payload)
		response.Status = 500
		return response
	}

	payload["db_ok"] = true
	payload["migrations"] = migrations
	payload["events"] = events
	payload["failed_jobs"] = failedJobs
	return web.JSON(payload)
}

func RecordEvent(r *web.Request) *web.Response {
	event := r.FormValue("event")
	if event == "" {
		event = "fixture-event"
	}
	now := time.Now().UTC()
	err := db.Table("fixture_events").Insert(r, db.Values{
		"event":      event,
		"created_at": now,
		"updated_at": now,
	})
	if err != nil {
		response := web.JSON(map[string]any{"error": err.Error()})
		response.Status = 500
		return response
	}
	return web.JSON(map[string]any{"recorded": event})
}

func DispatchQueue(r *web.Request) *web.Response {
	event := r.FormValue("event")
	if event == "" {
		event = "queue-job"
	}
	sleep, _ := strconv.Atoi(r.FormValue("sleep"))
	id, err := queue.Dispatch(r, jobs.RecordFixtureEvent{Event: event, Sleep: sleep})
	if err != nil {
		response := web.JSON(map[string]any{"error": err.Error()})
		response.Status = 500
		return response
	}
	return web.JSON(map[string]any{"dispatched": id, "event": event})
}

func DispatchFail(r *web.Request) *web.Response {
	event := r.FormValue("event")
	if event == "" {
		event = "fixture-fail"
	}
	id, err := queue.Dispatch(r, jobs.FailFixtureEvent{Event: event})
	if err != nil {
		response := web.JSON(map[string]any{"error": err.Error()})
		response.Status = 500
		return response
	}
	return web.JSON(map[string]any{"dispatched": id, "event": event})
}
