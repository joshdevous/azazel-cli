/**
 * A random id for a request the page may have to send again. `crypto.randomUUID` exists only in
 * secure contexts, and the page is often served over plain `http://` (a Tailscale address), so
 * this is built on `getRandomValues`, which exists everywhere.
 */
export function newId(): string {
	const bytes = crypto.getRandomValues(new Uint8Array(16));
	return Array.from(bytes, (b) => b.toString(16).padStart(2, '0')).join('');
}
