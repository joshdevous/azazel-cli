import { describe, expect, it } from 'vitest';
import type { SessionInfo } from '$lib/protocol';
import { inbox, loadUnread, markOf, nextUnread, saveUnread } from '$lib/attention';

const s = (id: string, state: string, started = '2026-01-01T00:00:00Z'): SessionInfo => ({
	id,
	name: null,
	kind: 'background',
	state,
	cwd: '/p',
	cost_usd: null,
	mode: null,
	started
});

describe('the mark of a session', () => {
	it('is the most urgent thing true of it', () => {
		expect(markOf(s('a', 'interrupted'), { unread: true })).toBe('error');
		expect(markOf(s('a', 'waiting for you'), { agents: 2 })).toBe('waiting');
		expect(markOf(s('a', 'working'), { agents: 2 })).toBe('agents');
		expect(markOf(s('a', 'working'))).toBe('running');
		expect(markOf(s('a', 'idle'), { unread: true })).toBe('unread');
		expect(markOf(s('a', 'idle'))).toBeNull();
	});
	it('reads a failed run and sub-agents at work from the list itself', () => {
		expect(markOf({ ...s('a', 'idle'), error: 'quota exhausted' })).toBe('error');
		expect(markOf({ ...s('a', 'working'), agents: 2 })).toBe('agents');
	});
});

describe('the inbox', () => {
	it('lists what asks something of the reader, failures first, and not a run that is going fine', () => {
		const list = [
			s('run', 'working'),
			s('read', 'idle'),
			s('unread', 'idle', '2026-01-01T00:00:01Z'),
			s('ask', 'waiting for you'),
			s('bad', 'interrupted')
		];
		expect(inbox(list, new Set(['unread'])).map((a) => [a.session.id, a.mark])).toEqual([
			['bad', 'error'],
			['ask', 'waiting'],
			['unread', 'unread']
		]);
	});
});

describe('finished and not read', () => {
	it('marks a session that stopped working while another was on screen', () => {
		const before = new Map([
			['a', 'working'],
			['b', 'working'],
			['c', 'idle']
		]);
		const list = [s('a', 'idle'), s('b', 'idle'), s('c', 'idle'), s('d', 'working')];
		expect([...nextUnread(before, list, new Set(), 'b')]).toEqual(['a']);
	});
	it('keeps a mark until the session is opened, and drops sessions that are gone', () => {
		const list = [s('a', 'idle')];
		expect([...nextUnread(new Map([['a', 'idle']]), list, new Set(['a', 'gone']), null)]).toEqual([
			'a'
		]);
		expect([...nextUnread(new Map([['a', 'idle']]), list, new Set(['a']), 'a')]).toEqual([]);
	});
});

describe('unread kept in the browser', () => {
	it('comes back after a reload, and a broken value gives none', () => {
		const data = new Map<string, string>();
		const store = {
			getItem: (k: string) => data.get(k) ?? null,
			setItem: (k: string, v: string) => void data.set(k, v)
		};
		saveUnread(store, new Set(['a', 'b']));
		expect([...loadUnread(store)]).toEqual(['a', 'b']);
		data.set([...data.keys()][0], '{nope');
		expect(loadUnread(store).size).toBe(0);
	});
});
