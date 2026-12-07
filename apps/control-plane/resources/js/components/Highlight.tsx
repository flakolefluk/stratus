import type { ReactNode } from 'react';

/**
 * Mark every case-insensitive occurrence of `query` inside `text`.
 *
 * Returns plain text when the query is empty, so callers can use it
 * unconditionally. Matching is done on the string, never with HTML, so user
 * input cannot inject markup.
 */
export default function Highlight({ text, query }: { text: string; query?: string | null }) {
    const needle = query?.trim();

    if (!needle) {
        return <>{text}</>;
    }

    const haystack = text.toLowerCase();
    const target = needle.toLowerCase();
    const parts: ReactNode[] = [];
    let cursor = 0;
    let index = haystack.indexOf(target);

    while (index !== -1) {
        if (index > cursor) {
            parts.push(text.slice(cursor, index));
        }
        parts.push(
            <mark key={index} className="rounded bg-yellow-200 px-0.5 text-inherit">
                {text.slice(index, index + target.length)}
            </mark>,
        );
        cursor = index + target.length;
        index = haystack.indexOf(target, cursor);
    }

    if (cursor < text.length) {
        parts.push(text.slice(cursor));
    }

    return <>{parts}</>;
}
