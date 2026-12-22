package fixture

import (
	"os"
	"runtime"
	"strconv"
	"strings"
	"time"

	laravel "go.laravel.com"
	"go.laravel.com/broadcast"
	"go.laravel.com/config"
	"go.laravel.com/db"
	"go.laravel.com/queue"
	"go.laravel.com/web"

	"app/jobs"
)

const SchedulerDescription = "fixture:heartbeat every minute"

// reverbKeys mirrors the managed Reverb variables injected by Stratus.
var reverbKeys = []string{
	"BROADCAST_CONNECTION",
	"REVERB_APP_ID",
	"REVERB_APP_KEY",
	"REVERB_APP_SECRET",
	"REVERB_HOST",
	"REVERB_PORT",
	"REVERB_SCHEME",
	"VITE_REVERB_APP_KEY",
	"VITE_REVERB_HOST",
	"VITE_REVERB_PORT",
	"VITE_REVERB_SCHEME",
	"PUSHER_APP_ID",
	"PUSHER_APP_KEY",
	"PUSHER_APP_SECRET",
	"PUSHER_HOST",
	"PUSHER_PORT",
	"PUSHER_SCHEME",
}

func envValue(key string) string {
	return os.Getenv(key)
}

func envPresent(key string) bool {
	return os.Getenv(key) != ""
}

func reverbAliases() map[string]bool {
	aliases := make(map[string]bool, len(reverbKeys))
	for _, key := range reverbKeys {
		aliases[key] = envPresent(key)
	}
	return aliases
}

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
		"reverb_aliases":   reverbAliases(),
		"reverb_configured": envValue("BROADCAST_CONNECTION") == "reverb" &&
			envPresent("REVERB_APP_KEY") && envPresent("PUSHER_APP_KEY"),
		"reverb_host":          envValue("REVERB_HOST"),
		"reverb_scheme":        envValue("REVERB_SCHEME"),
		"pusher_host":          envValue("PUSHER_HOST"),
		"broadcast_connection": envValue("BROADCAST_CONNECTION"),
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

// Broadcast publishes a fixture event immediately through the configured
// broadcaster, proving REVERB_* injection and app-side fan-out.
func Broadcast(r *web.Request) *web.Response {
	event := r.FormValue("event")
	if event == "" {
		event = "fixture.broadcast"
	}
	channelName := r.FormValue("channel")
	if channelName == "" {
		channelName = "fixture"
	}
	message := r.FormValue("message")
	if message == "" {
		message = "hello"
	}
	channel := broadcast.Public(channelName)
	if name, ok := strings.CutPrefix(channelName, "private-"); ok {
		channel = broadcast.Private(name)
	}
	if err := broadcast.SendNow(r, channel, event, map[string]any{"message": message}); err != nil {
		response := web.JSON(map[string]any{"error": err.Error()})
		response.Status = 500
		return response
	}
	return web.JSON(map[string]any{"published": event, "channel": channelName, "message": message})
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
