type Token = {
    id: number;
    name: string;
    scopes: string;
    actor: string;
    budget_requests: number | null;
    budget_used: number;
    budget_remaining: number | null;
    require_approval: boolean;
    last_used_at: string | null;
    last_used_ip: string | null;
    last_used_client: string | null;
    allowed_clients: string | null;
    allowed_ips: string | null;
    rate_limit_override: number | null;
    requests_24h: number;
    requests_30d: number;
    previous_expires_at: string | null;
    expires_at: string | null;
    days_remaining: number | null;
    days_since_used: number;
    stale: boolean;
    user: string | null;
    organization: string | null;
    application: string | null;
    environment: string | null;
    rate_limit_per_minute: number;
    rate_limit_used: number;
    rate_limit_remaining: number;
    rate_limit_reset_seconds: number;
};

export default function TokensIndex({
    tokens,
    created_token,
    csrf_token,
}: {
    tokens: Token[];
    created_token: string | null;
    csrf_token: string;
}) {
    return (
        <main className="mx-auto max-w-4xl p-8">
            <a className="text-sm underline" href="/">
                Applications
            </a>
            <h1 className="mt-4 text-3xl font-semibold">API tokens</h1>
            <p className="mt-1 text-sm text-neutral-500">
                Tokens are shown once when created or rotated. Use them as a Bearer token.
            </p>
            <a className="mt-2 inline-block text-sm underline" href="/tokens/export">
                Download token inventory CSV
            </a>

            {created_token && (
                <div className="mt-4 rounded-lg border border-amber-300 bg-amber-50 p-4 text-sm">
                    <p className="font-medium">New token (copy it now):</p>
                    <pre className="mt-2 overflow-auto rounded bg-white p-3 font-mono text-xs">{created_token}</pre>
                </div>
            )}

            <ul className="mt-6 divide-y rounded border text-sm">
                {tokens.map((token) => (
                    <li key={token.id} className="flex items-center justify-between gap-3 px-3 py-3">
                        <div>
                            <p className="font-medium">{token.name}</p>
                            <p className="text-xs text-neutral-500">
                                {token.actor === 'agent' ? 'agent' : 'human'} · scopes{' '}
                                <span className="font-mono">{token.scopes}</span>
                                {token.user ? ` · ${token.user}` : ''}
                                {token.last_used_ip ? ` · from ${token.last_used_ip}` : ''}
                                {token.last_used_client ? ` · via ${token.last_used_client}` : ''}
                                {token.allowed_clients ? ` · only ${token.allowed_clients}` : ''}
                                {token.allowed_ips ? ` · IPs ${token.allowed_ips}` : ''}
                                {token.rate_limit_override ? ` · limit ${token.rate_limit_override}/min` : ''}
                                {` · ${token.requests_24h.toLocaleString()} req/24h · ${token.requests_30d.toLocaleString()} req/30d`}
                                {token.previous_expires_at ? ` · old token until ${token.previous_expires_at}` : ''}
                                {token.organization ? ` · org ${token.organization}` : ''}
                                {token.application ? ` · app ${token.application}` : ''}
                                {token.environment ? ` · env ${token.environment}` : ''}
                                {' · '}
                                {token.budget_requests !== null
                                    ? `budget ${token.budget_used}/${token.budget_requests}`
                                    : 'budget unlimited'}
                                {token.require_approval ? ' · approvals required' : ''}
                                {' · '}
                                rate {token.rate_limit_used}/{token.rate_limit_per_minute} per min
                                {token.rate_limit_reset_seconds > 0
                                    ? ` (resets in ${token.rate_limit_reset_seconds}s)`
                                    : ''}
                                {token.expires_at ? ` · expires ${token.expires_at}` : ''}
                                {token.days_remaining !== null ? (
                                    <span
                                        className={
                                            token.days_remaining <= 7
                                                ? 'ml-2 rounded bg-amber-100 px-1 text-[10px] font-medium uppercase text-amber-800'
                                                : 'ml-2 text-xs text-neutral-500'
                                        }
                                    >
                                        {token.days_remaining < 0
                                            ? 'expired'
                                            : token.days_remaining === 0
                                              ? 'expires today'
                                              : `${token.days_remaining} day(s) left`}
                                    </span>
                                ) : null}
                            </p>
                            <p className="text-xs text-neutral-500">
                                last used {token.last_used_at ?? 'never'}
                                {token.stale ? (
                                    <span className="ml-2 rounded bg-amber-100 px-1 text-[10px] font-medium uppercase text-amber-800">
                                        unused {token.days_since_used} day(s)
                                    </span>
                                ) : null}
                            </p>
                        </div>
                        <div className="flex items-center gap-3">
                            <form method="post" action={`/tokens/${token.id}/rotate`}>
                                <input type="hidden" name="_token" value={csrf_token} />
                                <button type="submit" className="text-xs underline">
                                    Rotate
                                </button>
                            </form>
                            <form method="post" action={`/tokens/${token.id}/delete`}>
                                <input type="hidden" name="_token" value={csrf_token} />
                                <button type="submit" className="text-xs text-red-700 underline">
                                    Revoke
                                </button>
                            </form>
                        </div>
                    </li>
                ))}
            </ul>
            {tokens.length === 0 && (
                <p className="mt-4 rounded border border-dashed p-6 text-sm text-neutral-500">
                    No tokens yet.
                </p>
            )}

            <section className="mt-10">
                <h2 className="text-xl font-semibold">Create token</h2>
                <form method="post" action="/tokens" className="mt-3 grid grid-cols-4 items-end gap-3">
                    <input type="hidden" name="_token" value={csrf_token} />
                    <label className="text-sm">
                        <span className="block text-neutral-500">Name</span>
                        <input name="name" required className="mt-1 w-full rounded border px-3 py-2" />
                    </label>
                    <label className="text-sm">
                        <span className="block text-neutral-500">Actor</span>
                        <select name="actor" className="mt-1 w-full rounded border px-3 py-2">
                            <option value="human">Human</option>
                            <option value="agent">Agent (must confirm destructive actions)</option>
                        </select>
                    </label>
                    <label className="text-sm">
                        <span className="block text-neutral-500">Request budget (optional)</span>
                        <input
                            type="number"
                            name="budget_requests"
                            min={1}
                            placeholder="unlimited"
                            className="mt-1 w-full rounded border px-3 py-2"
                        />
                    </label>
                    <label className="text-sm">
                        <span className="block text-neutral-500">Expires in days</span>
                        <input type="number" name="expires_in_days" min={0} max={3650} className="mt-1 w-full rounded border px-3 py-2" />
                    </label>
                    <label className="text-sm">
                        <span className="block text-neutral-500">User (email or id)</span>
                        <input name="user" className="mt-1 w-full rounded border px-3 py-2" />
                    </label>
                    <label className="text-sm">
                        <span className="block text-neutral-500">Organization (optional)</span>
                        <input
                            name="organization"
                            placeholder="local"
                            className="mt-1 w-full rounded border px-3 py-2"
                        />
                    </label>
                    <label className="text-sm">
                        <span className="block text-neutral-500">Application (optional)</span>
                        <input
                            name="application"
                            placeholder="siren"
                            className="mt-1 w-full rounded border px-3 py-2"
                        />
                    </label>
                    <label className="text-sm">
                        <span className="block text-neutral-500">Environment (optional)</span>
                        <input
                            name="environment"
                            placeholder="staging"
                            className="mt-1 w-full rounded border px-3 py-2"
                        />
                    </label>
                    <label className="flex items-center gap-2 text-sm">
                        <input type="checkbox" name="require_approval" value="true" />
                        require approval for destructive actions
                    </label>
                    <label className="flex items-center gap-2 text-sm">
                        <input type="checkbox" name="scopes[]" value="read" defaultChecked />
                        read
                        <input type="checkbox" name="scopes[]" value="write" defaultChecked />
                        write
                    </label>
                    <button type="submit" className="col-span-4 w-fit rounded-lg border px-3 py-2 text-sm font-medium">
                        Create token
                    </button>
                </form>
            </section>
        </main>
    );
}
