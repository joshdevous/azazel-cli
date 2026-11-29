// A page left open while the server was upgraded asks for chunk files that no longer exist. The
// browsers word that differently; any of them means "load the page again".
const STALE = [
	'Failed to fetch dynamically imported module', // Chromium
	'error loading dynamically imported module', // Firefox
	'Importing a module script failed', // Safari
	'Unable to preload CSS' // Vite's preload helper
];

export function isStaleChunk(error: unknown): boolean {
	const text = error instanceof Error ? error.message : typeof error === 'string' ? error : '';
	return STALE.some((s) => text.includes(s));
}

const FLAG = 'azazel-reloaded-at';
/** A reload that did not cure it is not tried again for this long; a later upgrade may be. */
const AGAIN_MS = 60_000;

type Flag = Pick<Storage, 'getItem' | 'setItem'>;

/**
 * Reloads the page, unless this tab did so within the last minute (the reload did not help, and
 * going on would loop). Returns whether it reloaded. Without a place to keep the flag it does not
 * reload at all, for the same reason.
 */
export function reloadOnce(
	reload: () => void = () => location.reload(),
	flag: Flag = sessionStorage,
	now: () => number = Date.now
): boolean {
	if (!mayReload(flag, now)) return false;
	try {
		flag.setItem(FLAG, String(now()));
	} catch {
		return false;
	}
	reload();
	return true;
}

/** Whether a reload may be tried now: the browser is online and none was tried in the last minute. */
export function mayReload(
	flag: Flag = sessionStorage,
	now: () => number = Date.now,
	online: boolean = typeof navigator === 'undefined' || navigator.onLine !== false
): boolean {
	if (!online) return false;
	try {
		const last = Number(flag.getItem(FLAG));
		return !(last && now() - last < AGAIN_MS);
	} catch {
		return false;
	}
}

/**
 * Whether the server now serves another build than the one this page runs (`/_app/version.json`).
 * A missing chunk on an unchanged build is no upgrade: reloading would not cure it. False when the
 * server cannot say.
 */
export async function buildChanged(
	known: string,
	get: typeof fetch = (...a) => fetch(...a)
): Promise<boolean> {
	try {
		const res = await get('/_app/version.json', { cache: 'no-store' });
		if (!res.ok) return false;
		return ((await res.json()) as { version?: string }).version !== known;
	} catch {
		return false;
	}
}

/**
 * A file of the page is gone: reload when the server serves another build, and the browser is online
 * and has not just reloaded. A chunk that stays missing on an unchanged build is not cured by a
 * reload, so that case no longer loops. Returns whether it reloaded.
 */
export async function reloadIfBuildChanged(
	known: string,
	o: {
		get?: typeof fetch;
		reload?: () => void;
		flag?: Flag;
		now?: () => number;
		online?: boolean;
	} = {}
): Promise<boolean> {
	if (!mayReload(o.flag, o.now, o.online)) return false;
	if (!(await buildChanged(known, o.get))) return false;
	return reloadOnce(o.reload, o.flag, o.now);
}

/** The page may reload itself only while nobody is writing a message or answering a request. */
export const reloadHeld = (composing: boolean, requests: number) => composing || requests > 0;

/**
 * Whether the server answers with another version than the one this page was loaded under (it was
 * restarted after an upgrade). Pages are built into the server, so the old code is now talking to a
 * newer host. False when either side cannot say.
 */
export async function serverMoved(
	known: string | undefined,
	me: () => Promise<{ version: string }>
): Promise<boolean> {
	if (!known) return false;
	try {
		return (await me()).version !== known;
	} catch {
		return false;
	}
}
