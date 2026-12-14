type Application = {
    id: number;
    name: string;
    slug: string;
    region: string;
    runtime: string;
    branch: string;
    repository?: string | null;
};

type Fleet = {
    requests_24h: number;
    agent_requests: number;
    human_requests: number;
    tokens_used: number;
    top_client: string | null;
    spikes: number;
};

export default function Dashboard({
    applications,
    pending_approvals,
    fleet,
}: {
    applications: Application[];
    pending_approvals: number;
    fleet: Fleet;
}) {
    return (
        <main className="mx-auto max-w-4xl p-8">
            <header className="mb-8">
                <p className="text-sm uppercase tracking-wide text-neutral-500">Stratus</p>
                <h1 className="text-3xl font-semibold">Applications</h1>
                <a className="mt-1 inline-block text-sm underline" href="/applications/export">
                    Download applications CSV
                </a>
                <p className="mt-2 text-neutral-600">
                    Laravel Rust environments on your own Kubernetes cluster.
                </p>
                {pending_approvals > 0 && (
                    <p className="mt-3 inline-block rounded border border-amber-300 bg-amber-50 px-3 py-2 text-sm">
                        <a className="font-medium underline" href="/approvals">
                            {pending_approvals} approval{pending_approvals === 1 ? '' : 's'} waiting
                        </a>
                    </p>
                )}
                <form method="get" action="/search" className="mt-4 flex items-center gap-2">
                    <input
                        type="text"
                        name="q"
                        placeholder="Search applications, environments, resources…"
                        className="w-80 rounded border px-3 py-2 text-sm"
                    />
                    <button type="submit" className="rounded-lg border px-3 py-2 text-sm font-medium">
                        Search
                    </button>
                    <span className="text-xs text-neutral-500">or press /</span>
                </form>
                <a className="mt-2 inline-block text-sm underline" href="/organizations">
                    Organizations and quotas
                </a>
                <a className="mt-2 ml-4 inline-block text-sm underline" href="/audit">
                    Audit log
                </a>
                <a className="mt-2 ml-4 inline-block text-sm underline" href="/platform">
                    Platform metrics
                </a>
                <a className="mt-2 ml-4 inline-block text-sm underline" href="/notifications">
                    Notification deliveries
                </a>
                <a className="mt-2 ml-4 inline-block text-sm underline" href="/usage">
                    Usage
                </a>
                <a className="mt-2 ml-4 inline-block text-sm underline" href="/applications/import">
                    Import application
                </a>
                <a className="mt-2 ml-4 inline-block text-sm underline" href="/routes">
                    Routes
                </a>
                <a className="mt-2 ml-4 inline-block text-sm underline" href="/schedules">
                    Scheduled tasks
                </a>
                <a className="mt-2 ml-4 inline-block text-sm underline" href="/users">
                    Users
                </a>
                <a className="mt-2 ml-4 inline-block text-sm underline" href="/tokens">
                    API tokens
                </a>
                <a className="mt-2 ml-4 inline-block text-sm underline" href="/profile">
                    Profile
                </a>
            </header>

            <section className="mb-8 grid gap-3 sm:grid-cols-3">
                <div className="rounded border p-4">
                    <p className="text-xs uppercase tracking-wide text-neutral-500">API requests (24h)</p>
                    <p className="mt-1 text-2xl font-semibold">{fleet.requests_24h.toLocaleString()}</p>
                    <p className="mt-1 text-xs text-neutral-500">
                        {fleet.agent_requests.toLocaleString()} from agents · {fleet.human_requests.toLocaleString()}{' '}
                        from humans
                    </p>
                </div>
                <div className="rounded border p-4">
                    <p className="text-xs uppercase tracking-wide text-neutral-500">Active tokens (24h)</p>
                    <p className="mt-1 text-2xl font-semibold">{fleet.tokens_used}</p>
                    <p className="mt-1 text-xs text-neutral-500">
                        top client: {fleet.top_client ?? 'none yet'}
                    </p>
                </div>
                <div className="rounded border p-4">
                    <p className="text-xs uppercase tracking-wide text-neutral-500">Usage spikes</p>
                    <p className="mt-1 text-2xl font-semibold">{fleet.spikes}</p>
                    <p className="mt-1 text-xs text-neutral-500">
                        <a className="underline" href="/usage">
                            Review usage
                        </a>
                    </p>
                </div>
            </section>

            {applications.length === 0 ? (
                <p className="rounded-lg border border-dashed p-8 text-neutral-500">
                    No applications yet. Create one through the API or the CLI.
                </p>
            ) : (
                <ul className="divide-y rounded-lg border">
                    {applications.map((application) => (
                        <li key={application.id} className="flex items-center justify-between p-4">
                            <div>
                                <p className="font-medium">{application.name}</p>
                                <p className="text-sm text-neutral-500">
                                    {application.slug} · {application.region} · {application.runtime}
                                </p>
                            </div>
                            <a
                                className="text-sm underline"
                                href={`/applications/${application.slug}`}
                            >
                                Open
                            </a>
                        </li>
                    ))}
                </ul>
            )}
        </main>
    );
}
