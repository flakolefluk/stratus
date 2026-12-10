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
        <section className="mt-10">
            <div className="flex items-center justify-between">
                <h2 className="text-xl font-semibold">Activity</h2>
                <div className="flex gap-4">
                    {auditHref ? (
                        <a className="text-sm underline" href={auditHref}>
                            Open in audit log
                        </a>
                    ) : null}
                    {csvHref ? (
                        <a className="text-sm underline" href={csvHref}>
                            Download CSV
                        </a>
                    ) : null}
                </div>
            </div>
            {entries.length === 0 ? (
                <p className="mt-2 text-sm text-neutral-500">No audited changes yet.</p>
            ) : (
                <table className="mt-3 w-full text-left text-sm">
                    <thead className="text-neutral-500">
                        <tr>
                            <th className="py-2">When</th>
                            <th>Actor</th>
                            <th>Action</th>
                            <th>Detail</th>
                        </tr>
                    </thead>
                    <tbody>
                        {entries.map((entry, index) => (
                            <tr key={index} className="border-b align-top">
                                <td className="py-2 text-xs whitespace-nowrap">{entry.created_at}</td>
                                <td className="text-xs whitespace-nowrap">
                                    {entry.actor}
                                    {entry.ip ? (
                                        <span className="block text-neutral-500">{entry.ip}</span>
                                    ) : null}
                                </td>
                                <td className="font-mono text-xs">{entry.action}</td>
                                {showSubject ? (
                                    <td className="text-xs">
                                        {entry.subject_type ? `${entry.subject_type}:` : ''}
                                        {entry.subject_id ?? '-'}
                                    </td>
                                ) : null}
                                <td className="break-all text-xs text-neutral-600">{detail(entry)}</td>
                            </tr>
                        ))}
                    </tbody>
                </table>
            )}
        </section>
    );
}
