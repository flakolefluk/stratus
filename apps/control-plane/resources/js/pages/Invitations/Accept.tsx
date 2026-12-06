export default function InvitationAccept({
    token,
    email,
    organization,
    csrf_token,
}: {
    token: string;
    email: string;
    organization: { name: string; slug: string };
    csrf_token: string;
}) {
    return (
        <main className="mx-auto max-w-md p-8">
            <h1 className="text-2xl font-semibold">Join {organization.name}</h1>
            <p className="mt-2 text-sm text-neutral-600">
                You were invited as <span className="font-medium">{email}</span>. Choose a name
                and password to accept.
            </p>

            <form method="post" action={`/invitations/${token}`} className="mt-6 space-y-4">
                <input type="hidden" name="_token" value={csrf_token} />
                <label className="block text-sm">
                    <span className="block text-neutral-500">Name</span>
                    <input
                        type="text"
                        name="name"
                        placeholder="Your name"
                        className="mt-1 w-full rounded border px-3 py-2"
                    />
                </label>
                <label className="block text-sm">
                    <span className="block text-neutral-500">Password</span>
                    <input
                        type="password"
                        name="password"
                        required
                        minLength={8}
                        className="mt-1 w-full rounded border px-3 py-2"
                    />
                </label>
                <button
                    type="submit"
                    className="w-full rounded-lg bg-neutral-900 px-3 py-2 text-sm font-medium text-white"
                >
                    Accept invitation
                </button>
            </form>
        </main>
    );
}
