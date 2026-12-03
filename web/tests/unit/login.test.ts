import { describe, expect, it } from 'vitest';
import { ApiError } from '$lib/api';
import { landing, loginUrl, signIn } from '$lib/login';

const failing =
	(status: number, extra: ApiError['extra'] = {}) =>
	async () => {
		throw new ApiError(status, 'x', extra);
	};

describe('the sign-in form', () => {
	it('signs in, and sends the code only when there is one', async () => {
		const seen: unknown[] = [];
		const ok = async (...a: unknown[]) => (seen.push(a), { user: 'o', expires: '' });
		expect(await signIn('o', 'p', undefined, false, ok)).toEqual({ kind: 'ok' });
		expect(await signIn('o', 'p', ' 123456 ', false, ok)).toEqual({ kind: 'ok' });
		expect(seen).toEqual([
			['o', 'p', undefined, false],
			['o', 'p', '123456', false]
		]);
	});
	it('asks for the code when the server does', async () => {
		expect(await signIn('o', 'p', undefined, false, failing(401, { needsTotp: true }))).toEqual({
			kind: 'totp'
		});
	});
	it('says the same for a wrong user and a wrong password', async () => {
		const a = await signIn('x', 'p', undefined, false, failing(401));
		const b = await signIn('o', 'x', undefined, false, failing(401));
		expect(a).toEqual(b);
		expect(a.kind).toBe('wrong');
		expect(await signIn('o', 'p', '   ', false, failing(500))).toMatchObject({ kind: 'wrong' });
	});
	it('reports no account, a limit with its wait, and other errors', async () => {
		expect(await signIn('o', 'p', undefined, false, failing(409, { noAccount: true }))).toEqual({
			kind: 'no-account'
		});
		expect(await signIn('o', 'p', undefined, false, failing(429, { retryAfter: 42 }))).toEqual({
			kind: 'limited',
			seconds: 42
		});
		expect((await signIn('o', 'p', undefined, false, failing(500))).kind).toBe('error');
	});
});

describe('where sign-in leads', () => {
	it('follows a path of this site only', () => {
		expect(landing('?next=%2Fs%2Fabc')).toBe('/s/abc');
		for (const bad of [
			'?next=https%3A%2F%2Fevil.example',
			'?next=%2F%2Fevil.example',
			'?next=x',
			''
		])
			expect(landing(bad), bad).toBe('/');
	});
	it('builds the address that returns', () => {
		expect(loginUrl('/s/abc?x=1')).toBe('/login?next=%2Fs%2Fabc%3Fx%3D1');
		expect(loginUrl('/')).toBe('/login');
		expect(loginUrl('//evil')).toBe('/login');
		expect(loginUrl('/login?next=%2Fx')).toBe('/login');
	});
});
