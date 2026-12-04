// What is open on the page: the sidebar (and how wide), the settings window, the search palette,
// a picker asked for by a `/` command. The session a page shows registers itself here so that the
// settings window and the shortcuts can reach it.
import type { Session } from '$lib/session/session.svelte';
import type { useSidebar } from '$lib/components/ui/sidebar';

export const PANES = [
	['general', 'General'],
	['models', 'Models and roles'],
	['permissions', 'Permissions'],
	['usage', 'Usage'],
	['context', 'Context'],
	['all', 'All settings'],
	['devices', 'Devices and remote'],
	['shortcuts', 'Keyboard shortcuts'],
	['about', 'About']
] as const;
export type Pane = (typeof PANES)[number][0];

/** What opens beside the chat, one at a time. The terminal is not one of them: it opens under it. */
export const RIGHT_PANES = ['session', 'code', 'browser'] as const;
export type RightPane = (typeof RIGHT_PANES)[number];
const matches = (q: string) => typeof matchMedia === 'function' && matchMedia(q).matches;

const K = {
	collapsed: 'azazel-sidebar-collapsed',
	folded: 'azazel-folded',
	right: 'azazel-right-pane',
	chat: 'azazel-chat-column'
};
const read = (k: string) => {
	try {
		return localStorage.getItem(k);
	} catch {
		return null;
	}
};
const store = (k: string, v: string) => {
	try {
		localStorage.setItem(k, v);
	} catch {
		/* the choice lasts for this page */
	}
};

// Only where a pane pushes nothing away (from 1101px) is it open on arrival: narrower, it folds
// the sidebar to its rail or covers the chat, and that is for the reader to ask for.
const arrivesOpen = () => matches('(min-width: 1101px)') && read(K.right) !== '0';

class Ui {
	/** The sidebar folded to its rail of icons, on a wide screen. */
	collapsed = $state(read(K.collapsed) === '1');
	/** The state of the shadcn sidebar, once it is on the page (components/Sidebar.svelte). */
	sidebar = $state.raw<ReturnType<typeof useSidebar> | null>(null);
	/** The sidebar as a sheet over the page, on a narrow screen. */
	get drawer(): boolean {
		return this.sidebar?.openMobile ?? false;
	}
	set drawer(open: boolean) {
		this.sidebar?.setOpenMobile(open);
	}
	/** Project folders whose sessions are folded away, by folder. */
	folded = $state<Record<string, boolean>>({});
	/** The settings pane that is open; null when the window is closed, '' for the list on a phone. */
	settings = $state<Pane | '' | null>(null);
	search = $state(false);
	/** The message search: text across the saved sessions. */
	messages = $state(false);
	/** Asked to open the Code tab's quick open; the Code panel takes it. */
	quick = $state(false);
	/** Asked to save the file open in the Code tab's editor; the visible panel takes it. */
	save = $state(false);
	/** The Code panel's check for unsaved edits: true (and a question asked) when `go` must wait. */
	guard: ((go: () => void) => boolean) | null = null;
	pairing = $state(false);
	/** A picker of the status bar that something else asked to open. */
	picker = $state<'model' | 'profile' | 'thinking' | 'mode' | null>(null);
	/** The rewind sheet: open on the list of prompts, or on one entry. */
	rewind = $state<{ entryId?: string; text?: string } | null>(null);
	/** The prompt being rewritten: sending goes back to before it first (edit and resend). */
	edit = $state<{ text: string; entryId: string | null } | null>(null);
	/** The pane open beside the chat (over it at 768px and below): usage and agents, code, the browser. */
	pane = $state<RightPane | null>(arrivesOpen() ? 'session' : null);
	/** How wide the reader made the chat beside code or the browser, in px; null is the width of the design. */
	chatWidth = $state<number | null>(Number(read(K.chat)) || null);
	/** The terminal: a panel under the chat from 1024px, a view over it below that. */
	terminal = $state(false);
	/** The panes menu of the header, which stands for the pane buttons at 1024px and below. */
	panes = $state(false);
	/** The port field of the header's Preview button. */
	preview = $state(false);
	/** The message box has text or the focus: the page does not reload itself under the person's hands. */
	composing = $state(false);
	/** The session on screen, if any. */
	session = $state.raw<Session | null>(null);

	init() {
		this.collapsed = read(K.collapsed) === '1';
		try {
			const f = JSON.parse(read(K.folded) ?? '{}');
			if (f && typeof f === 'object') this.folded = f;
		} catch {
			/* start with every folder open */
		}
	}
	setCollapsed(collapsed: boolean) {
		this.collapsed = collapsed;
		store(K.collapsed, collapsed ? '1' : '0');
	}
	/** Folds or unfolds the sidebar; on a narrow screen opens or closes its sheet. */
	toggleSidebar() {
		this.sidebar?.toggle();
	}
	/** Opens a pane beside the chat, or closes the one that is open; unsaved edits are asked about first. */
	openPane(pane: RightPane | null) {
		const go = () => {
			this.pane = pane;
			store(K.right, pane ? '1' : '0');
		};
		if (this.pane === 'code' && pane !== 'code' && this.guard?.(go)) return;
		go();
	}
	/** `store`: a drag stores the width once, when it ends. */
	setChatWidth(px: number | null, keep = true) {
		this.chatWidth = px === null ? null : Math.round(px);
		if (keep) store(K.chat, this.chatWidth === null ? '' : String(this.chatWidth));
	}
	togglePane(pane: RightPane) {
		this.openPane(this.pane === pane ? null : pane);
	}
	toggleFolder(cwd: string) {
		this.folded = { ...this.folded, [cwd]: !this.folded[cwd] };
		store(K.folded, JSON.stringify(this.folded));
	}
	openSettings(pane: Pane | '' = 'general') {
		this.drawer = false;
		this.search = false;
		this.settings = pane;
	}
}
export const ui = new Ui();
