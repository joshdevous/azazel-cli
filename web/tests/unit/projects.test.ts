import { describe, expect, it } from 'vitest';
import {
	branchNameProblem,
	byRecency,
	filterRepos,
	folderNameProblem,
	owners,
	plainName,
	projectFor,
	projectPath,
	searchProjects,
	sessionsIn,
	validRepo
} from '$lib/projects';
import type { ProjectRow, RepoRow } from '$lib/api';

describe('folder names, as the server checks them', () => {
	it('takes letters, digits, spaces, dash, underscore and dot', () => {
		for (const ok of ['scratch', 'my app', 'a-b_c.d', 'v1.2'])
			expect(folderNameProblem(ok)).toBeNull();
	});
	it('refuses a leading or trailing dot, and a leading or trailing space', () => {
		for (const bad of ['.hidden', 'name.', ' a', 'a ', '..'])
			expect(folderNameProblem(bad)).not.toBeNull();
	});
	it('refuses the names Windows reserves, with or without an extension', () => {
		for (const bad of ['con', 'NUL', 'aux.txt', 'com1', 'LPT9.log'])
			expect(folderNameProblem(bad)).toMatch(/reserves/);
		expect(folderNameProblem('com0')).toBeNull();
		expect(folderNameProblem('console')).toBeNull();
	});
	it('refuses separators and other characters', () => {
		for (const bad of ['a/b', 'a\\b', '../up', 'a:b', 'ü'])
			expect(folderNameProblem(bad)).not.toBeNull();
	});
	it('refuses an empty or long name', () => {
		expect(folderNameProblem('')).not.toBeNull();
		expect(folderNameProblem('a'.repeat(100))).toBeNull();
		expect(folderNameProblem('a'.repeat(101))).not.toBeNull();
	});
	it('plainName matches the server rule', () => {
		expect(plainName('ok')).toBe(true);
		expect(plainName('')).toBe(false);
		expect(plainName('prn.md')).toBe(false);
	});
});

describe('repository names', () => {
	it('takes owner/repo', () => {
		for (const ok of ['octo/hello', 'a-b/c.d_e', 'O1/x']) expect(validRepo(ok)).toBe(true);
	});
	it('refuses addresses, paths and odd owners, as the server test does', () => {
		for (const bad of [
			'../x',
			'file:///x',
			'https://github.com/a/b',
			'a/b/c',
			'-o/x',
			'o-/x',
			'a/..',
			'a/.x',
			'a',
			'/b',
			'a/',
			'a_b/c',
			'con/x',
			'a/nul',
			`${'o'.repeat(40)}/x`
		])
			expect(validRepo(bad), bad).toBe(false);
	});
});

describe('branch names', () => {
	it('takes a usual name', () => {
		expect(branchNameProblem('feature/login')).toBeNull();
	});
	it('refuses what git or the server would', () => {
		for (const bad of ['', ' ', '-x', 'a b', 'a..b', 'a~1', 'a^', 'a:b', 'x/', 'x.lock', '@{-1}x?'])
			expect(branchNameProblem(bad), bad).not.toBeNull();
	});
});

const row = (name: string, modified: number): ProjectRow => ({
	id: name,
	name,
	git: true,
	modified
});

describe('byRecency', () => {
	const now = Date.UTC(2026, 11, 4) as number;
	const s = now / 1000;
	it('groups newest first and leaves empty groups out', () => {
		const groups = byRecency(
			[row('old', s - 90 * 86400), row('b', s - 60), row('a', s - 60), row('week', s - 3 * 86400)],
			now
		);
		expect(groups.map((g) => g.label)).toEqual(['Today', 'This week', 'Earlier']);
		expect(groups[0].projects.map((p) => p.name)).toEqual(['a', 'b']);
	});
	it('is empty for no projects', () => {
		expect(byRecency([], now)).toEqual([]);
	});
});

describe('searchProjects', () => {
	it('keeps the projects that hold every word', () => {
		const all = [row('octo/hello', 1), row('scratch', 2), row('octo/world', 3)];
		expect(searchProjects(all, 'OCTO wor').map((p) => p.name)).toEqual(['octo/world']);
		expect(searchProjects(all, '  ')).toHaveLength(3);
	});
});

describe('repositories', () => {
	const repos: RepoRow[] = [
		{ full_name: 'acme/api', private: true },
		{ full_name: 'octo/hello', private: false },
		{ full_name: 'octo/world', private: false }
	];
	it('filters by owner and words', () => {
		expect(filterRepos(repos, '', 'octo')).toHaveLength(2);
		expect(filterRepos(repos, 'API', '')).toEqual([repos[0]]);
	});
	it('lists the signed-in account first', () => {
		expect(owners(repos, 'octo')).toEqual(['octo', 'acme']);
		expect(owners(repos)).toEqual(['acme', 'octo']);
	});
});

describe('the project of a folder', () => {
	const all = [row('octo/hello', 1), row('octo', 1), row('scratch', 1)];
	it('joins the workspaces folder and the name with its own separator', () => {
		expect(projectPath('/srv/ws/', 'octo/hello')).toBe('/srv/ws/octo/hello');
		expect(projectPath('C:\\ws', 'octo/hello')).toBe('C:\\ws\\octo\\hello');
	});
	it('finds the deepest project a folder lies in', () => {
		expect(projectFor('/srv/ws/octo/hello/src', '/srv/ws', all)?.name).toBe('octo/hello');
		expect(projectFor('/srv/ws/scratch', '/srv/ws', all)?.name).toBe('scratch');
		expect(projectFor('/srv/ws/scratchy', '/srv/ws', all)).toBeNull();
		expect(projectFor('c:\\WS\\Scratch', 'C:\\ws', all)?.name).toBe('scratch');
	});
	it('counts the sessions in a folder and those that wait', () => {
		const list = [
			{ cwd: '/w/a', state: 'working' },
			{ cwd: '/w/a/sub', state: 'waiting for you' },
			{ cwd: '/w/ab', state: 'idle' }
		];
		expect(sessionsIn('/w/a', list)).toEqual({ sessions: 2, waiting: 1 });
	});
});
