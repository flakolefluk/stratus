package feature_test

import (
	"testing"

	"go.laravel.com/laraveltest"

	"app/tests"
)

func TestHealthAndFixtureReportDatabaseFrontendAndEnv(t *testing.T) {
	t.Setenv("FIXTURE_RELEASE", "unit")
	client := tests.New(t)

	client.Get("/up").AssertOK()
	client.GetJSON("/fixture").
		AssertOK().
		AssertJSONPath("framework", "laravel-go").
		AssertJSONPath("release", "unit").
		AssertJSONPath("app_env", "testing").
		AssertJSONPath("app_debug", true).
		AssertJSONPath("db_ok", true).
		AssertJSONPathWhere("migrations", func(count int) bool { return count >= 5 }).
		AssertJSONPath("events", []any{}).
		AssertJSONPath("failed_jobs", 0).
		AssertJSONPath("queue_connection", "sync").
		AssertJSONPath("cache_store", "memory").
		AssertJSONPath("session_driver", "memory").
		AssertJSONPath("scheduler", "fixture:heartbeat every minute")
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

func TestHeartbeatCommandAndScheduleRun(t *testing.T) {
	client := tests.New(t)

	client.Command("fixture:heartbeat").AssertSuccessful()
	client.GetJSON("/fixture").
		AssertOK().
		AssertJSONPath("events", []any{"heartbeat"})

	client.Command("schedule:run").AssertSuccessful()
	client.GetJSON("/fixture").
		AssertOK().
		AssertJSONPath("events", []any{"heartbeat", "heartbeat"})
}
