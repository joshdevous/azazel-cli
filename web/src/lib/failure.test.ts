import { describe, expect, it } from 'vitest';
import { recovery } from './failure';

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
