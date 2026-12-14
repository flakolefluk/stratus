type Approval = {
    id: number;
    kind: string;
    deployment_id: number | null;
    subject: string;
    digest: string;
    summary: string;
    status: string;
    requested_by: string;
    note: string | null;
    expires_at: string;
    decided_at: string | null;
    decided_by: string | null;
    decision_note: string | null;
};

type Deployment = {
    id: number;
    status: string;
    image: string | null;
    commit_sha: string;
};

export default function ApprovalShow({
    approval,
    environment,
    application,
    deployment,
    verified,
    signature,
    action_base,
    expired,
    csrf_token,
}: {
    approval: Approval;
    environment: string | null;
    application: string | null;
    deployment: Deployment | null;
    verified: boolean;
    signature: string;
    action_base: string;
    expired: boolean;
    csrf_token?: string;
}) {
    const pending = approval.status === 'pending' && !expired;

    return (
        <main className="mx-auto max-w-3xl p-8">
            <a className="text-sm underline" href="/approvals">
                Approvals
            </a>
            <h1 className="mt-4 text-3xl font-semibold">Approval #{approval.id}</h1>
            <p className="mt-1 text-sm text-neutral-500">
                {application ? `${application}/` : ''}
                {environment ?? approval.subject} · requested by {approval.requested_by}
            </p>
            {verified && (
                <p className="mt-2 inline-block rounded border border-emerald-300 bg-emerald-50 px-2 py-1 text-xs">
                    Signed link verified
                </p>
            )}

            <dl className="mt-6 grid grid-cols-2 gap-3 rounded border p-4 text-sm">
                <dt className="text-neutral-500">Status</dt>
                <dd className="font-medium">
                    {expired && approval.status === 'pending' ? 'expired' : approval.status}
                </dd>
                <dt className="text-neutral-500">Artifact</dt>
                <dd>{approval.summary}</dd>
                <dt className="text-neutral-500">Digest</dt>
                <dd className="break-all font-mono text-xs">{approval.digest}</dd>
                <dt className="text-neutral-500">Deployment</dt>
                <dd>{deployment ? `#${deployment.id} (${deployment.status})` : '—'}</dd>
                <dt className="text-neutral-500">Expires</dt>
                <dd>{approval.expires_at}</dd>
                {approval.note && (
                    <>
                        <dt className="text-neutral-500">Note</dt>
                        <dd>{approval.note}</dd>
                    </>
                )}
                {approval.decided_at && (
                    <>
                        <dt className="text-neutral-500">Decided</dt>
                        <dd>
                            {approval.decided_at} by {approval.decided_by}
                        </dd>
                    </>
                )}
                {approval.decision_note && (
                    <>
                        <dt className="text-neutral-500">Decision note</dt>
                        <dd>{approval.decision_note}</dd>
                    </>
                )}
            </dl>

            {pending ? (
                <section className="mt-8 space-y-6">
                    <div className="flex gap-3">
                        <form method="post" action={`${action_base}/approve`}>
                            <input type="hidden" name="_token" value={csrf_token ?? ''} />
                            <input type="hidden" name="signature" value={signature} />
                            <button className="rounded-lg border border-emerald-300 bg-emerald-50 px-3 py-2 text-sm font-medium">
                                Approve
                            </button>
                        </form>
                        <form method="post" action={`${action_base}/reject`}>
                            <input type="hidden" name="_token" value={csrf_token ?? ''} />
                            <input type="hidden" name="signature" value={signature} />
                            <button className="rounded-lg border px-3 py-2 text-sm font-medium">Reject</button>
                        </form>
                    </div>

                    <form method="post" action={`${action_base}/amend`} className="rounded border p-4">
                        <input type="hidden" name="_token" value={csrf_token ?? ''} />
                        <input type="hidden" name="signature" value={signature} />
                        <label className="block text-sm">
                            <span className="block text-neutral-500">Request changes</span>
                            <textarea
                                name="note"
                                required
                                rows={3}
                                className="mt-1 w-full rounded border px-3 py-2"
                                placeholder="What should change before this ships?"
                            />
                        </label>
                        <button className="mt-2 rounded-lg border px-3 py-2 text-sm font-medium">Amend</button>
                    </form>

                    <form method="post" action={`${action_base}/ask`} className="rounded border p-4">
                        <input type="hidden" name="_token" value={csrf_token ?? ''} />
                        <input type="hidden" name="signature" value={signature} />
                        <label className="block text-sm">
                            <span className="block text-neutral-500">Ask a question (keeps the approval pending)</span>
                            <textarea name="note" required rows={2} className="mt-1 w-full rounded border px-3 py-2" />
                        </label>
                        <button className="mt-2 rounded-lg border px-3 py-2 text-sm font-medium">Ask</button>
                    </form>
                </section>
            ) : (
                <p className="mt-8 text-sm text-neutral-500">
                    This approval is {expired && approval.status === 'pending' ? 'expired' : approval.status}.
                </p>
            )}
        </main>
    );
}
