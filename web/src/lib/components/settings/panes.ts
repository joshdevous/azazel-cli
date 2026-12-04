// The panes of the settings window, in the order the list shows them. `ui.settings` names the open
// one. Providers is not yet among the panes src/lib/ui.svelte.ts lists, so its name is put there
// through `show` and read back through `shown`: the one place that knows.
import { ui, PANES, type Pane } from '$lib/ui.svelte';

export type SettingsPane = Pane | 'providers';

const ORDER: SettingsPane[] = [
	'general',
	'models',
	'providers',
	'permissions',
	'devices',
	'shortcuts',
	'usage',
	'context',
	'about',
	'all'
];
const LABEL = new Map<string, string>([...PANES, ['providers', 'Providers']]);

export const SETTINGS_PANES: [SettingsPane, string][] = ORDER.map((id) => [
	id,
	LABEL.get(id) ?? id
]);

/** The open pane; '' is the list on a phone, null a closed window. */
export const shown = (): SettingsPane | '' | null => ui.settings as SettingsPane | '' | null;

export function show(pane: SettingsPane | '' | null) {
	ui.settings = pane as Pane | '' | null;
}
