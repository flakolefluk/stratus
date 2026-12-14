import { useState } from 'react';

type Approval = {
    id: number;
    subject: string;
    summary: string;
    status: string;
    kind: string;
    digest: string;
    expires_at: string;
    expired: boolean;
    requested_by: string;
};

const TABS: [string, string][] = [
    ['pending', 'Pending'],
    ['approved', 'Approved'],
    ['rejected', 'Rejected'],
    ['amended', 'Amended'],
    ['expired', 'Expired'],
    ['', 'All'],
];

export default function ApprovalsIndex({
    approvals,
    counts,
    applications,
    status,
    kind,
    application,
    csrf_token,
}: {
    approvals: Approval[];
    counts: Record<string, number>;
    applications: { slug: string; name: string }[];
    status: string | null;
    kind: string | null;
    application: string | null;
    csrf_token: string;
}) {
    const [selected, setSelected] = useState<number[]>([]);
    const [busy, setBusy] = useState(false);
    const [error, setError] = useState<string | null>(null);

    const open = approvals.filter((approval) => approval.status === 'pending' && !approval.expired);
    const statusParam = status ?? '';
    const kindParam = kind ?? '';
    const kindLink = (nextKind: string) => {
        const next = new URLSearchParams();
        if (statusParam) next.set('status', statusParam);
        if (nextKind) next.set('kind', nextKind);
        if (application) next.set('application', application);
        const query = next.toString();
        return query ? `/approvals?${query}` : '/approvals';
    };

    function toggle(id: number) {
        setSelected((current) =>
            current.includes(id) ? current.filter((value) => value !== id) : [...current, id],
        );
    }

    async function decide(decision: 'approve' | 'reject') {
        if (selected.length === 0 || busy) {
            return;
        }
        setBusy(true);
        setError(null);
        try {
            const response = await fetch('/approvals/bulk', {
                method: 'POST',
                credentials: 'same-origin',
                headers: {
                    'Content-Type': 'application/json',
                    Accept: 'application/json',
                    'X-CSRF-TOKEN': csrf_token,
                },
                body: JSON.stringify({ ids: selected, decision }),
            });
            if (!response.ok) {
                setError(`bulk ${decision} failed (${response.status})`);
                setBusy(false);
                return;
            }
        } catch (failure) {
            setError(String(failure));
            setBusy(false);
            return;
        }
        window.location.reload();
    }

    return (
        <main className="mx-auto max-w-5xl p-8">
            <a className="text-sm underline" href="/">
                Applications
            </a>
            <h1 className="mt-4 text-3xl font-semibold">Approvals</h1>
            <p className="mt-1 text-sm text-neutral-500">
                Decisions are bound to the digest shown here. An approval expires; a different release needs a new
                request.
            </p>

            <nav className="mt-4 flex flex-wrap gap-2 text-sm">
                {TABS.map(([value, label]) => {
                    const active = (status ?? '') === value;
                    const count = counts[value === '' ? 'all' : value] ?? 0;
                    return (
                        <a
                            key={label}
                            href={value ? `/approvals?status=${value}` : '/approvals'}
                            className={`rounded-full border px-3 py-1 ${
                                active ? 'border-neutral-900 bg-neutral-900 text-white' : 'hover:bg-neutral-50'
                            }`}
                        >
                            {label} <span className={active ? 'text-neutral-300' : 'text-neutral-500'}>{count}</span>
                        </a>
                    );
                })}
            </nav>

            {applications.length > 0 && (
                <form method="get" action="/approvals" className="mt-3 flex items-center gap-2 text-xs">
                    {statusParam && <input type="hidden" name="status" value={statusParam} />}
                    {kindParam && <input type="hidden" name="kind" value={kindParam} />}
                    <label className="text-neutral-500">Application</label>
                    <select name="application" defaultValue={application ?? ''} className="rounded border px-2 py-1">
                        <option value="">All applications</option>
                        {applications.map((entry) => (
                            <option key={entry.slug} value={entry.slug}>
                                {entry.name}
                            </option>
                        ))}
                    </select>
                    <button type="submit" className="rounded border px-2 py-1">
                        Filter
                    </button>
                </form>
            )}

            <nav className="mt-2 flex flex-wrap gap-2 text-xs">
                {[
                    ['', 'All kinds'],
                    ['deployment', 'Deployments'],
                    ['action', 'Actions'],
                ].map(([value, label]) => (
                    <a
                        key={label}
                        href={kindLink(value)}
                        className={`rounded border px-2 py-1 ${
                            kindParam === value ? 'border-neutral-900 bg-neutral-900 text-white' : 'hover:bg-neutral-50'
                        }`}
                    >
                        {label}
                    </a>
                ))}
            </nav>

            {approvals.length === 0 && (
                <p className="mt-6 rounded border border-dashed p-6 text-sm text-neutral-500">No approvals yet.</p>
            )}

            {open.length > 0 && (
                <div className="mt-4 flex flex-wrap items-center gap-3 rounded border bg-neutral-50 px-3 py-2 text-sm">
                    <span className="text-neutral-600">
                        {selected.length} of {open.length} pending selected
                    </span>
                    <button
                        type="button"
                        disabled={selected.length === 0 || busy}
                        onClick={() => decide('approve')}
                        className="rounded-lg border border-green-600 px-3 py-1 font-medium text-green-700 disabled:opacity-40"
                    >
                        Approve selected
                    </button>
                    <button
                        type="button"
                        disabled={selected.length === 0 || busy}
                        onClick={() => decide('reject')}
                        className="rounded-lg border border-red-600 px-3 py-1 font-medium text-red-700 disabled:opacity-40"
                    >
                        Reject selected
                    </button>
                    <button
                        type="button"
                        disabled={selected.length === 0 || busy}
                        onClick={() => setSelected([])}
                        className="rounded-lg border px-3 py-1 font-medium disabled:opacity-40"
                    >
                        Clear
                    </button>
                </div>
            )}
            {error && <p className="mt-2 text-sm text-red-700">{error}</p>}

            <ul className="mt-6 divide-y rounded border text-sm">
                {approvals.map((approval) => {
                    const selectable = approval.status === 'pending' && !approval.expired;
                    return (
                        <li key={approval.id} className="flex items-center justify-between gap-3 px-3 py-3">
                            <div className="flex items-start gap-3">
                                {selectable ? (
                                    <input
                                        type="checkbox"
                                        className="mt-1"
                                        aria-label={`select approval ${approval.id}`}
                                        checked={selected.includes(approval.id)}
                                        onChange={() => toggle(approval.id)}
                                    />
                                ) : (
                                    <span className="mt-1 w-4" />
                                )}
                                <div>
                                    <p className="font-medium">
                                        <a className="underline" href={`/approvals/${approval.id}`}>
                                            {approval.subject} · #{approval.id}
                                        </a>
                                    </p>
                                    <p className="text-xs text-neutral-500">
                                        <span className="mr-2 rounded bg-neutral-100 px-1.5 py-0.5 font-mono">
                                            {approval.kind}
                                        </span>
                                        {approval.summary}
                                    </p>
                                    <p className="mt-1 font-mono text-xs text-neutral-500">{approval.digest}</p>
                                </div>
                            </div>
                            <div className="flex items-start gap-2 text-right text-xs">
                                {selectable && (
                                    <div className="flex gap-1">
                                        <form method="post" action={`/approvals/${approval.id}/approve`}>
                                            <input type="hidden" name="_token" value={csrf_token} />
                                            <button
                                                type="submit"
                                                className="rounded border border-green-600 px-2 py-1 font-medium text-green-700"
                                            >
                                                Approve
                                            </button>
                                        </form>
                                        <form method="post" action={`/approvals/${approval.id}/reject`}>
                                            <input type="hidden" name="_token" value={csrf_token} />
                                            <button
                                                type="submit"
                                                className="rounded border border-red-600 px-2 py-1 font-medium text-red-700"
                                            >
                                                Reject
                                            </button>
                                        </form>
                                    </div>
                                )}
                            <div className="text-right text-xs">
                                <p className="font-medium">{approval.expired ? 'expired' : approval.status}</p>
                                <p className="text-neutral-500">by {approval.requested_by}</p>
                                <p className="text-neutral-500">until {approval.expires_at}</p>
                                </div>
                            </div>
                        </li>
                    );
                })}
            </ul>
        </main>
    );
}
