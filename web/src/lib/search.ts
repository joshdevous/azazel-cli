/** Splits `text` around the characters `start..end` (counted in characters, not UTF-16 units). */
export function around(text: string, start: number, end: number): [string, string, string] {
	const c = [...text];
	return [c.slice(0, start).join(''), c.slice(start, end).join(''), c.slice(end).join('')];
}

/** Groups hits by path, keeping the order in which each path and its hits first appear. */
export function byPath<T extends { path: string }>(hits: T[]): [string, T[]][] {
	const by = new Map<string, T[]>();
	for (const h of hits) {
		const list = by.get(h.path);
		if (list) list.push(h);
		else by.set(h.path, [h]);
	}
	return [...by];
}

/** Where a session is opened at a message: the page reads `?entry=` and scrolls to it. */
export function entryHref(host: string, entry?: string): string {
	return `/s/${encodeURIComponent(host)}${entry ? `?entry=${encodeURIComponent(entry)}` : ''}`;
}
