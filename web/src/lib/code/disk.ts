/** Whether the file on disk is no longer what the editor started from (the banner's condition). */
export const changedOnDisk = (base: string | null | undefined, disk: string | null | undefined) =>
	disk !== base;

/**
 * Whether `text` is the file the hash names. The server masks secrets in what it sends but hashes
 * the real file, so a masked text must not be edited and written back.
 */
export async function textMatchesHash(text: string, sha256: string | null | undefined) {
	if (!sha256) return false;
	const digest = await crypto.subtle.digest('SHA-256', new TextEncoder().encode(text));
	const hex = Array.from(new Uint8Array(digest), (b) => b.toString(16).padStart(2, '0')).join('');
	return hex === sha256.toLowerCase();
}
