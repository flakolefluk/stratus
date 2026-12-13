type Approval = {
    id: number;
    subject: string;
    summary: string;
    status: string;
    digest: string;
    expires_at: string;
    expired: boolean;
    requested_by: string;
};

export default function ApprovalsIndex({ approvals }: { approvals: Approval[] }) {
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

            {approvals.length === 0 && (
                <p className="mt-6 rounded border border-dashed p-6 text-sm text-neutral-500">No approvals yet.</p>
            )}

            <ul className="mt-6 divide-y rounded border text-sm">
                {approvals.map((approval) => (
                    <li key={approval.id} className="flex items-center justify-between gap-3 px-3 py-3">
                        <div>
                            <p className="font-medium">
                                <a className="underline" href={`/approvals/${approval.id}`}>
                                    {approval.subject} · #{approval.id}
                                </a>
                            </p>
                            <p className="text-xs text-neutral-500">{approval.summary}</p>
                            <p className="mt-1 font-mono text-xs text-neutral-500">{approval.digest}</p>
                        </div>
                        <div className="text-right text-xs">
                            <p className="font-medium">{approval.expired ? 'expired' : approval.status}</p>
                            <p className="text-neutral-500">by {approval.requested_by}</p>
                            <p className="text-neutral-500">until {approval.expires_at}</p>
                        </div>
                    </li>
                ))}
            </ul>
        </main>
    );
}
