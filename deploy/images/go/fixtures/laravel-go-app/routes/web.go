package routes

import (
	"net/http"

	"go.laravel.com/config"
	"go.laravel.com/routing"
	"go.laravel.com/web"

	"app/handlers/fixture"
)

func Web(route *routing.Router, _ *config.Config) {
	route.Get("/", fixture.Index)
	route.Get("/fixture", fixture.Show)
	route.Get("/fixture/record", fixture.RecordEvent)
	route.Get("/fixture/queue", fixture.DispatchQueue)
	route.Get("/fixture/fail", fixture.DispatchFail)
	route.Get("/fixture/broadcast", fixture.Broadcast)

	route.Fallback(func(*web.Request) *web.Response {
		return web.Abort(http.StatusNotFound)
	})
}
