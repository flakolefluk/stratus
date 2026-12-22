package feature_test

import (
	"net/url"
	"testing"

	"go.laravel.com/broadcasttest"
	"go.laravel.com/laraveltest"

	"app/tests"
)

func TestHealthAndIndexRespond(t *testing.T) {
	client := tests.New(t)

	client.Get("/up").AssertOK()
	client.Get("/").AssertOK().AssertSee("laravel-go fixture release=unset")
}

func TestFixtureReportsDatabaseQueueSchedulerAndEnv(t *testing.T) {
	t.Setenv("FIXTURE_RELEASE", "unit")
	client := tests.New(t)

	client.GetJSON("/fixture").
		AssertOK().
		AssertJSONPath("framework", "laravel-go").
		AssertJSONPath("release", "unit").
		AssertJSONPath("app_env", "testing").
		AssertJSONPath("app_debug", true).
		AssertJSONPath("db_ok", true).
		AssertJSONPathWhere("migrations", func(count int) bool { return count >= 4 }).
		AssertJSONPath("events", []any{}).
		AssertJSONPath("failed_jobs", 0).
		AssertJSONPath("queue_connection", "sync").
		AssertJSONPath("cache_store", "memory").
		AssertJSONPath("session_driver", "memory").
		AssertJSONPath("scheduler", "fixture:heartbeat every minute").
		AssertJSONPath("reverb_configured", false)
}

func TestFixtureReportsReverbAliases(t *testing.T) {
	env := map[string]string{
		"BROADCAST_CONNECTION": "reverb",
		"REVERB_APP_ID":        "10001",
		"REVERB_APP_KEY":       "key",
		"REVERB_APP_SECRET":    "secret",
		"REVERB_HOST":          "ws.example.test",
		"REVERB_PORT":          "443",
		"REVERB_SCHEME":        "https",
		"VITE_REVERB_APP_KEY":  "key",
		"VITE_REVERB_HOST":     "ws.example.test",
		"VITE_REVERB_PORT":     "443",
		"VITE_REVERB_SCHEME":   "https",
		"PUSHER_APP_ID":        "10001",
		"PUSHER_APP_KEY":       "key",
		"PUSHER_APP_SECRET":    "secret",
		"PUSHER_HOST":          "ws.example.test",
		"PUSHER_PORT":          "443",
		"PUSHER_SCHEME":        "https",
	}
	client := tests.New(t)
	for key, value := range env {
		t.Setenv(key, value)
	}

	response := client.GetJSON("/fixture").
		AssertOK().
		AssertJSONPath("reverb_configured", true).
		AssertJSONPath("reverb_host", "ws.example.test").
		AssertJSONPath("reverb_scheme", "https").
		AssertJSONPath("pusher_host", "ws.example.test").
		AssertJSONPath("broadcast_connection", "reverb")
	for key := range env {
		response.AssertJSONPath("reverb_aliases."+key, true)
	}
}

func TestBroadcastEndpointPublishesImmediately(t *testing.T) {
	client := tests.New(t)
	broadcasts := broadcasttest.New(client)

	client.Get("/fixture/broadcast?event=fixture.updated&channel=fixture&message=hello-fanout").
		AssertOK().
		AssertJSONPath("published", "fixture.updated").
		AssertJSONPath("channel", "fixture").
		AssertJSONPath("message", "hello-fanout")

	sent := broadcasts.Named("fixture.updated")
	if len(sent) != 1 {
		t.Fatalf("named broadcasts = %d, want 1", len(sent))
	}
	if sent[0].Queued || len(sent[0].Channels) != 1 || sent[0].Channels[0].String() != "fixture" {
		t.Fatalf("unexpected broadcast channel/queue state: %+v", sent[0])
	}
	if sent[0].Payload()["message"] != "hello-fanout" {
		t.Fatalf("broadcast payload = %v", sent[0].Payload())
	}
}

func TestPrivateChannelAuthorization(t *testing.T) {
	client := tests.New(t, laraveltest.Env(map[string]string{
		"BROADCAST_CONNECTION": "reverb",
		"REVERB_APP_ID":        "10001",
		"REVERB_APP_KEY":       "key",
		"REVERB_APP_SECRET":    "secret",
		"REVERB_HOST":          "127.0.0.1",
		"REVERB_PORT":          "8080",
		"REVERB_SCHEME":        "http",
	}))

	auth := client.Post("/broadcasting/auth", url.Values{
		"socket_id":    {"123.456"},
		"channel_name": {"private-fixture.demo"},
	}).AssertOK()
	if got, ok := auth.JSON[map[string]any]()["auth"].(string); !ok || got == "" {
		t.Fatalf("authorization grant = %v", auth.JSON[map[string]any]())
	}
	client.Post("/broadcasting/auth", url.Values{
		"socket_id":    {"123.456"},
		"channel_name": {"private-fixture.other"},
	}).AssertForbidden()
}

func TestHeartbeatCommandRecordsAnEvent(t *testing.T) {
	client := tests.New(t)

	client.Command("fixture:heartbeat").
		AssertSuccessful().
		AssertErrorOutputContains("Recorded fixture heartbeat.")
	client.AssertDatabaseHas("fixture_events", map[string]any{"event": "heartbeat"})
	client.GetJSON("/fixture").
		AssertOK().
		AssertJSONPath("events", []any{"heartbeat"})
}

func TestScheduleRunRunsHeartbeat(t *testing.T) {
	client := tests.New(t)

	client.Command("schedule:run").AssertSuccessful()
	client.AssertDatabaseHas("fixture_events", map[string]any{"event": "heartbeat"})
	client.GetJSON("/fixture").
		AssertOK().
		AssertJSONPath("scheduler", "fixture:heartbeat every minute").
		AssertJSONPath("events", []any{"heartbeat"})
}

func TestRecordEventWritesDirectly(t *testing.T) {
	client := tests.New(t)

	client.Get("/fixture/record?event=direct-unit").
		AssertOK().
		AssertJSONPath("recorded", "direct-unit")
	client.GetJSON("/fixture").
		AssertOK().
		AssertJSONPath("events", []any{"direct-unit"})
}

func TestQueueJobRecordsAnEvent(t *testing.T) {
	client := tests.New(t)

	client.Get("/fixture/queue?event=queued-unit").AssertOK()
	client.GetJSON("/fixture").
		AssertOK().
		AssertJSONPath("events", []any{"queued-unit"})
}

func TestFailingJobIsRecordedAndRetried(t *testing.T) {
	client := tests.New(t, laraveltest.Env(map[string]string{"QUEUE_CONNECTION": "database"}))

	client.Get("/fixture/fail?event=unit-fail").AssertOK()
	client.Command("queue:work --max-jobs=1 --stop-when-empty").AssertSuccessful()
	client.GetJSON("/fixture").
		AssertOK().
		AssertJSONPath("failed_jobs", 1).
		AssertJSONPath("events", []any{"unit-fail"})

	client.Command("queue:retry all").AssertSuccessful()
	client.GetJSON("/fixture").
		AssertOK().
		AssertJSONPath("failed_jobs", 0)

	client.Command("queue:work --max-jobs=1 --stop-when-empty").AssertSuccessful()
	client.GetJSON("/fixture").
		AssertOK().
		AssertJSONPath("events", []any{"unit-fail", "unit-fail-retried"})
}

func TestVersionEndpointReportsGoAndFramework(t *testing.T) {
	client := tests.New(t)

	client.GetJSON("/api/version").
		AssertOK().
		AssertJSONPathWhere("laravel", func(version string) bool { return version != "" }).
		AssertJSONPathWhere("go", func(version string) bool { return version != "" })
}
