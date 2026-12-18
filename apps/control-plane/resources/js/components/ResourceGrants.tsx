import { Field, Input, Panel, PanelHeader, Select } from './ui';

type Grant = {
    id: number;
    user_id: number;
    role: string;
    user: { name: string; email: string } | null;
};

export default function ResourceGrants({
    kind,
    name,
    grants,
    canManage,
    csrfToken,
}: {
    kind: 'database' | 'cache' | 'queue';
    name: string;
    grants: Grant[];
    canManage: boolean;
    csrfToken: string;
}) {
    const base = `/resources/${kind}/${name}/grants`;

    return (
        <section className="mt-6" aria-labelledby="resource-grants-heading">
            <Panel>
                <PanelHeader
                    title={<span id="resource-grants-heading">Access</span>}
                    description="Optional grants for this resource. A grant lets a user work with it even when the application access list would deny them."
                />
                <div className="ui-panel-body">
                    {canManage ? (
                        <>
                            {grants.length === 0 ? (
                                <p className="text-xs text-[var(--ink-muted)]">No resource grants.</p>
                            ) : (
                                <div className="ui-list mb-4">
                                    {grants.map((grant) => (
                                        <div key={grant.id} className="ui-list-row">
                                            <div className="flex min-w-0 items-center gap-3">
                                                <span className="app-brand-mark !h-8 !w-8 !rounded-full !text-[11px]">
                                                    {(grant.user?.name ?? `U${grant.user_id}`)
                                                        .slice(0, 2)
                                                        .toUpperCase()}
                                                </span>
                                                <div className="min-w-0">
                                                    <p className="text-[13px] font-[530] text-[var(--ink)]">
                                                        {grant.user?.name ?? `user ${grant.user_id}`}
                                                    </p>
                                                    <p className="ui-mono text-[var(--ink-muted)]">
                                                        {grant.user?.email ?? '—'}
                                                    </p>
                                                </div>
                                                <span className="ui-badge">{grant.role}</span>
                                            </div>
                                            <form method="post" action={`${base}/${grant.id}/delete`}>
                                                <input type="hidden" name="_token" value={csrfToken} />
                                                <button type="submit" className="ui-btn ui-btn-danger ui-btn-sm">
                                                    Remove
                                                </button>
                                            </form>
                                        </div>
                                    ))}
                                </div>
                            )}

                            <form
                                method="post"
                                action={base}
                                className="flex flex-wrap items-end gap-3 border-t border-white/8 pt-4"
                            >
                                <input type="hidden" name="_token" value={csrfToken} />
                                <Field label="User" hint="email or id" className="min-w-[220px] flex-1">
                                    <Input type="text" name="user" placeholder="bob@example.test" />
                                </Field>
                                <Field label="Role" className="w-40">
                                    <Select name="role" defaultValue="viewer">
                                        <option value="viewer">viewer</option>
                                        <option value="developer">developer</option>
                                        <option value="admin">admin</option>
                                    </Select>
                                </Field>
                                <button type="submit" className="ui-btn ui-btn-primary">
                                    Save grant
                                </button>
                            </form>
                        </>
                    ) : (
                        <p className="text-xs text-[var(--ink-muted)]">
                            Only application or resource admins can change grants.
                        </p>
                    )}
                </div>
            </Panel>
        </section>
    );
}
