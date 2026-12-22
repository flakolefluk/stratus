package routes

import (
	"go.laravel.com/routing"
	"go.laravel.com/web"
)

// Channels authorizes private fixture channels. The `demo` room is always
// allowed (no user auth in the fixture); every other room is refused.
func Channels(channel *routing.Channels) {
	channel.PrivateRequest("fixture.{room}", func(r *web.Request) (bool, error) {
		return r.PathValue("room") == "demo", nil
	})
}
