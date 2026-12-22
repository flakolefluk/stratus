package fixture

import (
	"os"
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

func Index(*web.Request) *web.Response {
	return web.Text("laravel-go fixture release=" + release())
}

func Show(r *web.Request) *web.Response {
	cfg := config.From(r)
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

func release() string {
	if value := os.Getenv("FIXTURE_RELEASE"); value != "" {
		return value
	}
	return "unset"
}

// DispatchQueue queues a fixture job that records an event.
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

// RecordEvent inserts a fixture event directly, used to prove preview database
// branch isolation without waiting for a queue worker.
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

// DispatchFail queues a fixture job that fails once, then succeeds on retry.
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
