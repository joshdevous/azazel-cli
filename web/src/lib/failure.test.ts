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
	const base = {
		busy: true,
		open: true,
		waiting: false,
		toolRunning: false,
		lastFrameAt: 1000,
		busySince: 0,
		now: 1000
	};
	const late = { ...base, now: 1001 + SILENT_MS };
	it('fires only after the threshold', () => {
		expect(isSilent({ ...base, now: 1000 + SILENT_MS })).toBe(false);
		expect(isSilent(late)).toBe(true);
	});
	it('stays quiet when idle, offline, waiting on the user or while a tool runs', () => {
		expect(isSilent({ ...late, busy: false })).toBe(false);
		expect(isSilent({ ...late, open: false })).toBe(false);
		expect(isSilent({ ...late, waiting: true })).toBe(false);
		expect(isSilent({ ...late, toolRunning: true })).toBe(false);
	});
	it('resets when a frame arrives and counts from the start of the turn', () => {
		expect(isSilent({ ...late, lastFrameAt: late.now - 1 })).toBe(false);
		// The last frame is from long ago, but the turn has just begun.
		expect(isSilent({ ...late, busySince: late.now - 1 })).toBe(false);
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
