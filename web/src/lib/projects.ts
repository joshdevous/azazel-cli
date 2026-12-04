// What the Projects page and the Git panel of `azazel serve` compute from the server's answers:
// the checks a name passes before it is sent (the same rules as the server's, so the page can say
// why at once), the projects grouped by how recently they changed, and which project a session's
// folder lies in.
import type { ProjectRow, RepoRow } from '$lib/api';

/** The names Windows reserves, with or without an extension (`nul.txt`). */
function reserved(name: string): boolean {
	const stem = (name.split('.')[0] ?? '').toLowerCase();
	return /^(con|prn|aux|nul)$/.test(stem) || /^(com|lpt)[1-9]$/.test(stem);
}

/** A name that is safe as one folder everywhere: no leading or trailing `.`, not a reserved name. */
export function plainName(name: string): boolean {
	return name !== '' && !name.startsWith('.') && !name.endsWith('.') && !reserved(name);
}

/** Why a new folder's name would be refused, or null when the server takes it. */
export function folderNameProblem(name: string): string | null {
	if (!name) return 'Give the folder a name.';
	if (name.trim() !== name) return 'A folder name does not start or end with a space.';
	if (new TextEncoder().encode(name).length > 100) return 'That name is too long.';
	if (!/^[A-Za-z0-9 ._-]+$/.test(name))
		return 'Use letters, digits, spaces, `-`, `_` and `.` only.';
	if (name.startsWith('.') || name.endsWith('.'))
		return 'A folder name does not start or end with a dot.';
	if (reserved(name)) return 'Windows reserves that name.';
	return null;
}

/** Whether `full` is `owner/repo` as GitHub names repositories: no address, no path, no `..`. */
export function validRepo(full: string): boolean {
	const parts = full.split('/');
	if (parts.length !== 2) return false;
	const [owner, repo] = parts;
	return (
		/^[A-Za-z0-9-]{1,39}$/.test(owner) &&
		!owner.startsWith('-') &&
		!owner.endsWith('-') &&
		/^[A-Za-z0-9._-]{1,100}$/.test(repo) &&
		plainName(owner) &&
		plainName(repo)
	);
}

/** Why a new branch's name would be refused, or null. Git itself checks the rest. */
export function branchNameProblem(name: string): string | null {
	if (!name.trim()) return 'Give the branch a name.';
	if (/\s/.test(name)) return 'A branch name has no spaces.';
	if (name.startsWith('-')) return 'A branch name does not start with `-`.';
	if (name.length > 200) return 'That name is too long.';
	if (
		name.includes('..') ||
		/[~^:?*[\\]/.test(name) ||
		name.endsWith('/') ||
		name.endsWith('.lock')
	)
		return 'Git does not take that as a branch name.';
	return null;
}

export type Recency = 'Today' | 'This week' | 'This month' | 'Earlier';

/** The projects in groups by when they last changed, newest first; empty groups are left out. */
export function byRecency(
	projects: ProjectRow[],
	now = Date.now()
): { label: Recency; projects: ProjectRow[] }[] {
	const day = 86_400;
	const age = (p: ProjectRow) => now / 1000 - p.modified;
	const label = (p: ProjectRow): Recency =>
		age(p) < day
			? 'Today'
			: age(p) < 7 * day
				? 'This week'
				: age(p) < 30 * day
					? 'This month'
					: 'Earlier';
	const groups = new Map<Recency, ProjectRow[]>();
	for (const p of [...projects].sort(
		(a, b) => b.modified - a.modified || a.name.localeCompare(b.name)
	)) {
		const l = label(p);
		groups.set(l, [...(groups.get(l) ?? []), p]);
	}
	const order: Recency[] = ['Today', 'This week', 'This month', 'Earlier'];
	return order.flatMap((l) => (groups.has(l) ? [{ label: l, projects: groups.get(l)! }] : []));
}

/** The projects whose name holds every word of `query`, in their order. */
export function searchProjects(projects: ProjectRow[], query: string): ProjectRow[] {
	const words = query.toLowerCase().split(/\s+/).filter(Boolean);
	return projects.filter((p) => words.every((w) => p.name.toLowerCase().includes(w)));
}

/** The repositories whose name holds `query` and whose owner is `owner` ('' is every owner). */
export function filterRepos(repos: RepoRow[], query: string, owner: string): RepoRow[] {
	const q = query.trim().toLowerCase();
	return repos.filter(
		(r) =>
			(!owner || r.full_name.split('/')[0] === owner) &&
			(!q || r.full_name.toLowerCase().includes(q))
	);
}

/** The owners among the repositories: the signed-in account first, then the organisations. */
export function owners(repos: RepoRow[], login?: string | null): string[] {
	const all = [...new Set(repos.map((r) => r.full_name.split('/')[0]))].sort((a, b) =>
		a.localeCompare(b)
	);
	return login && all.includes(login) ? [login, ...all.filter((o) => o !== login)] : all;
}

const norm = (path: string) => {
	const p = path.replace(/\\/g, '/').replace(/\/+$/, '');
	// A Windows path is compared without regard to case, as the file system does.
	return /^[A-Za-z]:\//.test(p) ? p.toLowerCase() : p;
};

/** The folder of a project: the workspaces folder `root` and the project's name, with `root`'s separator. */
export function projectPath(root: string, name: string): string {
	const sep = root.includes('\\') && !root.includes('/') ? '\\' : '/';
	return `${root.replace(/[\\/]+$/, '')}${sep}${name.split('/').join(sep)}`;
}

/** The project a session's folder `cwd` lies in (the deepest one), or null. */
export function projectFor(cwd: string, root: string, projects: ProjectRow[]): ProjectRow | null {
	const at = norm(cwd);
	let best: ProjectRow | null = null;
	for (const p of projects) {
		const dir = norm(projectPath(root, p.name));
		if ((at === dir || at.startsWith(dir + '/')) && (!best || p.name.length > best.name.length))
			best = p;
	}
	return best;
}

/** How many sessions work in the project's folder, and how many of them wait for the reader. */
export function sessionsIn(
	dir: string,
	list: { cwd: string; state: string }[]
): { sessions: number; waiting: number } {
	const d = norm(dir);
	const mine = list.filter((s) => {
		const c = norm(s.cwd);
		return c === d || c.startsWith(d + '/');
	});
	return {
		sessions: mine.length,
		waiting: mine.filter((s) => s.state === 'waiting for you').length
	};
}
