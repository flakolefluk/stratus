package routes

import (
	"net/http"

	"go.laravel.com/config"
	"go.laravel.com/routing"
	"go.laravel.com/web"

	"app/handlers/fixture"
	"app/handlers/welcome"
)

func Web(route *routing.Router, cfg *config.Config) {
	route.Get("/", welcome.Show)
	route.Get("/fixture", fixture.Show)
	route.Get("/fixture/record", fixture.RecordEvent)
	route.Get("/fixture/queue", fixture.DispatchQueue)
	route.Get("/fixture/fail", fixture.DispatchFail)

	route.Fallback(func(*web.Request) *web.Response {
		return web.Abort(http.StatusNotFound)
	})
}
