<?php

namespace App\Jobs;

use Illuminate\Contracts\Queue\ShouldQueue;
use Illuminate\Foundation\Queue\Queueable;
use Illuminate\Support\Facades\DB;
use Illuminate\Support\Facades\Log;

class RecordFixtureEvent implements ShouldQueue
{
    use Queueable;

    public function __construct(public string $event = 'queue-job', public int $sleepSeconds = 0)
    {
    }

    public function handle(): void
    {
        if ($this->sleepSeconds > 0) {
            sleep($this->sleepSeconds);
        }

        DB::table('fixture_events')->insert([
            'event' => $this->event,
            'release' => env('FIXTURE_RELEASE', 'unset'),
            'created_at' => now(),
        ]);
        Log::info('fixture queue job processed', [
            'event' => $this->event,
            'release' => env('FIXTURE_RELEASE', 'unset'),
        ]);
    }
}
