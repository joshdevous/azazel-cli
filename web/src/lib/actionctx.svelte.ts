// What the actions of the registry act on: the page's own state, read at the moment one runs.
import { goto } from '$app/navigation';
import type { Ctx } from '$lib/actions';
import { app } from '$lib/app.svelte';
import { newChat } from '$lib/newchat.svelte';
import { sessions } from '$lib/sessions.svelte';
import { titleOf } from '$lib/sidebar';
import { toasts } from '$lib/toasts.svelte';
import { ui, type Pane } from '$lib/ui.svelte';
import { SESSION_COMMANDS } from '$lib/slash';
import { viewport } from '$lib/media.svelte';

export const makeCtx = (): Ctx => ({
	control: app.canControl,
	canStart: newChat.available,
	inSession: ui.session !== null,
	busy: ui.session?.busy ?? false,
	wide: viewport.wide,
	sessions: sessions.list.map((s) => ({ id: s.id, title: titleOf(s), cwd: s.cwd })),
	commands: (ui.session?.commands ?? [])
		.filter((r) => !SESSION_COMMANDS.some((c) => c.name === r.name))
		.map((r) => ({ name: r.name, description: r.description ?? '' })),
	go: (path) => void goto(path),
	newChat: () => newChat.show(),
	settings: (pane) => ui.openSettings(pane as Pane),
	toggleSettings: () => {
		if (ui.settings !== null) ui.settings = null;
		else ui.openSettings(viewport.wide ? 'general' : '');
	},
	toggleSidebar: () => ui.toggleSidebar(),
	togglePalette: () => {
		ui.settings = null;
		ui.search = !ui.search;
	},
	stop: () => {
		ui.session?.abort().catch((err) => toasts.push(String(err?.message ?? err), 'error'));
	},
	tab: (name) => {
		ui.rightTab = name;
		ui.setRight(true);
	},
	picker: (name) => (ui.picker = name),
	command: (name) => {
		ui.session?.runCommand(name).catch((err) => toasts.push(String(err?.message ?? err), 'error'));
	}
});
