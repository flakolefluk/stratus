type Route = {
    host: string;
    application: string;
    environment: string;
    paused: boolean;
    scale_to_zero: boolean;
    ready_replicas: number;
};

export default function RoutesIndex({ routes }: { routes: Route[] }) {
    return (
        <main className="mx-auto max-w-5xl p-8">
            <a className="text-sm underline" href="/">
                Applications
            </a>
            <h1 className="mt-4 text-3xl font-semibold">Gateway routes</h1>
            <p className="mt-1 text-sm text-neutral-500">
                Every host the gateway routes from Environment CRs across your organizations.
            </p>

            {routes.length === 0 ? (
                <p className="mt-6 rounded-lg border border-dashed p-8 text-neutral-500">
                    No routes yet.
                </p>
            ) : (
                <table className="mt-6 w-full text-left text-sm">
                    <thead className="text-neutral-500">
                        <tr>
                            <th className="border-b py-2">Host</th>
                            <th className="border-b py-2">Application</th>
                            <th className="border-b py-2">Environment</th>
                            <th className="border-b py-2">Ready</th>
                            <th className="border-b py-2">State</th>
                        </tr>
                    </thead>
                    <tbody>
                        {routes.map((route) => (
                            <tr key={route.host}>
                                <td className="border-b py-2 font-mono text-xs">{route.host}</td>
                                <td className="border-b py-2">{route.application}</td>
                                <td className="border-b py-2">
                                    <a className="underline" href={`/environments/${route.environment}`}>
                                        {route.environment}
                                    </a>
                                </td>
                                <td className="border-b py-2">{route.ready_replicas}</td>
                                <td className="border-b py-2">
                                    {route.paused
                                        ? 'paused'
                                        : route.scale_to_zero
                                          ? 'scale to zero'
                                          : 'active'}
                                </td>
                            </tr>
                        ))}
                    </tbody>
                </table>
            )}
        </main>
    );
}
