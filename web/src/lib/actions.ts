// Every action the page offers, registered once: the palette lists them, the key handler runs them,
// and Settings rebinds their keys. Pure: what an action does is handed in as a `Ctx`.
import { COMPOSER_KEYS, matches, type KeyLike } from '$lib/shortcuts';
import { PANES } from '$lib/ui.svelte';

export const GROUPS = ['Session', 'Sessions', 'Go to', 'Settings', 'Commands', 'Page'] as const;
export type Group = (typeof GROUPS)[number];

export interface Ctx {
	/** A control device; a view link sees only the actions that change nothing. */
	control: boolean;
	canStart: boolean;
	inSession: boolean;
	busy: boolean;
	/** Whether this device may read the session's files (the Code tab). */
	canReadFiles: boolean;
	canTerminal: boolean;
	sessions: { id: string; title: string; cwd: string }[];
	/** Commands and skills the server offers, not the ones the page runs itself. */
	commands: { name: string; description: string }[];
	go(path: string): void;
	newChat(): void;
	settings(pane: string): void;
	toggleSettings(): void;
	toggleSidebar(): void;
	togglePalette(): void;
	stop(): void;
	tab(name: 'agents' | 'usage' | 'browser' | 'code' | 'terminal' | 'preview'): void;
	quickOpen(): void;
	save(): void;
	picker(name: 'model'): void;
	command(name: string): void;
}

export interface Action {
	id: string;
	title: string;
	group: Group;
	/** The default key, as `mod+shift+o`. */
	key?: string;
	/** Not offered in the palette (the key still works). */
	hidden?: boolean;
	enabled?(ctx: Ctx): boolean;
	run(ctx: Ctx): void;
}

const TABS = [
	['agents', 'Agents'],
	['usage', 'Usage'],
	['browser', 'Browser'],
	['code', 'Code'],
	['terminal', 'Terminal'],
	['preview', 'Preview']
] as const;

const STATIC: Action[] = [
	{
		id: 'palette',
		title: 'Command palette',
		group: 'Page',
		key: 'mod+k',
		hidden: true,
		run: (c) => c.togglePalette()
	},
	{
		id: 'new-chat',
		title: 'New chat',
		group: 'Session',
		key: 'mod+shift+o',
		enabled: (c) => c.control && c.canStart,
		run: (c) => c.newChat()
	},
	{
		id: 'stop',
		title: 'Stop the agent',
		group: 'Session',
		key: 'escape',
		enabled: (c) => c.control && c.inSession && c.busy,
		run: (c) => c.stop()
	},
	{
		id: 'find',
		title: 'Find in the chat',
		group: 'Session',
		key: 'mod+f',
		// The transcript owns the key; there is nothing for the palette to run.
		hidden: true,
		enabled: (c) => c.inSession,
		run: () => {}
	},
	{
		id: 'quick-open',
		title: 'Open a file by name',
		group: 'Go to',
		key: 'mod+p',
		enabled: (c) => c.inSession && c.canReadFiles,
		run: (c) => {
			c.tab('code');
			c.quickOpen();
		}
	},
	{
		id: 'save-file',
		title: 'Save the file being edited',
		group: 'Go to',
		key: 'mod+s',
		hidden: true,
		enabled: (c) => c.control && c.inSession,
		run: (c) => c.save()
	},
	{
		id: 'models',
		title: 'Choose the model',
		group: 'Session',
		enabled: (c) => c.control && c.inSession,
		run: (c) => c.picker('model')
	},
	{
		id: 'sidebar',
		title: 'Show or hide the sidebar',
		group: 'Page',
		key: 'mod+shift+s',
		run: (c) => c.toggleSidebar()
	},
	{
		id: 'settings',
		title: 'Settings',
		group: 'Settings',
		key: 'mod+.',
		run: (c) => c.toggleSettings()
	},
	{
		id: 'shortcuts',
		title: 'Keyboard shortcuts',
		group: 'Settings',
		key: 'mod+/',
		run: (c) => c.settings('shortcuts')
	},
	...PANES.filter(([p]) => p !== 'shortcuts').map(([pane, title]): Action => ({
		id: `settings-${pane}`,
		title: `Settings: ${title}`,
		group: 'Settings',
		run: (c) => c.settings(pane)
	})),
	...TABS.map(([tab, title]): Action => ({
		id: `tab-${tab}`,
		title: `Open ${title}`,
		group: 'Go to',
		enabled: (c) =>
			c.inSession &&
			(tab !== 'code' || c.canReadFiles) &&
			((tab !== 'terminal' && tab !== 'preview') || c.canTerminal),
		key: tab === 'terminal' ? 'mod+`' : undefined,
		run: (c) => c.tab(tab)
	})),
	...Array.from({ length: 9 }, (_, i): Action => ({
		id: `session-${i + 1}`,
		title: `Go to session ${i + 1}`,
		group: 'Go to',
		key: `mod+${i + 1}`,
		hidden: true,
		enabled: (c) => c.sessions.length > i,
		run: (c) => c.go(`/s/${encodeURIComponent(c.sessions[i].id)}`)
	}))
];

