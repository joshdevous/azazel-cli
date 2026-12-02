import { describe, expect, it } from 'vitest';
import {
	ACTIONS,
	allActions,
	comboOf,
	conflict,
	dispatch,
	fuzzy,
	keyOf,
	search,
	type Ctx
} from '$lib/actions';

const key = (k: string, o: Partial<KeyboardEvent> = {}) => ({
	key: k,
	ctrlKey: true,
	metaKey: false,
	shiftKey: false,
	altKey: false,
	...o
});
const ctx = (o: Partial<Ctx> = {}): Ctx => ({
	control: true,
	canStart: true,
	inSession: true,
	busy: false,
	canReadFiles: true,
	canTerminal: true,
	sessions: [
		{ id: 'a', title: 'build', cwd: '/w' },
		{ id: 'b', title: 'docs', cwd: '/w' }
	],
	commands: [{ name: 'review', description: '' }],
	go() {},
	newChat() {},
	settings() {},
	toggleSettings() {},
	toggleSidebar() {},
	togglePalette() {},
	stop() {},
	tab() {},
	quickOpen() {},
	save() {},
	picker() {},
	command() {},
	...o
});

describe('the registry', () => {
	it('has each id once and no default key twice', () => {
		const ids = ACTIONS.map((a) => a.id);
		expect(new Set(ids).size).toBe(ids.length);
		const keys = ACTIONS.map((a) => a.key).filter(Boolean);
		expect(new Set(keys).size).toBe(keys.length);
	});
	it('adds a switch per session and a run per server command', () => {
		const ids = allActions(ctx()).map((a) => a.id);
		expect(ids).toContain('open:a');
		expect(ids).toContain('command:review');
	});
	it('offers a view link no command to run', () => {
		const ids = allActions(ctx({ control: false })).map((a) => a.id);
		expect(ids.some((i) => i.startsWith('command:'))).toBe(false);
	});
});

describe('the dispatcher', () => {
	const run = (e: ReturnType<typeof key>, c = ctx(), o = {}) =>
		dispatch(e, false, ACTIONS, o, c)?.id ?? null;
	it('runs the action a key is bound to', () => {
		expect(run(key('k'))).toBe('palette');
		expect(run(key('o', { shiftKey: true }))).toBe('new-chat');
	});
	it('jumps to the Nth session while there is one', () => {
		expect(run(key('2'))).toBe('session-2');
		expect(run(key('3'))).toBeNull();
	});
	it('skips an action that is not enabled', () => {
		expect(run(key('Escape', { ctrlKey: false }))).toBeNull();
		expect(run(key('Escape', { ctrlKey: false }), ctx({ busy: true }))).toBe('stop');
		expect(run(key('o', { shiftKey: true }), ctx({ control: false }))).toBeNull();
	});
	it('follows a rebound key and drops the old one', () => {
		const o = { 'new-chat': 'mod+j' };
		expect(run(key('j'), ctx(), o)).toBe('new-chat');
		expect(run(key('o', { shiftKey: true }), ctx(), o)).toBeNull();
		expect(keyOf({ id: 'sidebar', key: 'mod+shift+s' }, { sidebar: '' })).toBeUndefined();
	});
});

describe('recording a key', () => {
	it('reads mod, shift and the key', () => {
		expect(comboOf(key('J', { shiftKey: true }), false)).toBe('mod+shift+j');
		expect(comboOf(key('.'), false)).toBe('mod+.');
		expect(comboOf(key('Escape', { ctrlKey: false }), false)).toBeNull();
		expect(comboOf(key('+'), false)).toBeNull();
		expect(comboOf(key(' '), false)).toBeNull();
		expect(comboOf(key('c'), false)).toBeNull();
		expect(comboOf(key('Enter'), false)).toBeNull();
	});
	it('ignores a lone modifier and a bare letter', () => {
		expect(comboOf(key('Control'), false)).toBeNull();
		expect(comboOf(key('j', { ctrlKey: false }), false)).toBeNull();
	});
	it('names the action that already has a combo', () => {
		expect(conflict('x', 'mod+k', ACTIONS, {})?.id).toBe('palette');
		expect(conflict('palette', 'mod+k', ACTIONS, {})).toBeNull();
		expect(conflict('x', 'mod+k', ACTIONS, { palette: 'mod+p' })).toBeNull();
	});
});

describe('fuzzy ranking', () => {
	it('puts a prefix before a word start before the middle before loose letters', () => {
		const s = ['new chat', 'a new chat', 'renew', 'n e w'].map((t) => fuzzy('new', t)!);
		expect(s[0]).toBeGreaterThan(s[1]);
		expect(s[1]).toBeGreaterThan(s[2]);
		expect(s[2]).toBeGreaterThan(s[3]);
	});
	it('needs every word, and the letters in order', () => {
		expect(fuzzy('new xyz', 'new chat')).toBeNull();
		expect(fuzzy('nct', 'new chat')).not.toBeNull();
		expect(fuzzy('tcn', 'new chat')).toBeNull();
	});
	it('searches titles, best first, and finds hidden ones only when asked', () => {
		const all = allActions(ctx());
		expect(search(all, 'settings')[0].title).toMatch(/^Settings/);
		expect(search(all, '').some((a) => a.hidden)).toBe(false);
		expect(search(all, 'go to session').some((a) => a.id === 'session-1')).toBe(true);
	});
});
