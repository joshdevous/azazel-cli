// Connected PCs (`azazel connect`) in the words of the page: their system, what the server may do
// there, the line under a name, the command that pairs a new one, and which may be picked to work on.
import type { MachineRow } from '$lib/api';
import { ago } from '$lib/format';

const OS: Record<string, string> = { windows: 'Windows', macos: 'macOS', linux: 'Linux' };

/** The PC's system as people write it; what azazel did not recognise is shown as it came. */
export function osLabel(os: string): string {
	return OS[os.toLowerCase()] ?? (os.trim() || 'Unknown system');
}

/** What the server's sessions may do on the PC, by `[connect] allow`. */
export const ALLOW: Record<string, string> = {
	read: 'Reads files',
	edit: 'Reads and edits files',
	full: 'Edits files and runs commands'
};
export const allowLabel = (allow: string) => ALLOW[allow] ?? allow;

/** The command that pairs a PC with this server: the page's own address and the code. */
export function connectCommand(origin: string, code: string): string {
	return `azazel connect ${origin.replace(/\/+$/, '')} --code ${code}`;
}

/** Online, or when it was last heard from. */
export function presence(m: Pick<MachineRow, 'online' | 'last_seen'>, now = Date.now()): string {
	if (m.online) return 'Online';
	return m.last_seen ? `Offline · last seen ${ago(m.last_seen, now)}` : 'Offline';
}

/** The line under a PC's name: presence, system, how many sessions work on it. */
export function machineHint(m: MachineRow, sessions = 0, now = Date.now()): string {
	const parts = [presence(m, now), osLabel(m.os)];
	if (sessions) parts.push(sessions === 1 ? '1 session' : `${sessions} sessions`);
	return parts.join(' · ');
}

/** A PC a new session may start on: it must be connected and share a folder. */
export const choosable = (m: MachineRow) => m.online && m.folders.length > 0;

/** Why a PC cannot be picked, or null when it can. */
export function whyNot(m: MachineRow, now = Date.now()): string | null {
	if (!m.online) return presence(m, now);
	if (!m.folders.length) return 'Shares no folder';
	return null;
}

/**
 * The PC that the code just paired: one that was not in the list when the code was made. While it
 * is paired but not yet connected it is returned too; the caller waits for `online`.
 */
export function newcomer(before: ReadonlySet<string>, now: MachineRow[]): MachineRow | null {
	const fresh = now.filter((m) => !before.has(m.id));
	return fresh.find((m) => m.online) ?? fresh[0] ?? null;
}

/** Whole minutes left before `expires` (RFC 3339), rounded up; 0 once it has passed. */
export function minutesLeft(expires: string, now = Date.now()): number {
	const ms = Date.parse(expires) - now;
	return Number.isFinite(ms) && ms > 0 ? Math.ceil(ms / 60_000) : 0;
}

/** The name of the PC a session works on, for its row and header; its id until the list is known. */
export function machineName(id: string, rows: readonly MachineRow[]): string {
	return rows.find((m) => m.id === id)?.name ?? id;
}