/** The actions that never change: what Settings lists and the key handler reads. */
export const ACTIONS: readonly Action[] = STATIC;

/** Every action for this moment: the fixed ones, a switch per session, a run per server command. */
export function allActions(ctx: Ctx): Action[] {
	return [
		...ACTIONS,
		...ctx.sessions.map((s): Action => ({
			id: `open:${s.id}`,
			title: s.title,
			group: 'Sessions',
			run: (c) => c.go(`/s/${encodeURIComponent(s.id)}`)
		})),
		...(ctx.control && ctx.inSession
			? ctx.commands.map((cmd): Action => ({
					id: `command:${cmd.name}`,
					title: `/${cmd.name}`,
					group: 'Commands',
					run: (c) => c.command(cmd.name)
				}))
			: [])
	];
}

export type Overrides = Record<string, string>;

/** The key an action answers to: the person's choice (empty: none), else its default. */
export function keyOf(a: Pick<Action, 'id' | 'key'>, overrides: Overrides): string | undefined {
	// One switch turns off the nine keys that go to a session.
	if (/^session-\d$/.test(a.id) && overrides['session-jump'] === '') return undefined;
	if (a.id in overrides) return overrides[a.id] || undefined;
	return a.key;
}

/** The first enabled action `e` is the key of. One dispatcher for the whole page. */
export function dispatch(
	e: KeyLike,
	mac: boolean,
	actions: readonly Action[],
	overrides: Overrides,
	ctx: Ctx
): Action | null {
	for (const a of actions) {
		const key = keyOf(a, overrides);
		if (key && matches(e, key, mac) && (a.enabled?.(ctx) ?? true)) return a;
	}
	return null;
}

/** The other action that already has `combo`, if any. */
export function conflict(
	id: string,
	combo: string,
	actions: readonly Action[],
	overrides: Overrides
): Action | null {
	return actions.find((a) => a.id !== id && keyOf(a, overrides) === combo) ?? null;
}

const COMBO = /^(mod\+(shift\+)?[a-z0-9./,;'[\]=-]|(mod\+)?(shift\+)?(f\d{1,2}|escape|enter))$/;
/** Keys the page or the person needs for something else: the composer's, clipboard, undo, tabs, Stop. */
const TAKEN = new Set([
	...COMPOSER_KEYS.map(([k]) => k),
	'mod+c',
	'mod+v',
	'mod+x',
	'mod+a',
	'mod+z',
	'mod+tab',
	'escape'
]);
/** Whether `combo` is one the page can store and read back: empty, or what `comboOf` produces. */
export const validCombo = (combo: string) =>
	combo === '' || (COMBO.test(combo) && !TAKEN.has(combo));

/** The combo a key press records as, or null for a lone modifier or one `matches` cannot read. */
export function comboOf(e: KeyLike, mac: boolean): string | null {
	const key = e.key.toLowerCase();
	if (['control', 'meta', 'shift', 'alt', 'os', 'dead'].includes(key) || e.altKey) return null;
	const mod = mac ? e.metaKey && !e.ctrlKey : e.ctrlKey && !e.metaKey;
	if (!mod && (e.ctrlKey || e.metaKey)) return null;
	if (!mod && key !== 'escape' && !/^f\d+$/.test(key)) return null;
	const named = /^[a-z]$/.test(key) || key === 'escape' || key === 'enter';
	const combo = [mod ? 'mod' : '', e.shiftKey && named ? 'shift' : '', key]
		.filter(Boolean)
		.join('+');
	return combo && validCombo(combo) ? combo : null;
}

/** The overrides that could have been recorded: a bad one stored by hand is ignored. */
export const cleanOverrides = (o: Overrides): Overrides =>
	Object.fromEntries(
		Object.entries(o).filter(([id, c]) => /^[a-z0-9-]+$/.test(id) && validCombo(c))
	);

/**
 * How well `query` fits `text`, higher is better; null when it does not. Every word must be found:
 * a prefix scores most, then the start of a word, then anywhere, then letters in order.
 */
export function fuzzy(query: string, text: string): number | null {
	const words = query.toLowerCase().split(/\s+/).filter(Boolean);
	const hay = text.toLowerCase();
	let total = 0;
	for (const w of words) {
		const at = hay.indexOf(w);
		if (at === 0) total += 100;
		else if (at > 0 && /[^a-z0-9]/.test(hay[at - 1])) total += 70;
		else if (at > 0) total += 40;
		else {
			let i = 0;
			for (const ch of hay) if (ch === w[i]) i++;
			if (i < w.length) return null;
			total += 10;
		}
	}
	return total - Math.min(hay.length, 50) / 100;
}

/** The actions that fit `query`, best first within the order of GROUPS. */
export function search(actions: readonly Action[], query: string): Action[] {
	const q = query.trim();
	const shown = actions.filter((a) => !a.hidden || q);
	if (!q) return shown.filter((a) => !a.hidden);
	return shown
		.map((a) => [a, fuzzy(q, a.title)] as const)
		.filter((x): x is readonly [Action, number] => x[1] !== null)
		.sort((x, y) => y[1] - x[1])
		.map((x) => x[0]);
}
