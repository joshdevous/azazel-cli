// Key matching and printing. The keys themselves are the registry's (actions.ts).

/** What the message box answers to; listed, not handled here. */
export const COMPOSER_KEYS: [string, string][] = [
	['enter', 'Send (or a new line, see General)'],
	['shift+enter', 'New line'],
	['mod+enter', 'Queue for when the agent is done'],
	['/', 'Commands and skills'],
	['@', 'Mention an agent or a file']
];

export interface KeyLike {
	key: string;
	ctrlKey: boolean;
	metaKey: boolean;
	shiftKey: boolean;
	altKey: boolean;
}

export const isMac = (platform: string) => /mac|iphone|ipad/i.test(platform);

/**
 * A menu or a dialog that is open, to which the keys belong first. One on its way out (a drawer,
 * for half a second after it closed) is still in the page, closed: it takes no key.
 */
export function layerOpen(): boolean {
	const open = ':not([data-state=closed])';
	return (
		document.querySelector(
			`[role=dialog]${open}, [role=alertdialog]${open}, [role=menu]${open}, dialog:modal`
		) !== null
	);
}

export function matches(e: KeyLike, combo: string, mac: boolean): boolean {
	const parts = combo.split('+');
	const key = parts[parts.length - 1];
	const mod = parts.includes('mod');
	const shift = parts.includes('shift');
	if (e.altKey) return false;
	if (mod !== (mac ? e.metaKey && !e.ctrlKey : e.ctrlKey && !e.metaKey)) return false;
	// `?` and `>` are shifted keys on some layouts: shift is only held to account when a letter is meant.
	if (/^[a-z]$/.test(key) || key === 'escape' || key === 'enter') {
		if (shift !== e.shiftKey) return false;
	}
	return e.key.toLowerCase() === key;
}

/** The keys of a combo as they are printed on the keyboard. */
export function keysOf(combo: string, mac: boolean): string[] {
	return combo
		.split('+')
		.map((k) =>
			k === 'mod'
				? mac
					? '⌘'
					: 'Ctrl'
				: k === 'shift'
					? mac
						? '⇧'
						: 'Shift'
					: k === 'escape'
						? 'Esc'
						: k === 'enter'
							? mac
								? '↵'
								: 'Enter'
							: k.toUpperCase()
		);
}
