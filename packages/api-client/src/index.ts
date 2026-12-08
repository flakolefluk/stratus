//! Typed client for the Stratus HTTP API.
//!
//! `schema.d.ts` is generated from `packages/api/openapi.yaml`; regenerate it
//! with `npm run generate` instead of editing it.

import type { paths } from './schema';

export type { paths };

export type ClientOptions = {
    baseUrl: string;
    token?: string;
};

type Method = 'get' | 'post' | 'put' | 'patch' | 'delete';
type Path = keyof paths;

/**
 * Create a small fetch-based client. The return value is untyped JSON on
 * purpose: use the exported `paths` types to narrow responses at the call site.
 */
export function createClient({ baseUrl, token }: ClientOptions) {
    const base = baseUrl.replace(/\/$/, '');

    return async function request(method: Method, path: Path, body?: unknown): Promise<unknown> {
        const response = await fetch(`${base}/api${String(path)}`, {
            method,
            headers: {
                'content-type': 'application/json',
                ...(token ? { authorization: `Bearer ${token}` } : {}),
            },
            body: body === undefined ? undefined : JSON.stringify(body),
        });

        if (!response.ok) {
            throw new Error(`HTTP ${response.status}: ${await response.text()}`);
        }

        return response.status === 204 ? null : response.json();
    };
}
