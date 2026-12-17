<?php

use App\Jobs\RecordFixtureEvent;
use Illuminate\Foundation\Inspiring;
use Illuminate\Support\Facades\Artisan;
use Illuminate\Support\Facades\DB;
use Illuminate\Support\Facades\Log;
use Illuminate\Support\Facades\Schedule;

Artisan::command('inspire', function () {
    $this->comment(Inspiring::quote());
})->purpose('Display an inspiring quote');

Artisan::command('fixture:event {name=scheduler}', function (string $name) {
    DB::table('fixture_events')->insert([
        'event' => $name,
        'release' => env('FIXTURE_RELEASE', 'unset'),
        'created_at' => now(),
    ]);
    Log::info('fixture event recorded', ['event' => $name, 'release' => env('FIXTURE_RELEASE', 'unset')]);
    $this->info("fixture event recorded: {$name}");
})->purpose('Record a fixture event for scheduler verification');

Artisan::command('fixture:queue {--name=queue-job}', function () {
    $name = (string) $this->option('name');
    RecordFixtureEvent::dispatch($name);
    $this->info("fixture queue job dispatched: {$name}");
})->purpose('Dispatch a fixture queue job');

Schedule::command('fixture:event scheduler')->everyMinute()->withoutOverlapping();
