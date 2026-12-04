// What the Providers pane does with the server's routes (docs/models-and-logins.md, "Signing in on
// a server"), apart from drawing it: what a row says, and the checks before a key or a code is sent.
import { api, type ProviderRow } from '$lib/api';

/** The line under a provider's name. It never says which key: the server never sends one back. */
export function status(p: ProviderRow): string {
	if (!p.signed_in) return 'Not signed in';
	return p.account ? `Signed in as ${p.account}` : 'Signed in';
}

/** The longest key the server stores, in bytes. */
export const KEY_LIMIT = 4096;

/** The key as it is sent, or why it is not: pasting often brings spaces and a line end. */
export function cleanKey(text: string): { key: string } | { error: string } {
	const key = text.trim();
	if (!key) return { error: 'Paste the key first.' };
	if (/\s/.test(key)) return { error: 'A key has no spaces or line breaks in it.' };
	if (new TextEncoder().encode(key).length > KEY_LIMIT) return { error: 'That key is too long.' };
	return { key };
}

/** A sign-in that was started: where to go, and what finishes it. */
export interface SignIn {
	provider: string;
	loginId: string;
	url: string;
}

type Calls = Pick<
	typeof api,
	'setProviderKey' | 'removeProvider' | 'providerLogin' | 'providerLoginFinish'
>;

/** Stores a key. The caller forgets what was typed whether or not this succeeds. */
export async function saveKey(id: string, text: string, calls: Calls = api): Promise<void> {
	const clean = cleanKey(text);
	if ('error' in clean) throw new Error(clean.error);
	await calls.setProviderKey(id, clean.key);
}

/**
 * Starts a browser sign-in. The address comes from the server and is opened by a click, so it is
 * held to a web address: nothing else can be the target of a link.
 */
export async function beginSignIn(id: string, calls: Calls = api): Promise<SignIn> {
	const begun = await calls.providerLogin(id);
	let url: URL;
	try {
		url = new URL(begun.url);
	} catch {
		throw new Error('The computer sent a sign-in address that cannot be opened.');
	}
	if (url.protocol !== 'https:' && url.protocol !== 'http:')
		throw new Error('The computer sent a sign-in address that cannot be opened.');
	return { provider: id, loginId: begun.id, url: url.href };
}

/** Finishes it with what the browser ended up at: a code, or the whole address. */
export async function finishSignIn(s: SignIn, text: string, calls: Calls = api): Promise<void> {
	const code = text.trim();
	if (!code) throw new Error('Paste the code, or the address the sign-in page ended at.');
	await calls.providerLoginFinish(s.provider, s.loginId, code);
}

export const signOut = (id: string, calls: Calls = api): Promise<void> => calls.removeProvider(id);
