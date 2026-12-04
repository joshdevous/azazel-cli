import { beforeEach, describe, expect, it } from 'vitest';
import type { SessionInfo } from '$lib/protocol';
import { arrange } from '$lib/sidebar';
import { ui } from '$lib/ui.svelte';

const s = (id: string, cwd: string, started: string, state = 'idle'): SessionInfo => ({
	id,
	name: null,
	kind: 'background',
	state,
	cwd,
	cost_usd: null,
	mode: null,
	started
});

describe('the sessions of the sidebar', () => {
	it('stand under their project folder, named by its last part', () => {
		const groups = arrange([
			s('a', '/work/api', '2026-01-01T10:00:00Z'),
			s('b', '/work/web', '2026-01-01T11:00:00Z'),
			s('c', '/work/api', '2026-01-01T09:00:00Z')
		]);
		expect(groups.map((g) => [g.cwd, g.name, g.sessions.map((x) => x.id)])).toEqual([
			['/work/web', 'web', ['b']],
			['/work/api', 'api', ['a', 'c']]
		]);
	});

	it('are newest first in each folder, and the folder of the newest session comes first', () => {
		const groups = arrange([
			s('old', '/p/one', '2026-01-01T08:00:00Z'),
			s('mid', '/p/two', '2026-01-02T08:00:00Z'),
			s('new', '/p/one', '2026-01-03T08:00:00Z'),
			s('newer', '/p/one', '2026-01-03T09:00:00Z')
		]);
		expect(groups.map((g) => g.name)).toEqual(['one', 'two']);
		expect(groups[0].sessions.map((x) => x.id)).toEqual(['newer', 'new', 'old']);
	});

	it('do not move when one needs the reader', () => {
		const list = [
			s('a', '/p', '2026-01-02T00:00:00Z'),
			s('b', '/p', '2026-01-01T00:00:00Z', 'waiting for you')
		];
		expect(arrange(list)[0].sessions.map((x) => x.id)).toEqual(['a', 'b']);
	});

	it('keep folders apart that end in the same name, and name a root folder by its path', () => {
		const groups = arrange([
			s('a', '/one/app', '2026-01-02T00:00:00Z'),
			s('b', '/two/app', '2026-01-01T00:00:00Z'),
			s('c', '/', '2026-01-03T00:00:00Z')
		]);
		expect(groups.map((g) => [g.cwd, g.name])).toEqual([
			['/', '/'],
			['/one/app', 'app'],
			['/two/app', 'app']
		]);
	});

	it('of an empty list are no folders, and the list given is left as it was', () => {
		expect(arrange([])).toEqual([]);
		const list = [s('a', '/p', '2026-01-01T00:00:00Z'), s('b', '/p', '2026-01-02T00:00:00Z')];
		arrange(list);
		expect(list.map((x) => x.id)).toEqual(['a', 'b']);
	});
});

describe('a folded folder', () => {
	beforeEach(() => {
		localStorage.clear();
		ui.folded = {};
	});

	it('is folded on its own: the other folders stay open', () => {
		ui.toggleFolder('/work/api');
		expect(ui.folded['/work/api']).toBe(true);
		expect(ui.folded['/work/web']).toBeFalsy();
		ui.toggleFolder('/work/web');
		ui.toggleFolder('/work/api');
		expect(ui.folded['/work/api']).toBe(false);
		expect(ui.folded['/work/web']).toBe(true);
	});

	it('stays folded on the next visit, by folder', () => {
		ui.toggleFolder('/work/api');
		ui.toggleFolder('C:\\Users\\me\\web');
		// The next visit: a page that starts with every folder open reads what was folded.
		ui.folded = {};
		ui.init();
		expect(ui.folded).toEqual({ '/work/api': true, 'C:\\Users\\me\\web': true });
	});

	it('opens again with every folder open when what was stored cannot be read', () => {
		localStorage.setItem('azazel-folded', '{not json');
		ui.init();
		expect(ui.folded).toEqual({});
	});
});
