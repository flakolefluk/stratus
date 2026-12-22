package jobs

import (
	"context"
	"errors"
	"time"

	"go.laravel.com/db"
	"go.laravel.com/queue"
)

// RecordFixtureEvent records a fixture event when a worker processes it.
type RecordFixtureEvent struct {
	Event string `json:"event"`
	Sleep int    `json:"sleep"`
}

func (j RecordFixtureEvent) Handle(ctx context.Context) error {
	if j.Sleep > 0 {
		time.Sleep(time.Duration(j.Sleep) * time.Second)
	}
	now := time.Now().UTC()
	return db.Table("fixture_events").Insert(ctx, db.Values{
		"event":      j.Event,
		"created_at": now,
		"updated_at": now,
	})
}

// FailFixtureEvent fails on its first attempt, records the failure, and
// succeeds on retry with a `<event>-retried` event.
type FailFixtureEvent struct {
	Event string `json:"event"`
}

func (j FailFixtureEvent) Handle(ctx context.Context) error {
	exists, err := db.Table("fixture_events").Where("event", "=", j.Event).Exists(ctx)
	if err != nil {
		return err
	}
	now := time.Now().UTC()
	if !exists {
		if err := db.Table("fixture_events").Insert(ctx, db.Values{
			"event":      j.Event,
			"created_at": now,
			"updated_at": now,
		}); err != nil {
			return err
		}
		return errors.New("fixture job failed on first attempt")
	}
	return db.Table("fixture_events").Insert(ctx, db.Values{
		"event":      j.Event + "-retried",
		"created_at": now,
		"updated_at": now,
	})
}

func (FailFixtureEvent) JobOptions() queue.Options {
	return queue.Options{Tries: 1}
}
