package commands

import (
	"context"

	"go.laravel.com/schedule"
)

func Schedule(ctx context.Context, s *schedule.Schedule) {
	s.Command("fixture:heartbeat").EveryMinute()
	s.Command("inspire").Hourly()
}
