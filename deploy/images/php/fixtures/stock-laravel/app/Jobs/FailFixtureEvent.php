<?php

namespace App\Jobs;

use Illuminate\Contracts\Queue\ShouldQueue;
use Illuminate\Foundation\Queue\Queueable;
use Illuminate\Support\Facades\DB;
use Illuminate\Support\Facades\Log;

class FailFixtureEvent implements ShouldQueue
{
    use Queueable;

    public function __construct(public string $event = 'fixture-fail')
    {
    }

    public function handle(): void
    {
        $failedBefore = DB::table('fixture_events')
            ->where('event', $this->event)
            ->exists();

        if (! $failedBefore) {
            DB::table('fixture_events')->insert([
                'event' => $this->event,
                'release' => env('FIXTURE_RELEASE', 'unset'),
                'created_at' => now(),
            ]);

            throw new \RuntimeException('fixture job failed on first attempt');
        }

        DB::table('fixture_events')->insert([
            'event' => $this->event.'-retried',
            'release' => env('FIXTURE_RELEASE', 'unset'),
            'created_at' => now(),
        ]);
        Log::info('fixture failing job succeeded on retry', [
            'event' => $this->event,
            'release' => env('FIXTURE_RELEASE', 'unset'),
        ]);
    }
}
