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
        <section className="mt-10">
            <h2 className="text-xl font-semibold">Access</h2>
            <p className="mt-1 text-sm text-neutral-500">
                Optional grants for this resource. A grant lets a user work with it even when the
                application access list would deny them.
            </p>
            {canManage ? (
                <>
                    <ul className="mt-3 divide-y rounded border">
                        {grants.map((grant) => (
                            <li
                                key={grant.id}
                                className="flex items-center justify-between gap-3 px-3 py-2 text-sm"
                            >
                                <span>
                                    {grant.user?.name ?? `user ${grant.user_id}`}
                                    <span className="ml-2 font-mono text-xs text-neutral-500">
                                        {grant.user?.email}
                                    </span>
                                    <span className="ml-2 text-neutral-500">{grant.role}</span>
                                </span>
                                <form method="post" action={`${base}/${grant.id}/delete`}>
                                    <input type="hidden" name="_token" value={csrfToken} />
                                    <button type="submit" className="text-red-700 underline">
                                        Remove
                                    </button>
                                </form>
                            </li>
                        ))}
                    </ul>
                    {grants.length === 0 && (
                        <p className="mt-2 text-sm text-neutral-500">No resource grants.</p>
                    )}
                    <form method="post" action={base} className="mt-3 flex items-end gap-3">
                        <input type="hidden" name="_token" value={csrfToken} />
                        <label className="text-sm">
                            <span className="block text-neutral-500">User (email or id)</span>
                            <input
                                type="text"
                                name="user"
                                placeholder="bob@example.test"
                                className="mt-1 rounded border px-3 py-2"
                            />
                        </label>
                        <label className="text-sm">
                            <span className="block text-neutral-500">Role</span>
                            <select name="role" className="mt-1 rounded border px-3 py-2">
                                <option value="viewer">viewer</option>
                                <option value="developer">developer</option>
                                <option value="admin">admin</option>
                            </select>
                        </label>
                        <button type="submit" className="rounded-lg border px-3 py-2 text-sm font-medium">
                            Save grant
                        </button>
                    </form>
                </>
            ) : (
                <p className="mt-2 text-sm text-neutral-500">
                    Only application or resource admins can change grants.
                </p>
            )}
        </section>
    );
}
