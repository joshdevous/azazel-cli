import { describe, expect, it } from 'vitest';
import type { GitFileStatus } from '$lib/protocol';
import {
	buildTree,
	canCommit,
	canStage,
	canUnstage,
	filesUnder,
	graph,
	morePage,
	rows,
	stagedCount,
	stateOf
} from './git';

const file = (path: string, o: Partial<GitFileStatus> = {}): GitFileStatus => ({
	path,
	index: ' ',
	worktree: 'M',
	conflicted: false,
	staged_added: 0,
	staged_removed: 0,
	added: 1,
	removed: 0,
	...o
});

describe('the changed-files tree', () => {
	it('tells staged, partly staged, unstaged, untracked and conflicted apart', () => {
		expect(stateOf(file('a', { index: 'M', worktree: ' ' }))).toBe('staged');
		expect(stateOf(file('a', { index: 'M', worktree: 'M' }))).toBe('partial');
		expect(stateOf(file('a'))).toBe('unstaged');
		expect(stateOf(file('a', { index: '?', worktree: '?' }))).toBe('untracked');
		expect(stateOf(file('a', { index: 'U', worktree: 'U', conflicted: true }))).toBe('conflicted');
	});
	it('rolls the state and the counts of the files up into their folders', () => {
		const tree = buildTree([
			file('src/a.ts', { index: 'M', worktree: ' ', staged_added: 3, added: 0 }),
			file('src/deep/b.ts', { index: 'U', worktree: 'U', conflicted: true, added: 2, removed: 1 }),
			file('src/c.ts', { index: '?', worktree: '?' }),
			file('top.txt')
		]);
		expect(tree.map((n) => n.name)).toEqual(['src', 'top.txt']);
		const src = tree[0];
		expect(src.state).toBe('conflicted');
		expect([src.files, src.added, src.removed]).toEqual([3, 6, 1]);
		expect(src.children.map((n) => n.name)).toEqual(['deep', 'a.ts', 'c.ts']);
		expect(tree[1].state).toBe('unstaged');
	});
	it('hides what is below a closed folder', () => {
		const tree = buildTree([file('d/a'), file('d/b')]);
		expect(rows(tree, new Set()).length).toBe(3);
		expect(rows(tree, new Set(['d'])).length).toBe(1);
	});
});

describe('paging', () => {
	it('shows 200 rows, then 300 more each time', () => {
		expect(morePage(0)).toBe(200);
		expect(morePage(200)).toBe(500);
		expect(morePage(500)).toBe(800);
	});
});

describe('the commit graph', () => {
	it('keeps a line on its lane through a branch and a merge', () => {
		// m merges b into a; both go back to root.
		const g = graph([
			{ hash: 'm', parents: ['a', 'b'] },
			{ hash: 'a', parents: ['r'] },
			{ hash: 'b', parents: ['r'] },
			{ hash: 'r', parents: [] }
		]);
		expect(g.lanes).toBe(2);
		expect(g.rows[0]).toMatchObject({ col: 0, outgoing: [0, 1] });
		expect(g.rows[1]).toMatchObject({ col: 0, passing: [1], outgoing: [0] });
		expect(g.rows[2]).toMatchObject({ col: 1, passing: [0], outgoing: [0] });
		expect(g.rows[3]).toMatchObject({ col: 0, incoming: [0], outgoing: [] });
	});
});

describe('what decides the write buttons', () => {
	const f = (path: string, index: string, worktree: string, conflicted = false) =>
		({
			path,
			index,
			worktree,
			conflicted,
			staged_added: 0,
			staged_removed: 0,
			added: 0,
			removed: 0
		}) as GitFileStatus;
	const files = [f('a/x.txt', 'M', ' '), f('a/y.txt', ' ', 'M'), f('b.txt', '?', '?')];
	it('finds the files of a folder and not of a name that only starts the same', () => {
		expect(filesUnder(files, 'a').map((x) => x.path)).toEqual(['a/x.txt', 'a/y.txt']);
		expect(filesUnder(files, 'a/x')).toEqual([]);
	});
	it('offers Stage for unstaged or new files and Unstage for staged ones', () => {
		expect(canStage([files[0]])).toBe(false);
		expect(canStage([files[1]])).toBe(true);
		expect(canStage([files[2]])).toBe(true);
		expect(canUnstage([files[0]])).toBe(true);
		expect(canUnstage([files[2]])).toBe(false);
		expect(stagedCount(files)).toBe(1);
	});
	it('commits with a message and something staged, or amending', () => {
		expect(canCommit('  ', 1, false)).toBe(false);
		expect(canCommit('m', 0, false)).toBe(false);
		expect(canCommit('m', 0, true)).toBe(true);
		expect(canCommit('m', 2, false)).toBe(true);
	});
});
