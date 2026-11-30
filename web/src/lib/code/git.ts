// What the Git views compute from the server's answers: the changed files as a tree whose folders
// roll up their files' state, how many rows are shown (a page of 200, then 300 more), and the lanes
// of the commit graph.
import type { GitFileStatus } from '$lib/protocol';

export type FileState = 'conflicted' | 'partial' | 'unstaged' | 'staged' | 'untracked';

/** Strongest first: a folder shows the most pressing state among the files below it. */
const ORDER: FileState[] = ['conflicted', 'partial', 'unstaged', 'staged', 'untracked'];

export function stateOf(f: GitFileStatus): FileState {
	if (f.conflicted) return 'conflicted';
	if (f.index === '?') return 'untracked';
	const staged = f.index !== ' ';
	const unstaged = f.worktree !== ' ';
	return staged && unstaged ? 'partial' : staged ? 'staged' : 'unstaged';
}

export interface TreeNode {
	name: string;
	path: string;
	dir: boolean;
	state: FileState;
	added: number;
	removed: number;
	/** How many files are at or below this row. */
	files: number;
	children: TreeNode[];
}

export function buildTree(files: GitFileStatus[]): TreeNode[] {
	const root: TreeNode = {
		name: '',
		path: '',
		dir: true,
		state: 'untracked',
		added: 0,
		removed: 0,
		files: 0,
		children: []
	};
	const index = new Map<TreeNode, Map<string, TreeNode>>();
	for (const f of files) {
		const state = stateOf(f);
		const added = f.added + f.staged_added;
		const removed = f.removed + f.staged_removed;
		const parts = f.path.split('/');
		let at = root;
		const seen = [root];
		parts.forEach((name, i) => {
			const path = parts.slice(0, i + 1).join('/');
			const dir = i < parts.length - 1;
			let kids = index.get(at);
			if (!kids) index.set(at, (kids = new Map()));
			const key = `${dir ? 'd' : 'f'}${name}`;
			let next = kids.get(key);
			if (!next) {
				next = { name, path, dir, state, added: 0, removed: 0, files: 0, children: [] };
				at.children.push(next);
				kids.set(key, next);
			}
			at = next;
			seen.push(next);
		});
		for (const n of seen) {
			n.added += added;
			n.removed += removed;
			n.files += 1;
			if (ORDER.indexOf(state) < ORDER.indexOf(n.state) || n.files === 1) n.state = state;
		}
	}
	const sort = (nodes: TreeNode[]) => {
		nodes.sort((a, b) => Number(b.dir) - Number(a.dir) || a.name.localeCompare(b.name));
		nodes.forEach((n) => sort(n.children));
	};
	sort(root.children);
	return root.children;
}

/** The rows in view order; a folder in `closed` hides what is below it. */
export function rows(
	nodes: TreeNode[],
	closed: ReadonlySet<string>,
	depth = 0,
	out: { node: TreeNode; depth: number }[] = []
) {
	for (const node of nodes) {
		out.push({ node, depth });
		if (node.dir && !closed.has(node.path)) rows(node.children, closed, depth + 1, out);
	}
	return out;
}

export const FIRST_PAGE = 200;
export const NEXT_PAGE = 300;
/** How many rows to show after "show more". */
export const morePage = (shown: number) => shown + (shown < FIRST_PAGE ? FIRST_PAGE : NEXT_PAGE);

export interface GraphRow {
	/** The lane of the commit's dot. */
	col: number;
	/** Lanes that run straight through the row. */
	passing: number[];
	/** Lanes whose line comes down into the dot. */
	incoming: number[];
	/** Lanes the dot's line goes to at the bottom of the row (a parent's lane). */
	outgoing: number[];
}

/** Lanes for commits given newest first (topological order); a row says what to draw. */
export function graph(commits: { hash: string; parents: string[] }[]): {
	rows: GraphRow[];
	lanes: number;
} {
	const lanes: (string | null)[] = [];
	const out: GraphRow[] = [];
	let width = 1;
	for (const c of commits) {
		const incoming = lanes.flatMap((h, i) => (h === c.hash ? [i] : []));
		let col = incoming[0] ?? lanes.indexOf(null);
		if (col < 0) col = lanes.length;
		const passing = lanes.flatMap((h, i) => (h !== null && h !== c.hash ? [i] : []));
		for (const i of incoming) lanes[i] = null;
		const outgoing: number[] = [];
		c.parents.forEach((p, k) => {
			let at = lanes.indexOf(p);
			if (at < 0) {
				at = k === 0 ? col : lanes.indexOf(null);
				if (at < 0) at = lanes.length;
				lanes[at] = p;
			}
			outgoing.push(at);
		});
		while (lanes.length && lanes[lanes.length - 1] === null) lanes.pop();
		width = Math.max(width, col + 1, lanes.length, ...passing.map((i) => i + 1));
		out.push({ col, passing, incoming, outgoing });
	}
	return { rows: out, lanes: width };
}

/** The changed files at or below `path` (a file, or a folder). */
export function filesUnder(files: GitFileStatus[], path: string): GitFileStatus[] {
	return files.filter((f) => f.path === path || f.path.startsWith(path + '/'));
}

/** Whether Stage and Discard have anything to act on: a new file, a changed one, or a conflict. */
export const canStage = (files: GitFileStatus[]) =>
	files.some((f) => f.index === '?' || f.worktree !== ' ' || f.conflicted);

/** Whether some file has changes in the index; a conflicted file cannot be unstaged. */
export const canUnstage = (files: GitFileStatus[]) =>
	files.some((f) => f.index !== ' ' && f.index !== '?' && !f.conflicted);

export const stagedCount = (files: GitFileStatus[]) => files.filter((f) => canUnstage([f])).length;

/** Commit needs a message, and something staged unless the last commit is amended. */
export const canCommit = (message: string, staged: number, amend: boolean) =>
	message.trim() !== '' && (staged > 0 || amend);
