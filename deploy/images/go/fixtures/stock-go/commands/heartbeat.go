package commands

import (
	"context"
	"time"

	"go.laravel.com/console"
	"go.laravel.com/db"
)

// Heartbeat records a fixture event, used by the scheduler and queue phases.
type Heartbeat struct{}

func (*Heartbeat) Name() string        { return "fixture:heartbeat" }
func (*Heartbeat) Description() string { return "Record a fixture heartbeat event" }

func (*Heartbeat) Run(ctx context.Context, c *console.Console) error {
	now := time.Now().UTC()
	err := db.Table("fixture_events").Insert(ctx, db.Values{
		"event":      "heartbeat",
		"created_at": now,
		"updated_at": now,
	})
	if err != nil {
		return err
	}

	c.Success("Recorded fixture heartbeat.")

	return nil
}
