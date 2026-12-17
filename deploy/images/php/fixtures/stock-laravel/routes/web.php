<?php

use Illuminate\Support\Facades\DB;
use Illuminate\Support\Facades\Route;
use Illuminate\Support\Facades\Schema;

Route::get('/', function () {
    return view('welcome');
});

Route::get('/fixture', function () {
    $dbOk = false;
    $migrations = 0;
    $events = [];

    try {
        $dbOk = Schema::hasTable('migrations');
        $migrations = DB::table('migrations')->count();
        if (Schema::hasTable('fixture_events')) {
            $events = DB::table('fixture_events')->orderBy('id')->pluck('event')->all();
        }
    } catch (\Throwable $exception) {
        return response()->json([
            'framework' => 'laravel',
            'laravel' => app()->version(),
            'php' => PHP_VERSION,
            'release' => env('FIXTURE_RELEASE', 'unset'),
            'app_env' => app()->environment(),
            'app_debug' => config('app.debug'),
            'config_cached' => app()->configurationIsCached(),
            'db_ok' => false,
            'db_error' => $exception->getMessage(),
            'storage_writable' => is_writable(storage_path('logs')),
        ], 500);
    }

    return response()->json([
        'framework' => 'laravel',
        'laravel' => app()->version(),
        'php' => PHP_VERSION,
        'release' => env('FIXTURE_RELEASE', 'unset'),
        'app_env' => app()->environment(),
        'app_debug' => config('app.debug'),
        'config_cached' => app()->configurationIsCached(),
        'db_ok' => $dbOk,
        'migrations' => $migrations,
        'events' => $events,
        'storage_writable' => is_writable(storage_path('logs')),
    ]);
});
