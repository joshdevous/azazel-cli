import { describe, expect, it } from 'vitest';
import type { Item } from '$lib/session/reduce';
import { findHits, step } from '$lib/find';

const user = (id: string, text: string): Item => ({
	kind: 'user',
	id,
	agent: 'lead',
	text,
	via: 'prompt',
	images: 0
});
const reply = (id: string, text: string): Item => ({
	kind: 'assistant',
	id,
	agent: 'lead',
	blocks: [
		{ index: 0, type: 'thinking', text: 'Foo in thought' },
		{ index: 1, type: 'text', text }
	],
	streaming: false
});

describe('find', () => {
	it('finds every match in time order, ignoring case and unseen thinking', () => {
		const items = [user('u1', 'foo and FOO'), reply('a1', 'a foo'), user('u2', 'none')];
		expect(findHits(items, ' foo ')).toEqual([
			{ id: 'u1', at: 0 },
			{ id: 'u1', at: 8 },
			{ id: 'a1', at: 2 }
		]);
		expect(findHits(items, '  ')).toEqual([]);
	});
	it('steps round both ends', () => {
		expect(step(-1, 3, 1)).toBe(0);
		expect(step(-1, 3, -1)).toBe(2);
		expect(step(2, 3, 1)).toBe(0);
		expect(step(0, 3, -1)).toBe(2);
		expect(step(0, 0, 1)).toBe(-1);
	});
});
