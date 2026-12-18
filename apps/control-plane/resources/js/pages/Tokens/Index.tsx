import { Link } from '@inertiajs/react';

import { Icon } from '../../components/icons';
import {
    Alert,
    Badge,
    EmptyState,
    Field,
    Input,
    Page,
    PageHeader,
    Panel,
    PanelHeader,
    Select,
} from '../../components/ui';

type Token = {
    id: number;
    name: string;
    scopes: string;
    actor: string;
    budget_requests: number | null;
    budget_used: number;
    budget_remaining: number | null;
    require_approval: boolean;
    last_used_at: string | null;
    last_used_ip: string | null;
    last_used_client: string | null;
    allowed_clients: string | null;
    allowed_ips: string | null;
    rate_limit_override: number | null;
    requests_24h: number;
    requests_30d: number;
    previous_expires_at: string | null;
    expires_at: string | null;
    days_remaining: number | null;
    days_since_used: number;
    stale: boolean;
    user: string | null;
    organization: string | null;
    application: string | null;
    environment: string | null;
    rate_limit_per_minute: number;
    rate_limit_used: number;
    rate_limit_remaining: number;
    rate_limit_reset_seconds: number;
};

export default function TokensIndex({
    tokens,
    created_token,
    csrf_token,
}: {
    tokens: Token[];
    created_token: string | null;
    csrf_token: string;
}) {
    return (
        <Page>
            <PageHeader
                eyebrow="Access"
                title="API tokens"
                subtitle="Tokens are shown once when created or rotated. Use them as a Bearer token for the API, CLI, and MCP."
                actions={
                    <>
                        <Link href="/tokens/export" className="ui-btn ui-btn-secondary">
                            <Icon name="download" />
                            Export CSV
                        </Link>
                        <a href="#create-token" className="ui-btn ui-btn-primary">
                            <Icon name="plus" />
                            Create token
                        </a>
                    </>
                }
            />

            {created_token && (
                <Alert tone="warning" className="mb-5" title="Copy this token now — it will not be shown again">
                    <pre className="mt-2 whitespace-pre-wrap break-all bg-black/30">{created_token}</pre>
                </Alert>
            )}

            <section aria-labelledby="tokens-list-heading" className="mb-10">
                <div className="mb-3 flex items-end justify-between gap-4">
                    <div>
                        <h2 id="tokens-list-heading" className="ui-section-title">
                            Active tokens
                        </h2>
                        <p className="ui-section-desc">
                            {tokens.length === 0
                                ? 'No tokens yet.'
                                : `${tokens.length} token${tokens.length === 1 ? '' : 's'} on this control plane. Rotate or revoke suspected credentials immediately.`}
                        </p>
                    </div>
                </div>

                {tokens.length === 0 ? (
                    <EmptyState
                        title="No API tokens yet"
                        description="Create a scoped token for a human operator or an agent. Agent tokens can be capped by budget, expiry, client pin, and approval requirement."
                        action={
                            <a href="#create-token" className="ui-btn ui-btn-primary ui-btn-sm">
                                <Icon name="plus" />
                                Create token
                            </a>
                        }
                    />
                ) : (
                    <div className="ui-list">
                        {tokens.map((token) => {
                            const budgetPct =
                                token.budget_requests && token.budget_requests > 0
                                    ? Math.min(100, Math.round((token.budget_used / token.budget_requests) * 100))
                                    : null;
                            return (
                                <div key={token.id} className="ui-list-row ui-list-row-start">
                                    <div className="flex min-w-0 flex-1 items-start gap-3">
                                        <span className="app-brand-mark !h-8 !w-8 !rounded-full">
                                            <Icon name="tokens" className="h-4 w-4" />
                                        </span>
                                        <div className="min-w-0 flex-1">
                                            <div className="flex flex-wrap items-center gap-2">
                                                <p className="text-[13px] font-[560] text-[var(--ink)]">{token.name}</p>
                                                <Badge tone={token.actor === 'agent' ? 'accent' : 'neutral'}>
                                                    {token.actor === 'agent' ? 'agent' : 'human'}
                                                </Badge>
                                                <Badge mono>{token.scopes}</Badge>
                                                {token.require_approval && (
                                                    <Badge tone="warning">approvals required</Badge>
                                                )}
                                                {token.stale && (
                                                    <Badge tone="warning">unused {token.days_since_used}d</Badge>
                                                )}
                                                {token.days_remaining !== null && (
                                                    <Badge tone={token.days_remaining <= 7 ? 'warning' : 'neutral'}>
                                                        {token.days_remaining < 0
                                                            ? 'expired'
                                                            : token.days_remaining === 0
                                                              ? 'expires today'
                                                              : `${token.days_remaining}d left`}
                                                    </Badge>
                                                )}
                                            </div>

                                            <div className="mt-1.5 flex flex-wrap gap-x-3 gap-y-1 text-[11.5px] text-[var(--ink-muted)]">
                                                {token.user && <span>user {token.user}</span>}
                                                {token.organization && <span>org {token.organization}</span>}
                                                {token.application && <span>app {token.application}</span>}
                                                {token.environment && <span>env {token.environment}</span>}
                                                {token.last_used_ip && <span>from {token.last_used_ip}</span>}
                                                {token.last_used_client && <span>via {token.last_used_client}</span>}
                                                {token.allowed_clients && <span>only {token.allowed_clients}</span>}
                                                {token.allowed_ips && <span>IPs {token.allowed_ips}</span>}
                                                {token.rate_limit_override && (
                                                    <span>limit {token.rate_limit_override}/min</span>
                                                )}
                                                {token.previous_expires_at && (
                                                    <span>old token until {token.previous_expires_at}</span>
                                                )}
                                            </div>

                                            <div className="mt-2 flex flex-wrap items-center gap-x-4 gap-y-1 text-[11px] text-[var(--ink-muted)]">
                                                <span>
                                                    <strong className="font-medium text-[var(--ink-soft)]">
                                                        {token.requests_24h.toLocaleString()}
                                                    </strong>{' '}
                                                    req/24h
                                                </span>
                                                <span>
                                                    <strong className="font-medium text-[var(--ink-soft)]">
                                                        {token.requests_30d.toLocaleString()}
                                                    </strong>{' '}
                                                    req/30d
                                                </span>
                                                <span>
                                                    rate {token.rate_limit_used}/{token.rate_limit_per_minute} per min
                                                    {token.rate_limit_reset_seconds > 0
                                                        ? ` · resets in ${token.rate_limit_reset_seconds}s`
                                                        : ''}
                                                </span>
                                                {token.budget_requests !== null ? (
                                                    <span className="inline-flex items-center gap-2">
                                                        <span>
                                                            budget {token.budget_used}/{token.budget_requests}
                                                        </span>
                                                        <span
                                                            aria-hidden="true"
                                                            className="inline-block h-1 w-16 overflow-hidden rounded-full bg-white/10"
                                                        >
                                                            <span
                                                                className="block h-full rounded-full bg-[var(--accent)]"
                                                                style={{ width: `${budgetPct ?? 0}%` }}
                                                            />
                                                        </span>
                                                    </span>
                                                ) : (
                                                    <span>budget unlimited</span>
                                                )}
                                                <span>last used {token.last_used_at ?? 'never'}</span>
                                                {token.expires_at && <span>expires {token.expires_at}</span>}
                                            </div>
                                        </div>
                                    </div>

                                    <div className="flex flex-none items-center gap-2">
                                        <form method="post" action={`/tokens/${token.id}/rotate`}>
                                            <input type="hidden" name="_token" value={csrf_token} />
                                            <button type="submit" className="ui-btn ui-btn-secondary ui-btn-sm">
                                                Rotate
                                            </button>
                                        </form>
                                        <form method="post" action={`/tokens/${token.id}/delete`}>
                                            <input type="hidden" name="_token" value={csrf_token} />
                                            <button type="submit" className="ui-btn ui-btn-danger ui-btn-sm">
                                                Revoke
                                            </button>
                                        </form>
                                    </div>
                                </div>
                            );
                        })}
                    </div>
                )}
            </section>

            <section id="create-token" aria-labelledby="create-token-heading">
                <Panel>
                    <PanelHeader
                        title="Create token"
                        description="Scoped credentials for operators, CI, coding agents, and fleet orchestrators."
                    />
                    <form method="post" action="/tokens">
                        <input type="hidden" name="_token" value={csrf_token} />
                        <div className="ui-panel-body">
                            <div className="ui-form-grid">
                                <Field label="Name" hint="Required">
                                    <Input name="name" required placeholder="agent-deploy-ci" autoComplete="off" />
                                </Field>
                                <Field label="Actor" hint="agent must confirm or get approval for destructive actions">
                                    <Select name="actor" defaultValue="human">
                                        <option value="human">Human</option>
                                        <option value="agent">Agent</option>
                                    </Select>
                                </Field>
                                <Field label="Request budget" hint="Optional lifetime cap">
                                    <Input
                                        type="number"
                                        name="budget_requests"
                                        min={1}
                                        placeholder="unlimited"
                                    />
                                </Field>
                                <Field label="Expires in days" hint="0 or blank = no expiry">
                                    <Input
                                        type="number"
                                        name="expires_in_days"
                                        min={0}
                                        max={3650}
                                        placeholder="e.g. 30"
                                    />
                                </Field>
                                <Field label="User" hint="Optional; email or id">
                                    <Input name="user" placeholder="ops@example.com" />
                                </Field>
                                <Field label="Organization" hint="Optional binding">
                                    <Input name="organization" placeholder="local" />
                                </Field>
                                <Field label="Application" hint="Optional binding">
                                    <Input name="application" placeholder="siren" />
                                </Field>
                                <Field label="Environment" hint="Optional binding">
                                    <Input name="environment" placeholder="staging" />
                                </Field>
                            </div>

                            <div className="mt-5 grid gap-4 border-t border-white/8 pt-5 sm:grid-cols-2">
                                <div>
                                    <p className="ui-legend">Scopes</p>
                                    <div className="flex flex-wrap items-center gap-4">
                                        <label className="ui-checkbox-row">
                                            <input
                                                type="checkbox"
                                                name="scopes[]"
                                                value="read"
                                                defaultChecked
                                            />
                                            <span>
                                                read
                                                <span className="block text-[11px] text-[var(--ink-muted)]">
                                                    Inspect apps, logs, usage, audit
                                                </span>
                                            </span>
                                        </label>
                                        <label className="ui-checkbox-row">
                                            <input
                                                type="checkbox"
                                                name="scopes[]"
                                                value="write"
                                                defaultChecked
                                            />
                                            <span>
                                                write
                                                <span className="block text-[11px] text-[var(--ink-muted)]">
                                                    Deploy and manage resources
                                                </span>
                                            </span>
                                        </label>
                                    </div>
                                </div>
                                <div>
                                    <p className="ui-legend">Approval gate</p>
                                    <label className="ui-switch">
                                        <input type="checkbox" name="require_approval" value="true" />
                                        <span className="ui-switch-track" aria-hidden="true" />
                                        <span>Require approval for destructive actions</span>
                                    </label>
                                    <p className="ui-help mt-2">
                                        Destructive requests return 202 until a human approves the bound digest.
                                    </p>
                                </div>
                            </div>
                        </div>
                        <div className="ui-panel-footer">
                            <span className="ui-help">
                                The secret is shown once after creation. Store it in your secret manager.
                            </span>
                            <button type="submit" className="ui-btn ui-btn-primary">
                                <Icon name="plus" />
                                Create token
                            </button>
                        </div>
                    </form>
                </Panel>
            </section>
        </Page>
    );
}
