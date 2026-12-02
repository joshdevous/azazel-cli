import { describe, expect, it } from 'vitest';
import { fetchWhole, isSilent, recovery, SILENT_MS } from './failure';

describe('recovery', () => {
	it('offers compact first for a conversation that is too long', () => {
		expect(recovery('context_too_long').actions[0]).toBe('compact');
	});
	it('says how to sign in again for an auth failure', () => {
		expect(recovery('auth').hint).toContain('azazel login');
	});
	it('falls back to retry for an unknown kind', () => {
		expect(recovery('nope')).toEqual({ actions: ['retry'] });
		expect(recovery(undefined).actions).toEqual(['retry']);
	});
});

describe('isSilent', () => {
	const base = { busy: true, waiting: false, lastFrameAt: 1000, now: 1000 };
	it('fires only after the threshold', () => {
		expect(isSilent({ ...base, now: 1000 + SILENT_MS })).toBe(false);
		expect(isSilent({ ...base, now: 1001 + SILENT_MS })).toBe(true);
	});
	it('stays quiet when idle or waiting on an approval or question', () => {
		const late = { ...base, now: 1001 + SILENT_MS };
		expect(isSilent({ ...late, busy: false })).toBe(false);
		expect(isSilent({ ...late, waiting: true })).toBe(false);
	});
	it('resets when a frame arrives', () => {
		const now = 1001 + SILENT_MS;
		expect(isSilent({ ...base, now })).toBe(true);
		expect(isSilent({ ...base, now, lastFrameAt: now - 1 })).toBe(false);
	});
});

describe('fetchWhole', () => {
	it('asks range after range and joins them', async () => {
		const text = 'abcdefghij';
		const asked: number[] = [];
		const out = await fetchWhole(async (at) => {
			asked.push(at);
			const len = at === 0 ? 4 : 3; // a range may be shorter than asked
			return { offset: at, len, size: text.length, text: text.slice(at, at + len) };
		});
		expect(out).toBe(text);
		expect(asked).toEqual([0, 4, 7]);
	});
	it('stops on an empty range and fails without an answer', async () => {
		expect(await fetchWhole(async (at) => ({ offset: at, len: 0, size: 9, text: '' }))).toBe('');
		await expect(fetchWhole(async () => null)).rejects.toThrow('no answer');
	});
});
