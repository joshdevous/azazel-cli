import { describe, expect, it } from 'vitest';
import {
	KEY_LIMIT,
	beginSignIn,
	cleanKey,
	finishSignIn,
	saveKey,
	status
} from '$lib/components/settings/providers';

/** The server's calls, recording what each was sent. */
function server(url = 'https://example.test/authorize?state=1') {
	const sent: unknown[][] = [];
	return {
		sent,
		setProviderKey: async (...a: unknown[]) => void sent.push(['key', ...a]),
		removeProvider: async (...a: unknown[]) => void sent.push(['remove', ...a]),
		providerLogin: async (...a: unknown[]) => (sent.push(['login', ...a]), { id: 'L1', url }),
		providerLoginFinish: async (...a: unknown[]) => void sent.push(['finish', ...a])
	};
}

describe('the providers pane', () => {
	it('says who is signed in, and never which key', () => {
		expect(status({ id: 'a', name: 'A', signed_in: false })).toBe('Not signed in');
		expect(status({ id: 'a', name: 'A', signed_in: true })).toBe('Signed in');
		expect(status({ id: 'a', name: 'A', signed_in: true, account: 'work' })).toBe(
			'Signed in as work'
		);
	});

	it('sends a pasted key without the spaces and the line end around it', async () => {
		const s = server();
		await saveKey('openrouter', '  sk-abc123\n', s);
		expect(s.sent).toEqual([['key', 'openrouter', 'sk-abc123']]);
	});

	it('sends nothing for a key that is empty, broken in two or too long', async () => {
		const s = server();
		await expect(saveKey('p', '   ', s)).rejects.toThrow('Paste the key first.');
		await expect(saveKey('p', 'sk-a bc', s)).rejects.toThrow(/no spaces/);
		await expect(saveKey('p', 'k'.repeat(KEY_LIMIT + 1), s)).rejects.toThrow(/too long/);
		expect(s.sent).toEqual([]);
		// The limit is the server's, in bytes: the longest key it takes passes.
		expect(cleanKey('k'.repeat(KEY_LIMIT))).toEqual({ key: 'k'.repeat(KEY_LIMIT) });
		expect(cleanKey('é'.repeat(KEY_LIMIT / 2 + 1))).toEqual({ error: 'That key is too long.' });
	});

	it('finishes a sign-in under the provider and the id it began with', async () => {
		const s = server();
		const begun = await beginSignIn('anthropic', s);
		expect(begun).toEqual({
			provider: 'anthropic',
			loginId: 'L1',
			url: 'https://example.test/authorize?state=1'
		});
		await finishSignIn(begun, ' http://localhost:1455/callback?code=xyz \n', s);
		expect(s.sent).toEqual([
			['login', 'anthropic'],
			['finish', 'anthropic', 'L1', 'http://localhost:1455/callback?code=xyz']
		]);
		await expect(finishSignIn(begun, '  ', s)).rejects.toThrow(/Paste the code/);
		expect(s.sent).toHaveLength(2);
	});

	it('opens only a web address as the sign-in page', async () => {
		for (const url of ['javascript:alert(1)', 'data:text/html,x', 'not an address', ''])
			await expect(beginSignIn('p', server(url))).rejects.toThrow(/cannot be opened/);
	});
});
