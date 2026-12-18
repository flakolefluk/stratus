import type { SVGProps } from 'react';

export type IconName =
    | 'overview'
    | 'approvals'
    | 'routes'
    | 'schedules'
    | 'usage'
    | 'audit'
    | 'notifications'
    | 'platform'
    | 'organizations'
    | 'users'
    | 'tokens'
    | 'profile'
    | 'search'
    | 'menu'
    | 'close'
    | 'logout'
    | 'arrow-right'
    | 'arrow-up-right'
    | 'plus'
    | 'download'
    | 'check'
    | 'warning'
    | 'alert'
    | 'refresh'
    | 'terminal'
    | 'branch'
    | 'globe'
    | 'server'
    | 'lock';

const PATHS: Record<IconName, string> = {
    overview: 'M3 3h4.5v4.5H3V3Zm5.5 0H13v4.5H8.5V3ZM3 8.5h4.5V13H3V8.5Zm5.5 0H13V13H8.5V8.5Z',
    approvals: 'M8 1.75 13 4v3.75c0 3.03-2.1 5.35-5 6.5-2.9-1.15-5-3.47-5-6.5V4l5-2.25Zm-1.75 6.2 1.3 1.3 2.65-2.9',
    routes: 'M2.5 8h3m5 0h3M8 2.5v3m0 5v3M4.5 4.5l2 2m3 3 2 2m0-7-2 2m-3 3-2 2',
    schedules: 'M8 4v4l2.5 1.5M13.25 8A5.25 5.25 0 1 1 2.75 8a5.25 5.25 0 0 1 10.5 0Z',
    usage: 'M2.5 13V9.5m4 3.5V6.5m3.5 6.5V3m3.5 10V7.5',
    audit: 'M4 2.5h8a1 1 0 0 1 1 1v9a1 1 0 0 1-1 1H4a1 1 0 0 1-1-1v-9a1 1 0 0 1 1-1Zm1.5 3h5m-5 3h5m-5 3h3',
    notifications: 'M4 10.5V7a4 4 0 0 1 8 0v3.5l1 1.5H3l1-1.5ZM6.5 13a1.5 1.5 0 0 0 3 0',
    platform: 'M1.5 8h2l1.25-3 2 6 1.5-5 1.25 3.5 1 1.5h3.5',
    organizations: 'M3 13.5V2.5h6.5v11M9.5 6H13v7.5M5.25 5h1.5m-1.5 2.5h1.5m-1.5 2.5h1.5',
    users: 'M5.75 8.25a2.25 2.25 0 1 0 0-4.5 2.25 2.25 0 0 0 0 4.5ZM1.75 13c.2-2.2 1.8-3.5 4-3.5s3.8 1.3 4 3.5m1.75-9.25a1.85 1.85 0 0 1 0 3.6m1.25 5.65c-.1-1.5-.75-2.45-1.95-2.95',
    tokens: 'M9.5 2.5a3.5 3.5 0 1 1-2.55 5.9L3 12.5v1.25h1.5v-1.5h1.5v-1.5h1.35l.1-.35a3.5 3.5 0 0 0 2.05 0ZM11.25 5h.01',
    profile: 'M8 8.25a2.5 2.5 0 1 0 0-5 2.5 2.5 0 0 0 0 5ZM3 13.5c.35-2.45 2.15-3.75 5-3.75s4.65 1.3 5 3.75',
    search: 'M7 11.5a4.5 4.5 0 1 0 0-9 4.5 4.5 0 0 0 0 9Zm3.25-1.25L13.5 13.5',
    menu: 'M2.5 4.5h11m-11 3.5h11m-11 3.5h11',
    close: 'm4 4 8 8m0-8-8 8',
    logout: 'M6 2.5H3.5a1 1 0 0 0-1 1v9a1 1 0 0 0 1 1H6m3.5-8.5L12.5 8l-3 3M6.5 8h6',
    'arrow-right': 'M3 8h9.5m-3.5-3.5L12.5 8 9 11.5',
    'arrow-up-right': 'M4.5 11.5 11.5 4.5M6 4.5h5.5V10',
    plus: 'M8 3v10M3 8h10',
    download: 'M8 2.5v7.25M5 7l3 3 3-3M3 12.5h10',
    check: 'm3.5 8.5 3 3 6-7',
    warning: 'M8 2.25 14 13H2L8 2.25Zm0 4v3.25m0 2h.01',
    alert: 'M8 2.5a5.5 5.5 0 1 0 0 11 5.5 5.5 0 0 0 0-11Zm0 2.75v3.25m0 2h.01',
    refresh: 'M13 8a5 5 0 1 1-1.45-3.5M13 2.5v2.75h-2.75',
    terminal: 'M3 3.5h10a1 1 0 0 1 1 1v7a1 1 0 0 1-1 1H3a1 1 0 0 1-1-1v-7a1 1 0 0 1 1-1Zm2 2.75 2 1.75-2 1.75M8.25 10h3',
    branch: 'M4.5 3v5.5a2 2 0 0 0 2 2h5M4.5 3a1.5 1.5 0 1 1 0 3 1.5 1.5 0 0 1 0-3Zm0 7.5a1.5 1.5 0 1 1 0 3 1.5 1.5 0 0 1 0-3Zm7-2a1.5 1.5 0 1 1 0 3 1.5 1.5 0 0 1 0-3Z',
    globe: 'M8 2.25a5.75 5.75 0 1 0 0 11.5 5.75 5.75 0 0 0 0-11.5Zm-5.5 5.75h11M8 2.25c1.4 1.5 2 3.5 2 5.75S9.4 12.25 8 13.75c-1.4-1.5-2-3.5-2-5.75S6.6 3.75 8 2.25Z',
    server: 'M3 2.5h10a1 1 0 0 1 1 1v3a1 1 0 0 1-1 1H3a1 1 0 0 1-1-1v-3a1 1 0 0 1 1-1Zm0 6h10a1 1 0 0 1 1 1v3a1 1 0 0 1-1 1H3a1 1 0 0 1-1-1v-3a1 1 0 0 1 1-1Zm1.25-3.75h.01m-.01 6h.01',
    lock: 'M4 7V5.25a4 4 0 0 1 8 0V7m-9 0h10a1 1 0 0 1 1 1v5a1 1 0 0 1-1 1H3a1 1 0 0 1-1-1V8a1 1 0 0 1 1-1Zm5 2.75v1.5',
};

export function Icon({
    name,
    className,
    ...props
}: { name: IconName } & SVGProps<SVGSVGElement>) {
    return (
        <svg
            viewBox="0 0 16 16"
            fill="none"
            stroke="currentColor"
            strokeWidth={1.5}
            strokeLinecap="round"
            strokeLinejoin="round"
            aria-hidden="true"
            className={className}
            {...props}
        >
            <path d={PATHS[name]} />
        </svg>
    );
}

export function StratusMark({ className }: { className?: string }) {
    return (
        <svg viewBox="0 0 24 24" fill="none" aria-hidden="true" className={className}>
            <path
                d="M4 7.6 12 3l8 4.6-8 4.6-8-4.6Z"
                fill="rgba(201,206,255,.92)"
            />
            <path
                d="m4 12.1 8 4.6 8-4.6"
                stroke="rgba(201,206,255,.62)"
                strokeWidth="1.6"
                strokeLinecap="round"
                strokeLinejoin="round"
            />
            <path
                d="m4 16.2 8 4.6 8-4.6"
                stroke="rgba(61,220,151,.72)"
                strokeWidth="1.6"
                strokeLinecap="round"
                strokeLinejoin="round"
            />
        </svg>
    );
}
