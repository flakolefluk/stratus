import { Link } from '@inertiajs/react';

import { Panel } from './ui';

export type AuditEntry = {
    action: string;
    actor: string;
    subject_type?: string;
    subject_id?: string;
    metadata: Record<string, unknown> | null;
    created_at: string;
    ip?: string | null;
    user_agent?: string | null;
};

function detail(entry: AuditEntry): string {
    if (!entry.metadata) {
        return '-';
    }

    const text = JSON.stringify(entry.metadata);
    return text.length > 140 ? `${text.slice(0, 137)}...` : text;
}

export default function AuditTimeline({
    entries,
    csvHref,
    auditHref,
    showSubject = false,
}: {
    entries: AuditEntry[];
    csvHref?: string;
    auditHref?: string;
    showSubject?: boolean;
}) {
    return (
        <section className="mt-6" aria-labelledby="activity-heading">
            <div className="mb-3 flex flex-wrap items-end justify-between gap-3">
                <div>
                    <h2 id="activity-heading" className="ui-section-title">
                        Activity
                    </h2>
                    <p className="ui-section-desc">Audited changes and control-plane events for this resource.</p>
                </div>
                <div className="ui-actions">
                    {auditHref ? (
                        <Link href={auditHref} className="ui-btn ui-btn-secondary ui-btn-sm">
                            Open in audit log
                        </Link>
                    ) : null}
                    {csvHref ? (
                        <a href={csvHref} className="ui-btn ui-btn-secondary ui-btn-sm">
                            Download CSV
                        </a>
                    ) : null}
                </div>
            </div>
            {entries.length === 0 ? (
                <p className="ui-empty py-6 text-xs text-[var(--ink-muted)]">No audited changes yet.</p>
            ) : (
                <Panel className="overflow-hidden">
                    <div className="overflow-x-auto">
                        <table className="ui-table">
                            <thead>
                                <tr>
                                    <th>When</th>
                                    <th>Actor</th>
                                    <th>Action</th>
                                    {showSubject ? <th>Subject</th> : null}
                                    <th>Detail</th>
                                </tr>
                            </thead>
                            <tbody>
                                {entries.map((entry, index) => (
                                    <tr key={index}>
                                        <td className="ui-mono whitespace-nowrap text-[var(--ink-muted)]">
                                            {entry.created_at}
                                        </td>
                                        <td className="whitespace-nowrap">
                                            {entry.actor}
                                            {entry.ip ? (
                                                <span className="block text-[10.5px] text-[var(--ink-faint)]">
                                                    {entry.ip}
                                                </span>
                                            ) : null}
                                        </td>
                                        <td>
                                            <span className="ui-mono text-[var(--ink-soft)]">{entry.action}</span>
                                        </td>
                                        {showSubject ? (
                                            <td className="ui-mono">
                                                {entry.subject_type ? `${entry.subject_type}:` : ''}
                                                {entry.subject_id ?? '-'}
                                            </td>
                                        ) : null}
                                        <td className="ui-mono break-all text-[11px] text-[var(--ink-muted)]">
                                            {detail(entry)}
                                        </td>
                                    </tr>
                                ))}
                            </tbody>
                        </table>
                    </div>
                </Panel>
            )}
        </section>
    );
}
