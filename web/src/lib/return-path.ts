// Signing in again lands where the person was, never anywhere else: only a path of this site is
// followed (an address that names another host would make the sign-in page an open redirect).
const KEY = 'azazel-return';
const BACKSLASH = String.fromCharCode(92);

/** `raw` when it is a path on this origin (`/…`, no host, no backslash, no control character), else null. */
export function safeNext(raw: string | null | undefined): string | null {
	if (!raw || !raw.startsWith('/') || raw.startsWith('//')) return null;
	for (const ch of raw) {
		const c = ch.charCodeAt(0);
		if (ch === BACKSLASH || c < 0x20 || c === 0x7f) return null;
	}
	try {
		const base = 'http://return.invalid';
		const url = new URL(raw, base);
		if (url.origin !== base) return null;
		// An encoded slash is no host either, but nothing legitimate needs one at the start.
		if (decodeURIComponent(url.pathname).startsWith('//')) return null;
		return url.pathname + url.search + url.hash;
	} catch {
		return null;
	}
}

type Keep = Pick<Storage, 'getItem' | 'setItem' | 'removeItem'>;
/** A pairing link is opened within minutes of the sign-out; a path kept for days would surprise. */
const KEEP_MS = 30 * 60_000;

/** Keeps the path until the device is signed in again (in a tab of this browser, or the next one). */
export function rememberReturn(
	path: string,
	keep: Keep = localStorage,
	now: () => number = Date.now
) {
	const next = safeNext(path);
	if (!next || next === '/') return;
	try {
		keep.setItem(KEY, JSON.stringify({ next, at: now() }));
	} catch {
		/* private mode: the person lands on the list */
	}
}

/** The remembered path, once, if it is recent. */
export function takeReturn(keep: Keep = localStorage, now: () => number = Date.now): string | null {
	try {
		const v = keep.getItem(KEY);
		keep.removeItem(KEY);
		if (!v) return null;
		const { next, at } = JSON.parse(v) as { next?: string; at?: number };
		return typeof at === 'number' && now() - at < KEEP_MS ? safeNext(next) : null;
	} catch {
		return null;
	}
}

export function forgetReturn(keep: Keep = localStorage) {
	try {
		keep.removeItem(KEY);
	} catch {
		/* nothing kept */
	}
}
