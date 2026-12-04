// How the sidebar arranges sessions, and how its search ranks them. Pure, so it can be tested.
import type { SessionInfo } from '$lib/protocol';
import { basename } from '$lib/format';

export interface ProjectGroup {
	/** The folder, as the session reports it: the key the collapsed state is remembered by. */
	cwd: string;
	name: string;
	sessions: SessionInfo[];
}

const newest = (a: SessionInfo, b: SessionInfo) => Date.parse(b.started) - Date.parse(a.started);

export function titleOf(s: Pick<SessionInfo, 'name' | 'cwd'>): string {
	return s.name?.trim() || basename(s.cwd) || 'Untitled';
}

/** `~` for the home folder, on Unix and Windows. */
export function homePath(p: string): string {
	return p.replace(/^\/(home|Users)\/[^/]+/, '~').replace(/^[A-Za-z]:\\Users\\[^\\]+/, '~');
}

/**
 * Every session under its project folder, newest first; the folder of the newest session comes
 * first. What needs the reader is marked on its row and gathered on the Needs you page, so it does
 * not move the row: a list that reorders itself under the pointer is hard to click.
 */
export function arrange(list: SessionInfo[]): ProjectGroup[] {
	const groups = new Map<string, ProjectGroup>();
	for (const s of [...list].sort(newest)) {
		let g = groups.get(s.cwd);
		if (!g) groups.set(s.cwd, (g = { cwd: s.cwd, name: basename(s.cwd) || s.cwd, sessions: [] }));
		g.sessions.push(s);
	}
	return [...groups.values()];
}

/** How long ago, in the few characters a row can spare: `now`, `5m`, `2h`, `3d`, `6w`. */
export function since(iso: string, now = Date.now()): string {
	const s = Math.max(0, (now - Date.parse(iso)) / 1000);
	if (!Number.isFinite(s) || s < 60) return 'now';
	if (s < 3600) return `${Math.floor(s / 60)}m`;
	if (s < 86400) return `${Math.floor(s / 3600)}h`;
	if (s < 86400 * 14) return `${Math.floor(s / 86400)}d`;
	return `${Math.floor(s / (86400 * 7))}w`;
}

/**
 * Sessions that match every word of `query`, best first: a title that starts with the query, then
 * a word of the title that does, then the title anywhere, then the folder. An empty query keeps
 * the list's own order (those that need you first).
 */
export function searchSessions(list: SessionInfo[], query: string): SessionInfo[] {
	const order = (s: SessionInfo) =>
		s.state === 'waiting for you' ? 0 : s.state === 'working' ? 1 : 2;
	const words = query.toLowerCase().split(/\s+/).filter(Boolean);
	if (!words.length) return [...list].sort((a, b) => order(a) - order(b) || newest(a, b));
	const q = words.join(' ');
	const scored: [number, SessionInfo][] = [];
	for (const s of list) {
		const title = titleOf(s).toLowerCase();
		const hay = `${title} ${s.cwd.toLowerCase()} ${s.state} ${s.mode ?? ''}`;
		if (!words.every((w) => hay.includes(w))) continue;
		const score = title.startsWith(q)
			? 0
			: title.split(/[^a-z0-9]+/).some((w) => w.startsWith(words[0]))
				? 1
				: words.every((w) => title.includes(w))
					? 2
					: 3;
		scored.push([score, s]);
	}
	return scored
		.sort((a, b) => a[0] - b[0] || order(a[1]) - order(b[1]) || newest(a[1], b[1]))
		.map(([, s]) => s);
}
