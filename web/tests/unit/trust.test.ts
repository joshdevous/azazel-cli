import { beforeEach, describe, expect, it, vi } from 'vitest';

// The server's answers, in order; each call of `api.start` takes the next and records its body.
const server = vi.hoisted(() => ({
	answers: [] as (() => Promise<string>)[],
	bodies: [] as Record<string, unknown>[]
}));
vi.mock('$lib/api', async () => {
	class ApiError extends Error {
		constructor(
			readonly status: number,
			message: string,
			readonly extra: { needsTrust?: boolean } = {}
		) {
			super(message);
		}
	}
	return {
		ApiError,
		api: {
			start: (body: Record<string, unknown>) => {
				server.bodies.push(body);
				const next = server.answers.shift();
				return next ? next() : Promise.reject(new Error('no answer left'));
			}
		}
	};
});

import { ApiError } from '$lib/api';
import { startSession, trust } from '$lib/trust.svelte';

const NEEDS_TRUST = () =>
	Promise.reject(
		new ApiError(409, 'project is not trusted: its configuration can run commands', {
			needsTrust: true
		})
	);
/** Waits until the page asks, the way the dialog sees it. */
async function asked() {
	await vi.waitFor(() => expect(trust.asking).not.toBeNull());
	return trust.asking!;
}

describe('starting a session in a folder nobody trusted', () => {
	beforeEach(() => {
		server.answers = [];
		server.bodies = [];
	});

	it('asks, and a yes sends the request again with trust and a new request id', async () => {
		server.answers = [NEEDS_TRUST, () => Promise.resolve('s1')];
		const started = startSession({ cwd: '/work/app', request_id: 'r1' }, 'app');
		const q = await asked();
		expect(q.folder).toBe('app');
		expect(q.why).toContain('not trusted');
		trust.answer(true);
		expect(await started).toBe('s1');
		expect(server.bodies).toHaveLength(2);
		expect(server.bodies[0].trust).toBeUndefined();
		expect(server.bodies[1]).toMatchObject({ cwd: '/work/app', trust: true });
		expect(server.bodies[1].request_id).not.toBe('r1');
		expect(trust.asking).toBeNull();
	});

	it('starts nothing when the answer is Not now', async () => {
		server.answers = [NEEDS_TRUST];
		const started = startSession({ cwd: '/work/app' });
		expect((await asked()).folder).toBe('/work/app');
		trust.answer(false);
		expect(await started).toBeNull();
		expect(server.bodies).toHaveLength(1);
	});

	it('never asks for any other refusal, nor for a trusted folder', async () => {
		server.answers = [() => Promise.resolve('s2')];
		expect(await startSession({ cwd: '/work/ok' })).toBe('s2');
		server.answers = [() => Promise.reject(new ApiError(403, 'not open to browsers'))];
		await expect(startSession({ cwd: '/elsewhere' })).rejects.toThrow('not open to browsers');
		expect(trust.asking).toBeNull();
		expect(server.bodies.every((b) => b.trust === undefined)).toBe(true);
	});
});
