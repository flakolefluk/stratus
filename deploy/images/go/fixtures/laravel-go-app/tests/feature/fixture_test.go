package feature_test

import (
	"testing"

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
