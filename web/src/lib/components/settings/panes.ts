// The panes of the settings window, in the order the list shows them. `ui.settings` names the open
// one. Providers and Machines are not among the panes src/lib/ui.svelte.ts lists, so their names are
// put there through `show` and read back through `shown`: the one place that knows.
import { ui, PANES, type Pane } from '$lib/ui.svelte';

export type SettingsPane = Pane | 'providers' | 'machines';

const ORDER: SettingsPane[] = [
	'general',
	'models',
	'providers',
	'permissions',
	'devices',
	'shortcuts',
	'usage',
	'context',
	'machines',
	'about',
	'all'
];
const LABEL = new Map<string, string>([
	...PANES,
	['providers', 'Providers'],
	['machines', 'Machines']
]);

export const SETTINGS_PANES: [SettingsPane, string][] = ORDER.map((id) => [
	id,
	LABEL.get(id) ?? id
]);

/** The panes this server has: connected PCs are part of `azazel serve` (an account) only. */
export const panesFor = (accounts: boolean): [SettingsPane, string][] =>
	SETTINGS_PANES.filter(([id]) => id !== 'machines' || accounts);

/** The open pane; '' is the list on a phone, null a closed window. */
export const shown = (): SettingsPane | '' | null => ui.settings as SettingsPane | '' | null;

export function show(pane: SettingsPane | '' | null) {
	ui.settings = pane as Pane | '' | null;
}
