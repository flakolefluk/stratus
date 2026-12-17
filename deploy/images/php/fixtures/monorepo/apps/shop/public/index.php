<?php
// Minimal Laravel-contract HTTP front controller for the Stratus PHP deploy fixture.
// Endpoints: /up, /env, /log, and / (release marker).

function fixture_load_env_file(string $path): array
{
    if (!is_file($path) || !is_readable($path)) {
        return [];
    }
    $values = [];
    foreach (file($path, FILE_IGNORE_NEW_LINES | FILE_SKIP_EMPTY_LINES) as $line) {
        $line = trim($line);
        if ($line === '' || str_starts_with($line, '#') || !str_contains($line, '=')) {
            continue;
        }
        [$key, $value] = explode('=', $line, 2);
        $key = trim($key);
        if (!preg_match('/^[A-Za-z_][A-Za-z0-9_]*$/', $key)) {
            continue;
        }
        $value = trim($value);
        if (strlen($value) >= 2 && $value[0] === '"' && $value[strlen($value) - 1] === '"') {
            $value = stripcslashes(substr($value, 1, -1));
        } elseif (strlen($value) >= 2 && $value[0] === "'" && $value[strlen($value) - 1] === "'") {
            $value = substr($value, 1, -1);
        }
        $values[$key] = $value;
    }
    return $values;
}

function fixture_env(string $key, ?string $default = null): ?string
{
    $value = getenv($key);
    if ($value === false || $value === '') {
        return $default;
    }
    return $value;
}

function fixture_has(string $key): bool
{
    $value = getenv($key);
    return $value !== false && $value !== '';
}

$root = dirname(__DIR__);
$fileEnv = fixture_load_env_file($root . '/.env');
foreach ($fileEnv as $key => $value) {
    if (getenv($key) === false) {
        putenv($key . '=' . $value);
    }
}

$path = parse_url($_SERVER['REQUEST_URI'] ?? '/', PHP_URL_PATH) ?: '/';

if ($path === '/up') {
    http_response_code(200);
    header('Content-Type: text/plain');
    echo "OK\n";
    exit;
}

if ($path === '/') {
    header('Content-Type: application/json');
    echo json_encode(['service' => 'php-fixture', 'release' => fixture_env('FIXTURE_RELEASE', 'unset')]);
    exit;
}

if ($path === '/log') {
    $file = $root . '/storage/logs/laravel.log';
    if (!is_dir(dirname($file))) {
        mkdir(dirname($file), 0775, true);
    }
    file_put_contents(
        $file,
        '[' . gmdate('c') . '] fixture log line release=' . fixture_env('FIXTURE_RELEASE', 'unset') . "\n",
        FILE_APPEND
    );
    header('Content-Type: application/json');
    echo json_encode(['logged' => true]);
    exit;
}

