export default function InvitationInvalid() {
    return (
        <main className="mx-auto max-w-md p-8">
            <h1 className="text-2xl font-semibold">Invitation unavailable</h1>
            <p className="mt-2 text-sm text-neutral-600">
                This invitation is invalid, expired, or has already been accepted. Ask an
                organization admin for a new link.
            </p>
            <a className="mt-6 inline-block text-sm underline" href="/">
                Go to Stratus
            </a>
        </main>
    );
}
