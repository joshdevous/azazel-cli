import { describe, expect, it } from 'vitest';
import { around, byPath, entryHref } from '$lib/search';

describe('search helpers', () => {
	it('groups hits by file in first-seen order', () => {
		const hits = [
			{ path: 'b.rs', line: 3 },
			{ path: 'a.rs', line: 1 },
			{ path: 'b.rs', line: 9 }
		];
		expect(byPath(hits)).toEqual([
			['b.rs', [hits[0], hits[2]]],
			['a.rs', [hits[1]]]
		]);
	});
	it('marks the match by characters, so an emoji before it does not shift it', () => {
		expect(around('😀 find me', 2, 6)).toEqual(['😀 ', 'find', ' me']);
	});
	it('opens a session at a message, and plainly without one', () => {
		expect(entryHref('s 1', 'e/2')).toBe('/s/s%201?entry=e%2F2');
		expect(entryHref('s1')).toBe('/s/s1');
	});
});
