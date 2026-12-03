// The sign-in form of `azazel serve` (docs/hosted.md): what the server's answers mean for the page.
import { ApiError, api } from '$lib/api';
import { safeNext } from '$lib/return-path';

export type SignIn =
	| { kind: 'ok' }
	/** The password was right; the account has an authenticator app and wants its code. */
	| { kind: 'totp' }
	| { kind: 'no-account' }
	/** Wrong user, wrong password and wrong code are one answer: the page must not say which. */
	| { kind: 'wrong'; message: string }
	| { kind: 'limited'; seconds: number }
	| { kind: 'error'; message: string };

/** Sends the form; `login` is the API call, replaced in tests. */
export async function signIn(
	user: string,
	password: string,
	totp?: string,
	recovery = false,
	login: typeof api.login = api.login
): Promise<SignIn> {
	if (totp !== undefined && !totp.trim()) return { kind: 'wrong', message: 'Enter the code.' };
	try {
		await login(user, password, totp?.trim() || undefined, recovery);
		return { kind: 'ok' };
	} catch (e) {
		if (!(e instanceof ApiError)) return { kind: 'error', message: String(e) };
		if (e.extra.needsTotp) return { kind: 'totp' };
		if (e.extra.noAccount) return { kind: 'no-account' };
		if (e.status === 429) return { kind: 'limited', seconds: e.extra.retryAfter ?? 1 };
		if (e.status === 401)
			return { kind: 'wrong', message: 'The user name or the password is wrong.' };
		return { kind: 'error', message: e.message };
	}
}

/** Where to go after signing in: the `next` of the address when it is a path of this site, else the list. */
export function landing(search: string): string {
	return safeNext(new URLSearchParams(search).get('next')) ?? '/';
}

/** The sign-in address that brings the person back to `path`. */
export function loginUrl(path: string): string {
	const next = safeNext(path);
	return !next || next === '/' || next.startsWith('/login')
		? '/login'
		: `/login?next=${encodeURIComponent(next)}`;
}
