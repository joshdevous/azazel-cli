import { describe, expect, it } from 'vitest';
import type { MachineRow } from '$lib/api';
import {
	choosable,
	connectCommand,
	machineHint,
	machineName,
	minutesLeft,
	newcomer,
	osLabel,
	presence,
	whyNot
} from '$lib/machines';
import { panesFor } from '$lib/components/settings/panes';

const now = Date.parse('2026-12-05T12:00:00Z');
const pc = (id: string, over: Partial<MachineRow> = {}): MachineRow => ({
	id,
	name: id.toUpperCase(),
	os: 'windows',
	online: true,
	last_seen: '2026-12-05T11:58:00Z',
	allow: 'edit',
	folders: ['C:\\code'],
	...over
});

describe('connected PCs', () => {
	it('names systems as people write them and keeps unknown ones', () => {
		expect(osLabel('macos')).toBe('macOS');
		expect(osLabel('freebsd')).toBe('freebsd');
		expect(osLabel(' ')).toBe('Unknown system');
	});

	it('writes the command with the page address and the code', () => {
		expect(connectCommand('https://azazel.example.com/', 'K7Q-4MX')).toBe(
			'azazel connect https://azazel.example.com --code K7Q-4MX'
		);
	});

	it('says when an offline PC was last seen', () => {
		expect(presence(pc('a'), now)).toBe('Online');
		expect(presence(pc('a', { online: false, last_seen: null }), now)).toBe('Offline');
		expect(presence(pc('a', { online: false }), now)).toMatch(/^Offline · last seen /);
	});

	it('counts the sessions working on a PC in its hint', () => {
		expect(machineHint(pc('a'), 0, now)).toBe('Online · Windows');
		expect(machineHint(pc('a'), 2, now)).toBe('Online · Windows · 2 sessions');
	});

	it('lets only an online PC that shares a folder be picked, and says why not', () => {
		expect(choosable(pc('a'))).toBe(true);
		expect(whyNot(pc('a'), now)).toBeNull();
		const off = pc('b', { online: false, last_seen: null });
		expect(choosable(off)).toBe(false);
		expect(whyNot(off, now)).toBe('Offline');
		const bare = pc('c', { folders: [] });
		expect(choosable(bare)).toBe(false);
		expect(whyNot(bare, now)).toBe('Shares no folder');
	});

	it('finds the PC a code paired, preferring one that is online', () => {
		const before = new Set(['a']);
		expect(newcomer(before, [pc('a')])).toBeNull();
		expect(newcomer(before, [pc('a'), pc('b', { online: false })])?.id).toBe('b');
		expect(newcomer(before, [pc('b', { online: false }), pc('c')])?.id).toBe('c');
	});

	it('rounds the minutes a code has left up, and stops at zero', () => {
		expect(minutesLeft('2026-12-05T12:09:30Z', now)).toBe(10);
		expect(minutesLeft('2026-12-05T11:59:00Z', now)).toBe(0);
		expect(minutesLeft('not a date', now)).toBe(0);
	});

	it('names a session’s PC, and falls back to its id', () => {
		expect(machineName('a', [pc('a')])).toBe('A');
		expect(machineName('zz', [pc('a')])).toBe('zz');
	});

	it('lists the Machines pane only on a server with accounts', () => {
		expect(panesFor(true).some(([id]) => id === 'machines')).toBe(true);
		expect(panesFor(false).some(([id]) => id === 'machines')).toBe(false);
	});
});
