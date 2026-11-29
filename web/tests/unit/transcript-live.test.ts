import { cleanup, render } from '@testing-library/svelte';
import { afterEach, beforeAll, describe, expect, it } from 'vitest';
import Transcript from '$lib/components/Transcript.svelte';
import type { Item, ToolItem, UserItem } from '$lib/session/reduce';

// jsdom has no scrolling; the transcript follows its bottom with scrollTo.
beforeAll(() => {
	Element.prototype.scrollTo = () => {};
});
afterEach(cleanup);

const user = (id: string, via: UserItem['via'] = 'prompt', agent = 'lead'): UserItem => ({
	kind: 'user',
	id,
	agent,
	text: id,
	via,
	images: 0
});
const tool = (id: string, status: ToolItem['status']): ToolItem => ({
	kind: 'tool',
	id,
	agent: 'lead',
	callId: id,
	name: 'shell',
	input: {},
	argsText: '',
	status,
	live: '',
	output: '',
	imageCount: 0
});

/** The labels of the rows that sit at the recede tier. */
function receded(items: Item[], busy: boolean) {
	const { container } = render(Transcript, { items, busy });
	return [...container.querySelectorAll('[data-steps]')].map((row) =>
		row.querySelector('button')?.className.includes('text-recede-foreground')
	);
}

describe('which turn is live', () => {
	it('a finished turn recedes and the live one does not', () => {
		const items = [user('u1'), tool('t1', 'done'), user('u2'), tool('t2', 'done')];
		expect(receded(items, true)).toEqual([true, false]);
	});
	it('a steer mid-run does not settle the steps before it', () => {
		const items = [user('u1'), tool('t1', 'done'), user('s1', 'steer'), tool('t2', 'done')];
		expect(receded(items, true)).toEqual([false, false]);
	});
	it('a message to another agent mid-run does not settle them either', () => {
		const items = [
			user('u1'),
			tool('t1', 'done'),
			user('m1', 'prompt', 'scout'),
			tool('t2', 'done')
		];
		expect(receded(items, true)).toEqual([false, false]);
	});
});
