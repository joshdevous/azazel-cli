// What the actions of the registry act on: the page's own state, read at the moment one runs.
import { goto } from '$app/navigation';
import type { Ctx } from '$lib/actions';
import { app } from '$lib/app.svelte';
import { newChat } from '$lib/newchat.svelte';
import { sessions } from '$lib/sessions.svelte';
import { arrange, titleOf } from '$lib/sidebar';
import { inbox } from '$lib/attention';
import { toasts } from '$lib/toasts.svelte';
import { ui, type Pane } from '$lib/ui.svelte';
import { SESSION_COMMANDS } from '$lib/slash';
import { viewport } from '$lib/media.svelte';

// The order the sidebar shows: what needs you, then what runs, then the folders.
function sidebarOrder() {
	const asking = inbox(sessions.list, sessions.unread).map((a) => a.session);
	const ids = new Set(asking.map((s) => s.id));
	const view = arrange(sessions.list.filter((s) => !ids.has(s.id)));
	return [...asking, ...view.running, ...view.recent.flatMap((g) => g.sessions)];
}

export const makeCtx = (): Ctx => ({
	control: app.canControl,
	canStart: newChat.available,
	inSession: ui.session !== null,
	busy: ui.session?.busy ?? false,
	canReadFiles: app.canReadFiles,
	canTerminal: app.canTerminal,
	sessions: sidebarOrder().map((s) => ({ id: s.id, title: titleOf(s), cwd: s.cwd })),
	commands: (ui.session?.commands ?? [])
		.filter(
			(r, i, all) =>
				!SESSION_COMMANDS.some((c) => c.name === r.name) &&
				all.findIndex((o) => o.name === r.name) === i
		)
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
		// The port field is behind its own button of the header, or in the panes menu that stands for
		// the buttons at 1024px and below.
		if (name === 'preview') {
			if (viewport.unfolded) ui.preview = true;
			else ui.panes = true;
		} else if (name === 'terminal') ui.terminal = !ui.terminal;
		else ui.openPane(name === 'agents' || name === 'usage' ? 'session' : name);
	},
	quickOpen: () => (ui.quick = true),
	save: () => (ui.save = true),
	picker: (name) => (ui.picker = name),
	command: (name) => {
		ui.session?.runCommand(name).catch((err) => toasts.push(String(err?.message ?? err), 'error'));
	}
});
