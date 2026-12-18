import { Link } from '@inertiajs/react';
import { useState } from 'react';

import { Icon } from '../../components/icons';
import {
    Badge,
    EmptyState,
    Page,
    PageHeader,
    Panel,
    StatusBadge,
    cx,
} from '../../components/ui';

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
    const statusLink = (value: string) => {
        const next = new URLSearchParams();
        if (value) next.set('status', value);
        if (kindParam) next.set('kind', kindParam);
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
        <Page>
            <PageHeader
                eyebrow="Governance"
                title="Approvals"
                subtitle="Decisions are bound to the digest shown here. An approval expires; a different release needs a new request."
            />

            <div className="mb-4 flex flex-col gap-3">
                <nav className="ui-tabs" aria-label="Approval status">
                    {TABS.map(([value, label]) => {
                        const active = (status ?? '') === value;
                        const count = counts[value === '' ? 'all' : value] ?? 0;
                        return (
                            <Link
                                key={label}
                                href={statusLink(value)}
                                className="ui-tab"
                                data-active={active ? 'true' : 'false'}
                            >
                                {label}
                                <span className="ui-tab-count">{count}</span>
                            </Link>
                        );
                    })}
                </nav>

                <div className="flex flex-wrap items-center justify-between gap-3">
                    <nav className="ui-tabs" aria-label="Approval kind">
                        {[
                            ['', 'All kinds'],
                            ['deployment', 'Deployments'],
                            ['action', 'Actions'],
                        ].map(([value, label]) => (
                            <Link
                                key={label}
                                href={kindLink(value)}
                                className="ui-tab ui-btn-sm"
                                data-active={kindParam === value ? 'true' : 'false'}
                                style={{ height: 26, fontSize: 11.5 }}
                            >
                                {label}
                            </Link>
                        ))}
                    </nav>

                    {applications.length > 0 && (
                        <form method="get" action="/approvals" className="flex flex-wrap items-center gap-2">
                            {statusParam && <input type="hidden" name="status" value={statusParam} />}
                            {kindParam && <input type="hidden" name="kind" value={kindParam} />}
                            <label className="text-xs text-[var(--ink-muted)]" htmlFor="approval-application">
                                Application
                            </label>
                            <select
                                id="approval-application"
                                name="application"
                                defaultValue={application ?? ''}
                                className="ui-select"
                                style={{ height: 30, minHeight: 30, width: 180, fontSize: 12 }}
                            >
                                <option value="">All applications</option>
                                {applications.map((entry) => (
                                    <option key={entry.slug} value={entry.slug}>
                                        {entry.name}
                                    </option>
                                ))}
                            </select>
                            <button type="submit" className="ui-btn ui-btn-secondary ui-btn-sm">
                                Filter
                            </button>
                        </form>
                    )}
                </div>
            </div>

            {open.length > 0 && (
                <Panel className="mb-4">
                    <div className="ui-panel-footer" style={{ borderTop: 0, background: 'transparent' }}>
                        <span className="text-xs text-[var(--ink-muted)]">
                            <strong className="font-medium text-[var(--ink)]">{selected.length}</strong> of{' '}
                            {open.length} pending selected
                        </span>
                        <div className="ui-actions">
                            <button
                                type="button"
                                disabled={selected.length === 0 || busy}
                                onClick={() => decide('approve')}
                                className="ui-btn ui-btn-success ui-btn-sm"
                            >
                                <Icon name="check" />
                                Approve selected
                            </button>
                            <button
                                type="button"
                                disabled={selected.length === 0 || busy}
                                onClick={() => decide('reject')}
                                className="ui-btn ui-btn-danger ui-btn-sm"
                            >
                                Reject selected
                            </button>
                            <button
                                type="button"
                                disabled={selected.length === 0}
                                onClick={() => setSelected([])}
                                className="ui-btn ui-btn-ghost ui-btn-sm"
                            >
                                Clear
                            </button>
                        </div>
                    </div>
                </Panel>
            )}
            {error && (
                <div className="ui-alert ui-alert-danger mb-4">
                    <span>{error}</span>
                </div>
            )}

            {approvals.length === 0 ? (
                <EmptyState
                    title="No approvals yet"
                    description="When an environment requires approval or an agent action needs a human decision, the request shows up here."
                />
            ) : (
                <div className="ui-list">
                    {approvals.map((approval) => {
                        const selectable = approval.status === 'pending' && !approval.expired;
                        const checked = selected.includes(approval.id);
                        return (
                            <div
                                key={approval.id}
                                className={cx('ui-list-row ui-list-row-start', checked && 'bg-white/[0.025]')}
                            >
                                <div className="flex min-w-0 flex-1 items-start gap-3">
                                    {selectable ? (
                                        <input
                                            type="checkbox"
                                            className="mt-1"
                                            aria-label={`select approval ${approval.id}`}
                                            checked={checked}
                                            onChange={() => toggle(approval.id)}
                                        />
                                    ) : (
                                        <span className="mt-1 block w-[15px] flex-none" />
                                    )}
                                    <div className="min-w-0">
                                        <div className="flex flex-wrap items-center gap-2">
                                            <Link
                                                href={`/approvals/${approval.id}`}
                                                className="ui-link text-[13px] font-[560]"
                                            >
                                                {approval.subject} · #{approval.id}
                                            </Link>
                                            <Badge mono>{approval.kind}</Badge>
                                            <StatusBadge
                                                status={approval.expired ? 'expired' : approval.status}
                                                label={approval.expired ? 'expired' : approval.status}
                                            />
                                        </div>
                                        <p className="mt-1 text-xs text-[var(--ink-soft)]">{approval.summary}</p>
                                        <div className="mt-2 flex flex-wrap items-center gap-x-3 gap-y-1 text-[11px] text-[var(--ink-muted)]">
                                            <span className="ui-mono">{approval.digest}</span>
                                            <span>by {approval.requested_by}</span>
                                            <span>until {approval.expires_at}</span>
                                        </div>
                                    </div>
                                </div>

                                {selectable && (
                                    <div className="flex flex-none flex-wrap items-center justify-end gap-2">
                                        <form method="post" action={`/approvals/${approval.id}/approve`}>
                                            <input type="hidden" name="_token" value={csrf_token} />
                                            <button type="submit" className="ui-btn ui-btn-success ui-btn-sm">
                                                Approve
                                            </button>
                                        </form>
                                        <form method="post" action={`/approvals/${approval.id}/reject`}>
                                            <input type="hidden" name="_token" value={csrf_token} />
                                            <button type="submit" className="ui-btn ui-btn-danger ui-btn-sm">
                                                Reject
                                            </button>
                                        </form>
                                    </div>
                                )}
                            </div>
                        );
                    })}
                </div>
            )}
        </Page>
    );
}
