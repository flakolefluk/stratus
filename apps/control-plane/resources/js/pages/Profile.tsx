type User = {
    id: number;
    name: string;
    email: string;
};

export default function Profile({ user, csrf_token }: { user: User; csrf_token: string }) {
    return (
        <main className="mx-auto max-w-xl p-8">
            <a className="text-sm underline" href="/">
                Applications
            </a>
            <h1 className="mt-4 text-3xl font-semibold">Profile</h1>
            <p className="mt-1 text-sm text-neutral-500">
                {user.name} · {user.email}
            </p>

            <section className="mt-10">
                <h2 className="text-xl font-semibold">Change password</h2>
                <form
                    method="post"
                    action="/profile/password"
                    className="mt-3 space-y-3"
                >
                    <input type="hidden" name="_token" value={csrf_token} />
                    <label className="block text-sm">
                        <span className="block text-neutral-500">Current password</span>
                        <input
                            type="password"
                            name="current_password"
                            required
                            autoComplete="current-password"
                            className="mt-1 w-full rounded border px-3 py-2"
                        />
                    </label>
                    <label className="block text-sm">
                        <span className="block text-neutral-500">New password</span>
                        <input
                            type="password"
                            name="password"
                            required
                            minLength={8}
                            autoComplete="new-password"
                            className="mt-1 w-full rounded border px-3 py-2"
                        />
                    </label>
                    <label className="block text-sm">
                        <span className="block text-neutral-500">Confirm new password</span>
                        <input
                            type="password"
                            name="password_confirmation"
                            required
                            minLength={8}
                            autoComplete="new-password"
                            className="mt-1 w-full rounded border px-3 py-2"
                        />
                    </label>
                    <button type="submit" className="rounded-lg border px-3 py-2 text-sm font-medium">
                        Update password
                    </button>
                </form>
            </section>
        </main>
    );
}
