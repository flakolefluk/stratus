<?php

use App\Jobs\FailFixtureEvent;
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

Artisan::command('fixture:queue {--name=queue-job} {--count=1} {--sleep=0}', function () {
    $name = (string) $this->option('name');
    $count = max(1, (int) $this->option('count'));
    $sleep = max(0, (int) $this->option('sleep'));
    for ($i = 0; $i < $count; $i++) {
        RecordFixtureEvent::dispatch($count > 1 ? "{$name}-".($i + 1) : $name, $sleep);
    }
    $this->info("fixture queue job dispatched: {$name} count={$count} sleep={$sleep}");
})->purpose('Dispatch fixture queue jobs');

Artisan::command('fixture:fail {--name=fixture-fail}', function () {
    $name = (string) $this->option('name');
    FailFixtureEvent::dispatch($name);
    $this->info("fixture failing job dispatched: {$name}");
})->purpose('Dispatch a fixture job that fails once');

Schedule::command('fixture:event scheduler')->everyMinute()->withoutOverlapping();