if ($path === '/env') {
    $dbOk = false;
    $dbRows = 0;
    $dbError = null;
    try {
        if (fixture_env('DB_HOST') && fixture_env('DB_DATABASE')) {
            $dsn = sprintf(
                'pgsql:host=%s;port=%s;dbname=%s',
                fixture_env('DB_HOST'),
                fixture_env('DB_PORT', '5432'),
                fixture_env('DB_DATABASE')
            );
            $pdo = new PDO($dsn, fixture_env('DB_USERNAME', 'postgres'), fixture_env('DB_PASSWORD', ''), [
                PDO::ATTR_ERRMODE => PDO::ERRMODE_EXCEPTION,
            ]);
            $dbOk = true;
            $table = $pdo->query("SELECT to_regclass('public.stratus_fixture_migrations')")->fetchColumn();
            if ($table) {
                $dbRows = (int) $pdo->query('SELECT count(*) FROM stratus_fixture_migrations')->fetchColumn();
            }
        } else {
            $dbError = 'missing DB_HOST/DB_DATABASE';
        }
    } catch (Throwable $error) {
        $dbError = $error->getMessage();
    }

    $redisOk = false;
    $redisError = null;
    try {
        if (fixture_env('REDIS_HOST')) {
            $redis = new Redis();
            $redis->connect(fixture_env('REDIS_HOST'), (int) fixture_env('REDIS_PORT', '6379'), 1.5);
            if (fixture_env('REDIS_PASSWORD')) {
                $redis->auth(fixture_env('REDIS_PASSWORD'));
            }
            $redis->select((int) fixture_env('REDIS_DB', '0'));
            $ping = $redis->ping();
            $redisOk = $ping === true || $ping === '+PONG' || $ping === 'PONG';
            $redis->set('stratus_fixture_' . fixture_env('FIXTURE_RELEASE', 'unset'), 'ok', ['ex' => 60]);
        } else {
            $redisError = 'missing REDIS_HOST';
        }
    } catch (Throwable $error) {
        $redisError = $error->getMessage();
    }

    $configPath = $root . '/bootstrap/cache/config.php';
    $configCached = is_file($configPath);
    $config = $configCached ? @include $configPath : [];
    $envFile = $root . '/.env';
    $envFileKeys = array_keys($fileEnv);
    sort($envFileKeys);

    $reverbKeys = [
        'BROADCAST_CONNECTION',
        'REVERB_APP_ID',
        'REVERB_APP_KEY',
        'REVERB_APP_SECRET',
        'REVERB_HOST',
        'REVERB_PORT',
        'REVERB_SCHEME',
        'VITE_REVERB_APP_KEY',
        'VITE_REVERB_HOST',
        'VITE_REVERB_PORT',
        'VITE_REVERB_SCHEME',
        'PUSHER_APP_ID',
        'PUSHER_APP_KEY',
        'PUSHER_APP_SECRET',
        'PUSHER_HOST',
        'PUSHER_PORT',
        'PUSHER_SCHEME',
    ];
    $reverbAliases = [];
    foreach ($reverbKeys as $key) {
        $reverbAliases[$key] = fixture_has($key);
    }

    $payload = [
        'release' => fixture_env('FIXTURE_RELEASE', 'unset'),
        'app_env' => fixture_env('APP_ENV', 'unset'),
        'app_url' => fixture_env('APP_URL', 'unset'),
        'php_runtime' => fixture_env('PHP_RUNTIME', 'fpm'),
        'octane_workers' => fixture_env('OCTANE_WORKERS', fixture_env('LARAVEL_CLOUD_OCTANE_WORKERS', '')),
        'db_ok' => $dbOk,
        'db_rows' => $dbRows,
        'db_error' => $dbError,
        'redis_ok' => $redisOk,
        'redis_error' => $redisError,
        'db_aliases' => [
            'DB_CONNECTION' => fixture_has('DB_CONNECTION'),
            'DB_HOST' => fixture_has('DB_HOST'),
            'DB_PORT' => fixture_has('DB_PORT'),
            'DB_DATABASE' => fixture_has('DB_DATABASE'),
            'DB_USERNAME' => fixture_has('DB_USERNAME'),
            'DB_PASSWORD' => fixture_has('DB_PASSWORD'),
            'DATABASE_URL' => fixture_has('DATABASE_URL'),
        ],
        'redis_aliases' => [
            'REDIS_HOST' => fixture_has('REDIS_HOST'),
            'REDIS_PORT' => fixture_has('REDIS_PORT'),
            'REDIS_DB' => fixture_has('REDIS_DB'),
            'REDIS_CACHE_DB' => fixture_has('REDIS_CACHE_DB'),
            'REDIS_URL' => fixture_has('REDIS_URL'),
        ],
        'reverb_aliases' => $reverbAliases,
        'reverb_configured' => fixture_env('BROADCAST_CONNECTION') === 'reverb'
            && fixture_has('REVERB_APP_KEY')
            && fixture_has('PUSHER_APP_KEY'),
        'reverb_host' => fixture_env('REVERB_HOST'),
        'reverb_scheme' => fixture_env('REVERB_SCHEME'),
        'pusher_host' => fixture_env('PUSHER_HOST'),
        'config_cached' => $configCached,
        'config_release' => $config['release'] ?? null,
        'config_rendered_at' => $config['rendered_at'] ?? null,
        'env_file_present' => is_file($envFile),
        'env_file_mode' => is_file($envFile) ? sprintf('%o', fileperms($envFile) & 0777) : null,
        'env_file_owner' => is_file($envFile) ? fileowner($envFile) : null,
        'env_file_keys' => $envFileKeys,
        'laravel_log_exists' => is_file($root . '/storage/logs/laravel.log'),
    ];
    header('Content-Type: application/json');
    echo json_encode($payload, JSON_PRETTY_PRINT);
    exit;
}

http_response_code(404);
header('Content-Type: application/json');
echo json_encode(['error' => 'not_found', 'path' => $path]);
