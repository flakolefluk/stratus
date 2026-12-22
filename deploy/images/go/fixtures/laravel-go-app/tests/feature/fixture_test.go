package feature_test

import (
	"testing"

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
		AssertJSONPath("scheduler", "fixture:heartbeat every minute")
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

func TestVersionEndpointReportsGoAndFramework(t *testing.T) {
	client := tests.New(t)

	client.GetJSON("/api/version").
		AssertOK().
		AssertJSONPathWhere("laravel", func(version string) bool { return version != "" }).
		AssertJSONPathWhere("go", func(version string) bool { return version != "" })
}
