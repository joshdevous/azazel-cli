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
	try {
		const last = Number(flag.getItem(FLAG));
		if (last && now() - last < AGAIN_MS) return false;
		flag.setItem(FLAG, String(now()));
	} catch {
		return false;
	}
	reload();
	return true;
}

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
