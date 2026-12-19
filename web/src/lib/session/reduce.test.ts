import { expect, test } from 'vitest';
import type { Member } from '$lib/protocol';
import { emptyModel, liveAgents, reduce } from './reduce';

const m = (id: string, state: string) => ({ id, state }) as Member;

test('liveAgents counts working sub-agents and never the lead', () => {
	const live = liveAgents([
		m('lead', 'running'),
		m('a', 'running'),
		m('b', 'queued'),
		m('c', 'waiting for approval'),
		m('d', 'done'),
		m('e', 'failed')
	]);
	expect(live.map((x) => x.id)).toEqual(['a', 'b', 'c']);
});

test('a notice frame adds an info notice with its text', () => {
	const m = reduce(emptyModel(), {
		type: 'notice',
		agent: 'lead',
		text: 'Context trimmed'
	} as never);
	const last = m.items[m.items.length - 1];
	expect(last).toMatchObject({ kind: 'notice', level: 'info', text: 'Context trimmed' });
});
