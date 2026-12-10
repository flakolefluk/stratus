type User = {
    id: number;
    name: string;
    email: string;
    has_password: boolean;
    sso: boolean;
    two_factor: boolean;
};

export default function UsersIndex({
    users,
    csrf_token,
}: {
    users: User[];
    csrf_token: string;
}) {
    return (
        <main className="mx-auto max-w-3xl p-8">
            <a className="text-sm underline" href="/">
                Applications
            </a>
            <h1 className="mt-4 text-3xl font-semibold">Users</h1>
            <a className="mt-1 inline-block text-sm underline" href="/users/export">
                Download users CSV
            </a>
            <p className="mt-1 text-sm text-neutral-500">
                Dashboard users can log in with email and password and are added to organizations from the
                organization page.
            </p>

            <ul className="mt-6 divide-y rounded border">
                {users.map((user) => (
                    <li key={user.id} className="grid grid-cols-[1fr_auto] gap-3 px-3 py-3 text-sm">
                        <div>
                            <p className="font-medium">{user.name}</p>
                            <p className="font-mono text-xs text-neutral-500">{user.email}</p>
                            <p className="text-xs text-neutral-500">
                                {user.sso ? 'SSO' : user.has_password ? 'password set' : 'no dashboard password'}
                                {' · '}
                                {user.two_factor ? '2FA on' : '2FA off'}
                            </p>
                        </div>
                        <div className="flex items-start gap-3">
                            <form method="post" action={`/users/${user.id}/password`} className="flex items-end gap-2">
                                <input type="hidden" name="_token" value={csrf_token} />
                                <input
                                    type="password"
                                    name="password"
                                    placeholder="new password"
                                    minLength={8}
                                    className="w-40 rounded border px-2 py-1 text-xs"
                                />
                                <button type="submit" className="text-xs underline">
                                    Set password
                                </button>
                            </form>
                            <form
                                method="post"
                                action={`/users/${user.id}/delete`}
                                onSubmit={(event) => {
                                    if (!window.confirm(`Delete ${user.email}?`)) {
                                        event.preventDefault();
                                    }
                                }}
                            >
                                <input type="hidden" name="_token" value={csrf_token} />
                                <button type="submit" className="text-xs text-red-700 underline">
                                    Delete
                                </button>
                            </form>
                        </div>
                    </li>
                ))}
            </ul>
            {users.length === 0 && (
                <p className="mt-4 rounded border border-dashed p-6 text-sm text-neutral-500">
                    No users yet.
                </p>
            )}

            <section className="mt-10">
                <h2 className="text-xl font-semibold">Create user</h2>
                <form method="post" action="/users" className="mt-3 grid grid-cols-3 items-end gap-3">
                    <input type="hidden" name="_token" value={csrf_token} />
                    <label className="text-sm">
                        <span className="block text-neutral-500">Name</span>
                        <input name="name" required className="mt-1 w-full rounded border px-3 py-2" />
                    </label>
                    <label className="text-sm">
                        <span className="block text-neutral-500">Email</span>
                        <input type="email" name="email" required className="mt-1 w-full rounded border px-3 py-2" />
                    </label>
                    <label className="text-sm">
                        <span className="block text-neutral-500">Password (optional)</span>
                        <input type="password" name="password" minLength={8} className="mt-1 w-full rounded border px-3 py-2" />
                    </label>
                    <button type="submit" className="w-fit rounded-lg border px-3 py-2 text-sm font-medium">
                        Create user
                    </button>
                </form>
            </section>
        </main>
    );
}
