// Find in the transcript: the hits are looked for in the items, not in the page, so rows the
// renderer skipped off screen are found too. Pure, so it can be tested.
import type { Item } from '$lib/session/reduce';

export interface Hit {
	/** The item the text is in. */
	id: string;
	/** Where the match starts in that item's text. */
	at: number;
}

/** What the reader can read of an item. Tool calls are not searched: they are folded away. */
export function textOf(item: Item): string {
	switch (item.kind) {
		case 'user':
		case 'notice':
		case 'command':
			return item.text;
		case 'assistant':
			return item.blocks
				.filter((b) => b.type === 'text')
				.map((b) => b.text)
				.join('\n\n');
		default:
			return '';
	}
}

// Items are replaced, not edited, so their lowered text is kept while the item lives.
const lowerCache = new WeakMap<Item, string>();
function lowered(item: Item): string {
	let t = lowerCache.get(item);
	if (t === undefined) lowerCache.set(item, (t = textOf(item).toLowerCase()));
	return t;
}

/** Every match of `query` (case does not matter) in time order: the order of the items. */
export function findHits(items: Item[], query: string): Hit[] {
	const q = query.trim().toLowerCase();
	if (!q) return [];
	const hits: Hit[] = [];
	for (const item of items) {
		const text = lowered(item);
		for (let at = text.indexOf(q); at !== -1; at = text.indexOf(q, at + q.length))
			hits.push({ id: item.id, at });
	}
	return hits;
}

/** The hit after or before `current`, wrapping round the ends. -1 when there are none. */
export function step(current: number, count: number, dir: 1 | -1): number {
	if (count === 0) return -1;
	if (current < 0) return dir === 1 ? 0 : count - 1;
	return (current + dir + count) % count;
}
