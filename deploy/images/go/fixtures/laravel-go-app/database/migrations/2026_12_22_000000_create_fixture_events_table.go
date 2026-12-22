package migrations

import (
	"context"

	"go.laravel.com/schema"
)

func createFixtureEventsTable(ctx context.Context) error {
	return schema.Create(ctx, "fixture_events", func(table *schema.Blueprint) {
		table.ID()
		table.String("event")
		table.Timestamps()
	})
}
