// Where the Code panel reads files from: a session (over its socket) or a project of `azazel serve`
// (over HTTP, read-only). A `Session` fits this as it is.
import { api } from '$lib/api';
import type { FileRange, FoundFiles, TreeList } from '$lib/protocol';

export interface FileSource {
	listTree(path?: string): Promise<TreeList>;
	readFile(path: string, offset: number, len?: number, summary?: boolean): Promise<FileRange>;
	findFiles(query: string, limit?: number): Promise<FoundFiles>;
}

/** True when `query`'s letters appear in `name` in order, ignoring case. */
export function fuzzy(query: string, name: string): boolean {
	const q = query.toLowerCase();
	const n = name.toLowerCase();
	let at = 0;
	for (const c of q) {
		at = n.indexOf(c, at) + 1;
		if (at === 0) return false;
	}
	return true;
}

const MAX_DIRS = 200;
const MAX_FILES = 5000;

/** A project's files. Quick open walks the listing folder by folder once, then filters it. */
export function projectSource(id: string): FileSource {
	let all: Promise<string[]> | null = null;
	const walk = async () => {
		const files: string[] = [];
		const todo = [''];
		for (let seen = 0; todo.length && seen < MAX_DIRS && files.length < MAX_FILES; seen++) {
			const dir = todo.shift() as string;
			const listing = await api.projectFiles(id, dir).catch(() => null);
			for (const e of listing?.entries ?? []) {
				const path = dir ? `${dir}/${e.name}` : e.name;
				if (e.kind === 'dir') todo.push(path);
				else if (e.kind === 'file') files.push(path);
			}
		}
		return files;
	};
	return {
		listTree: (path) => api.projectFiles(id, path ?? ''),
		readFile: (path, offset) =>
			// The route answers the whole file (at most 1 MiB), so there is no second range.
			api
				.projectFile(id, path)
				.then((r) => (offset === 0 ? r : { ...r, text: '', len: 0, offset })),
		findFiles: async (query, limit = 50) => {
			const files = await (all ??= walk());
			const hits = files.filter((f) => fuzzy(query, f));
			return { files: hits.slice(0, limit), truncated: hits.length > limit };
		}
	};
}
