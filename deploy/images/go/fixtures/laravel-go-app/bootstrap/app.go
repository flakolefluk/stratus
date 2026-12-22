package bootstrap

import (
	laravel "go.laravel.com"
	"go.laravel.com/db"
	"go.laravel.com/db/postgres"

	"app/commands"
	"app/database/migrations"
	"app/jobs"
	"app/routes"
)

func Options() laravel.Options {
	return laravel.Options{
		Routes: laravel.Routes{
			Web:      routes.Web,
			API:      routes.API,
			Health:   "/up",
			Channels: routes.Channels,
		},
		Drivers:    []db.Driver{postgres.Driver},
		Migrations: migrations.All,
		Commands:   commands.All,
		Jobs:       []any{jobs.RecordFixtureEvent{}, jobs.FailFixtureEvent{}},
		Schedule:   commands.Schedule,
	}
}
