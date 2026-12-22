package commands

import (
	"context"

	"go.laravel.com/schedule"
)

func Schedule(_ context.Context, s *schedule.Schedule) {
	s.Command("fixture:heartbeat").EveryMinute()
}
