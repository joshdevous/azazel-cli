// Runes state around the reducer: one Session is one WebSocket to one azazel session.
import {
	RpcClient,
	CommandError,
	DISCONNECTED,
	type SocketFactory,
	type Status,
	type Timers
} from '$lib/rpc/client';
import { SvelteMap } from 'svelte/reactivity';
import { wsUrl } from '$lib/api';
import { newId } from '$lib/ids';
import type {
	AccountUsage,
	AnyFrame,
	AttachedRemote,
	Command,
	CommandResult,
	CommandRow,
	Decision,
	FileRange,
	ToolOutputRange,
	FileWritten,
	Image,
	BrowserState,
	ModelRow,
	Roles,
	Row,
	SessionChanges,
	GitStatus,
	GitDone,
	GitCommitted,
	GitLog,
	GitCommitDetail,
	State,
	TerminalTheme,
	TextHits,
	FoundFiles,
	TreeList
} from '$lib/protocol';
import type { TreeEntry } from './tree';
import { BrowserLive } from '$lib/browser/live.svelte';
import {
	addCommandCard,
	addQueued,
	addLocalUser,
	applySnapshot,
	commandCards,
	emptyModel,
	leadBusy,
	lastSeen,
	prependRows,
	reduce,
	takeToasts,
	withState,
	type Model,
	type Toast
} from './reduce';

const PAGE = 20;

/** How long a command that failed with the socket waits for the next one, to be sent again. */
const RESEND_MS = 60_000;

export interface SessionOptions {
	id: string;
	url?: string;
	factory?: SocketFactory;
	timers?: Timers;
	onToast?: (t: Toast) => void;
	/** The terminal's theme, when the session reports it (`get_theme`) or it changes (a `theme` frame). */
	onTheme?: (t: TerminalTheme) => void;
	/** The version the host announced when the socket opened (every connection, so a restart shows). */
	onHello?: (version: string) => void;
	/** Apply frames at once instead of once per tick (tests). */
	sync?: boolean;
}

export class Session {
	// Frames are applied to an immutable model; $state.raw keeps Svelte from proxying it deeply.
	model = $state.raw<Model>(emptyModel());
	status = $state<Status>('connecting');
	statusDetail = $state<string | undefined>(undefined);
	attached = $state.raw<AttachedRemote | null>(null);
	models = $state.raw<ModelRow[]>([]);
	/** Why the model list could not be read, shown in the picker instead of waiting forever. */
	modelsError = $state<string | null>(null);
	usage = $state.raw<AccountUsage[]>([]);
	roles = $state.raw<Roles | null>(null);
	commands = $state.raw<CommandRow[]>([]);
	files = $state.raw<string[] | null>(null);
	loadingEarlier = $state(false);
	/** Counts finished tool calls that write files: the Code tab's Changes list refreshes on it. */
	writes = $state(0);
	private writing = new SvelteMap<string, string>();
	/** Paths the agents' write and edit calls named, for a folder that is not in git. */
	written = $state.raw<string[]>([]);
	/** The agents' browser: its state, the live picture, and taking it over. */
	readonly browser: BrowserLive;

	readonly id: string;
	private client: RpcClient;
	private queue: AnyFrame[] = [];
	private tick: ReturnType<typeof setTimeout> | null = null;
	/** What numbers `model.lastAt`: the epoch of the attach it came from. */
	private epoch: string | undefined;
	/**
	 * The `request_id`s of input this page sent. The host does not echo input to its sender, except
	 * that a frame logged while the socket was down comes back with the resume. So: `pending` until
	 * the send is answered, then `local` once the page added the row itself, or `echoed` when the
	 * replayed frame came first. The second of the two is not shown, so the input is shown once.
	 */
	private sent = new SvelteMap<string, 'pending' | 'local' | 'echoed'>();
	private attachedOnce = false;
	private stopped = false;
	private stateTimer: ReturnType<typeof setTimeout> | null = null;
	private readonly o: SessionOptions;

	constructor(o: SessionOptions) {
		this.o = o;
		this.id = o.id;
		this.client = new RpcClient({
			url: o.url ?? wsUrl(o.id),
			since: () => {
				const at = this.model.lastAt;
				return at === null ? null : { at, epoch: this.epoch };
			},
			factory: o.factory,
			timers: o.timers,
			onFrame: (f) => this.push(f),
			onStatus: (s, d) => {
				this.status = s;
				this.statusDetail = d;
				if (s !== 'open') this.browser.detached();
			},
			onHello: o.onHello,
			onAttached: (a, resync) => void this.onAttached(a, resync)
		});
		this.browser = new BrowserLive((c) => this.client.send<BrowserState | null>(c));
	}

	get busy() {
		return leadBusy(this.model);
	}
	get state(): State | null {
		return this.model.state;
	}

	start() {
		this.client.connect();
	}
	stop() {
		this.stopped = true;
		if (this.tick) clearTimeout(this.tick);
		if (this.stateTimer) clearTimeout(this.stateTimer);
		this.client.close();
	}
	nudge() {
		this.client.nudge();
	}
	/** The page became visible: a phone may have suspended the socket. Check it, or replace it. */
	async resume() {
		if (this.status !== 'open') return this.client.nudge();
		await this.client.probe();
	}
	/** The user asked to connect now (the banner's button). */
	retryNow() {
		this.client.retryNow();
	}

	/** When a frame last arrived; the silent-turn note reads it. */
	lastFrameAt = $state(Date.now());
	/** Applies every queued frame now. */
	flush() {
		if (this.tick) clearTimeout(this.tick);
		this.tick = null;
		if (!this.queue.length) return;
		this.lastFrameAt = Date.now();
		let m = this.model;
		let sawEnd = false;
		let switched = false;
		for (const f of this.queue) {
			m = reduce(m, f);
			if (
				f.type === 'idle' ||
				f.type === 'failed' ||
				f.type === 'compaction' ||
				f.type === 'notice'
			)
				sawEnd = true;
			// Another profile is other models: the state and the role chains are read again.
			if (f.type === 'profile_changed') switched = true;
		}
		this.queue = [];
		const [m2, toasts] = takeToasts(m);
		this.model = m2;
		for (const t of toasts) this.o.onToast?.(t);
		if (sawEnd || switched) this.refreshStateSoon();
		if (switched && this.roles) void this.refreshRoles().catch(() => {});
	}

	private push(f: AnyFrame) {
		// Not part of the conversation: the terminal changed its theme. The frame carries the
		// palette for a dark background; ask again with this device's own background.
		if (f.type === 'theme') {
			void this.refreshTheme(f);
			return;
		}
		// Nor are these: a picture of the agents' browser and what it is doing. They are shown as they
		// come and never kept, so they do not wait for the tick of the transcript.
		if (f.type === 'browser_frame') return this.browser.onFrame(f);
		if (f.type === 'browser_state') return this.browser.onState(f);
		if (f.type === 'tool_start' && ['write', 'edit', 'patch'].includes(f.name as string))
			this.writing.set(
				f.call_id as string,
				JSON.stringify(writtenPaths(f.name as string, f.input, this.state?.cwd ?? ''))
			);
		if (f.type === 'tool_end' && this.writing.has(f.call_id as string)) {
			const paths: string[] = JSON.parse(this.writing.get(f.call_id as string) ?? '[]');
			this.writing.delete(f.call_id as string);
			const fresh = paths.filter((p) => !this.written.includes(p));
			if (fresh.length) this.written = [...this.written, ...fresh];
			this.writes++;
		}
		if (f.type === 'user_input' && typeof f.request_id === 'string') {
			const mine = this.sent.get(f.request_id);
			if (mine === 'local' || mine === 'echoed') return;
			if (mine === 'pending') this.sent.set(f.request_id, 'echoed');
		}
		this.queue.push(f);
		if (this.o.sync) return this.flush();
		this.tick ??= setTimeout(() => this.flush(), 33);
	}

	private async onAttached(a: AttachedRemote, resync: boolean) {
		const moved = this.attachedOnce && this.epoch !== (a.epoch ?? undefined);
		// A page that had seen no numbered frame has nothing it could have missed.
		const hadSince = this.model.lastAt !== null;
		this.attached = a;
		this.lastFrameAt = Date.now();
		this.epoch = a.epoch ?? undefined;
		this.browser.attached();
		// A reconnect that resumes from `since` keeps the transcript; anything else rebuilds it.
		if (resync) {
			this.rebuild(a, moved);
			if (this.attachedOnce && hadSince)
				this.o.onToast?.({
					id: 'resync',
					level: 'info',
					text: 'Some updates were missed while offline, so the conversation was reloaded.'
				});
		} else {
			this.flush();
			// `request_closed` is not logged: a request answered while the page was away is gone from
			// the snapshot's `pending`, and the ones that still wait are sent again after this answer.
			const waiting = (a.snapshot as { pending?: string[] } | undefined)?.pending;
			if (waiting && this.model.requests.some((r) => !waiting.includes(r.id)))
				this.model = {
					...this.model,
					requests: this.model.requests.filter((r) => waiting.includes(r.id))
				};
		}
		this.attachedOnce = true;
		await Promise.allSettled([
			this.refreshState(),
			this.refreshModels(),
			this.refreshUsage(),
			this.refreshTheme()
		]);
	}
	/** The transcript from a snapshot; what slash commands showed is local, so it is carried over. */
	private rebuild(a: AttachedRemote, newEpoch: boolean) {
		// Frames already queued need no care: the reducer drops those the snapshot holds (`at` is
		// not newer than `lastAt`), and the frames that follow the attach response are queued too.
		// Under another epoch they were numbered by another log, so they are dropped.
		if (newEpoch) this.queue = [];
		const cards = commandCards(this.model);
		const m = applySnapshot({ ...this.model, lastAt: lastSeen(a) }, a.snapshot, PAGE);
		this.model = cards.length ? { ...m, items: [...m.items, ...cards] } : m;
	}
	/** Reads the conversation again, after a command moved it (a fork, a rewind, another branch). */
	async reload() {
		try {
			// `replay: none`: the snapshot is the truth, nothing already shown is sent again.
			const a = await this.client.send<AttachedRemote>({ type: 'attach', replay: 'none' });
			this.attached = a;
			this.epoch = a.epoch ?? this.epoch;
			const waiting = [...((a.snapshot as { pending?: string[] } | undefined)?.pending ?? [])];
			const requests = this.model.requests.filter((r) => waiting.includes(r.id));
			this.model = {
				...applySnapshot({ ...this.model, lastAt: lastSeen(a) }, a.snapshot, PAGE),
				requests
			};
		} catch {
			this.model = { ...this.model, lastAt: null };
			this.client.reset();
			return;
		}
		await this.refreshState().catch(() => {});
	}
	/** Shows text in the transcript as the answer of a slash command. */
	showCard(name: string, args: string, text: string) {
		this.model = addCommandCard(this.model, name, args, text);
	}

	// --- queries ---------------------------------------------------------------------------

	async refreshState() {
		const state = await this.client.send<State>({ type: 'get_state' });
		this.model = withState(this.model, state);
	}
	private refreshStateSoon() {
		if (this.stateTimer) return;
		this.stateTimer = setTimeout(() => {
			this.stateTimer = null;
			void this.refreshState().catch(() => {});
		}, 400);
	}
	async refreshModels() {
		if (this.models.length) return;
		try {
			this.models = await this.client.send<ModelRow[]>({ type: 'list_models' });
			this.modelsError = null;
		} catch (e) {
			this.modelsError = e instanceof Error ? e.message : String(e);
		}
	}
	async refreshUsage() {
		this.usage = await this.client.send<AccountUsage[]>({ type: 'get_usage' });
	}
	async refreshRoles() {
		this.roles = await this.client.send<Roles>({ type: 'list_roles' });
	}
	/** Resolves once the socket is attached, or false when it is not within `ms`. */
	async whenOpen(ms = 10_000): Promise<boolean> {
		const until = performance.now() + ms;
		while (this.status !== 'open') {
			if (
				performance.now() > until ||
				this.stopped ||
				this.status === 'ended' ||
				this.status === 'missing' ||
				this.status === 'closed' ||
				this.status === 'unauthorized'
			)
				return false;
			await new Promise((r) => setTimeout(r, 50));
		}
		return true;
	}
	async loadCommands() {
		if (this.commands.length) return;
		// A line typed the moment the page opened comes before the socket is attached.
		if (!(await this.whenOpen())) throw new Error('The session is not connected.');
		this.commands = await this.client.send<CommandRow[]>({ type: 'list_commands' });
	}

	/**
	 * Asks for the terminal's theme with this device's background, so that a theme that follows
	 * the terminal takes the matching palette. A device that may not ask keeps `fallback` (the
	 * frame that made it ask) or else the built-in theme.
	 */
	async refreshTheme(fallback?: TerminalTheme) {
		const light =
			typeof matchMedia === 'function'
				? matchMedia('(prefers-color-scheme: light)').matches
				: undefined;
		try {
			this.o.onTheme?.(
				await this.client.send<TerminalTheme>({
					type: 'get_theme',
					...(light === undefined ? {} : { light })
				})
			);
		} catch {
			if (fallback) this.o.onTheme?.(fallback);
		}
	}
	/** Runs a slash command; what it shows becomes a card in the transcript. */
	async runCommand(name: string, args = ''): Promise<CommandResult> {
		const r = (await this.client.send<CommandResult | null>({
			type: 'run_command',
			name,
			args
		})) ?? { outcome: 'done' };
		if (r.outcome === 'show' && r.text) this.model = addCommandCard(this.model, name, args, r.text);
		return r;
	}

	// --- the session itself ---------------------------------------------------------------

	compact(instructions?: string) {
		return this.client.send({ type: 'compact', instructions: instructions?.trim() || null });
	}
	retry() {
		return this.client.send({ type: 'retry' });
	}
	async setName(name: string) {
		await this.client.send({ type: 'set_name', name });
		await this.refreshState().catch(() => {});
	}
	/** Continues in a copy of the session, cut at `entryId` when it is given. */
	async fork(entryId?: string) {
		await this.client.send({ type: 'fork_session', entry_id: entryId ?? null });
		await this.reload();
	}
	/** Has the model write a brief and continues in a new session that starts from it. */
	async handoff(focus?: string) {
		const from = this.state?.session_id ?? null;
		let r: { session_id: string; from: string };
		try {
			r = await this.client.send<{ session_id: string; from: string }>({
				type: 'handoff',
				focus: focus || null
			});
		} catch (e) {
			// The socket went away while the brief was written (a phone woke up), but the host carries
			// on. When it is back, the session it holds tells whether the hand-off happened.
			if (!(e instanceof CommandError) || e.code !== DISCONNECTED || !from) throw e;
			if (!(await this.whenOpen(30_000))) throw e;
			const state = await this.client.send<State>({ type: 'get_state' }).catch(() => null);
			if (!state || state.session_id === from) throw e;
			r = { session_id: state.session_id, from };
		}
		await this.reload();
		return r;
	}
	async newSession() {
		await this.client.send({ type: 'new_session' });
		await this.reload();
	}
	exportTo(format?: 'markdown' | 'html' | 'jsonl') {
		return this.client.send<{ path: string }>({ type: 'export', format: format ?? null });
	}
	/** A question on the side; the answer is shown as a card and never joins the conversation. */
	async btw(question: string) {
		const r = await this.client.send<{ answer: string; model?: string }>({
			type: 'btw',
			question
		});
		this.model = addCommandCard(this.model, 'btw', question, r?.answer ?? '');
		return r;
	}
	tree() {
		return this.client.send<TreeEntry[]>({ type: 'get_tree' });
	}
	async rewind(entryId: string, what: 'both' | 'code' | 'conversation' = 'both') {
		await this.client.send({ type: 'rewind', entry_id: entryId, what });
		await this.reload();
	}
	/** Goes back to before a prompt, so that it can be sent again in other words. */
	async backBefore(entryId: string) {
		await this.client.send({ type: 'set_leaf', entry_id: entryId, before: true });
		await this.reload();
	}
	/** Ends the session; `now` stops the lead first. */
	end(now = false) {
		return this.client.send({ type: 'stop', now });
	}
	async setRole(role: string, chain: string[] | null, save: 'session' | 'home' | 'project') {
		this.roles = await this.client.send<Roles>({ type: 'set_role', role, chain, save });
		await this.refreshState().catch(() => {});
	}
	/** Moves the session to a profile: every role it sets changes at once. The answer is the new state. */
	async setProfile(name: string) {
		const state = await this.client.send<State>({ type: 'set_profile', name });
		if (state) this.model = withState(this.model, state);
		else await this.refreshState().catch(() => {});
		// The role chains the model picker lists are the profile's now.
		if (this.roles) void this.refreshRoles().catch(() => {});
	}
	/** Writes the roles as they stand as a profile of the configuration; it needs full access. */
	async saveProfile(name: string) {
		const state = await this.client.send<State>({ type: 'save_profile', name });
		if (state) this.model = withState(this.model, state);
		else await this.refreshState().catch(() => {});
	}
	listTree(path?: string) {
		return this.client.send<TreeList>({ type: 'list_tree', path: path || null });
	}
	readFile(path: string, offset: number, len?: number, summary = false) {
		return this.client.send<FileRange>({
			type: 'read_file',
			path,
			offset,
			len: len ?? null,
			summary: summary || null
		});
	}
	/** A range of the whole text of a tool call the server cut for the page. */
	toolOutput(callId: string, offset: number, agent?: string) {
		return this.client.send<ToolOutputRange>({
			type: 'get_tool_output',
			call_id: callId,
			agent: agent && agent !== 'lead' ? agent : null,
			offset
		});
	}
	/** Replaces a file's text; refused with `conflict` when it changed since `base` (its sha256). */
	writeFile(path: string, text: string, base: string) {
		return this.client.send<FileWritten>({ type: 'write_file', path, text, base_sha256: base });
	}
	findFiles(query: string, limit = 50) {
		return this.client.send<FoundFiles>({ type: 'find_files', query, limit });
	}
	searchText(query: string, regex: boolean, caseSensitive: boolean) {
		return this.client.send<TextHits>({
			type: 'search_text',
			query,
			regex,
			case: caseSensitive
		});
	}
	sessionDiff(path?: string) {
		return this.client.send<SessionChanges>({ type: 'session_diff', path: path ?? null });
	}
	gitStatus() {
		return this.client.send<GitStatus>({ type: 'git_status' });
	}
	gitLog(from?: string, skip?: number, limit = 50) {
		return this.client.send<GitLog>({
			type: 'git_log',
			limit,
			from: from ?? null,
			skip: skip ?? null
		});
	}
	gitStage(paths: string[]) {
		return this.client.send<GitDone>({ type: 'git_stage', paths, confirm: true });
	}
	gitUnstage(paths: string[]) {
		return this.client.send<GitDone>({ type: 'git_unstage', paths, confirm: true });
	}
	gitDiscard(paths: string[], untracked: boolean) {
		return this.client.send<GitDone>({ type: 'git_discard', paths, untracked, confirm: true });
	}
	gitCommit(message: string, amend: boolean) {
		return this.client.send<GitCommitted>({ type: 'git_commit', message, amend, confirm: true });
	}
	gitShow(commit: string, path?: string) {
		return this.client.send<GitCommitDetail>({ type: 'git_show', commit, path: path ?? null });
	}

	async loadFiles() {
		if (this.files) return;
		this.files = await this.client.send<string[]>({ type: 'list_files' });
	}

	async loadEarlier() {
		const h = this.model.history;
		if (this.loadingEarlier || !h.more || !h.earliest) return;
		this.loadingEarlier = true;
		try {
			const rows = await this.client.send<Row[]>({
				type: 'get_messages',
				before: h.earliest,
				limit: PAGE
			});
			this.model = prependRows(this.model, rows, PAGE);
		} finally {
			this.loadingEarlier = false;
		}
	}

	async agentHistory(agent: string): Promise<Row[]> {
		// A page opened on an agent's address asks before the socket is attached.
		if (!(await this.whenOpen())) throw new Error('Not connected');
		return this.client.send<Row[]>({
			type: 'get_agent_messages',
			agent,
			limit: 40
		});
	}

	// --- commands --------------------------------------------------------------------------

	send<T = unknown>(c: Command) {
		return this.client.send<T>(c);
	}

	/**
	 * Sends a command that must reach the host once. When the socket goes away the host may or may
	 * not have taken it: it is sent again, with the same `request_id`, once the page is back, and
	 * the host takes a repeat once.
	 */
	private async sendOnce<T>(c: Command & { request_id?: string | null }): Promise<T> {
		const id = c.request_id;
		if (id) {
			this.sent.set(id, 'pending');
			// A page open for days sends many; the ones that matter are the last few.
			if (this.sent.size > 256) this.sent.delete(this.sent.keys().next().value as string);
		}
		try {
			return await this.client.send<T>(c);
		} catch (e) {
			if (!(e instanceof CommandError) || e.code !== DISCONNECTED) throw e;
			if (!(await this.whenOpen(RESEND_MS))) throw e;
			// Only a host that numbers its frames (it says an `epoch`) takes a repeated steer or
			// follow-up once; an older one dedupes a prompt only.
			if (c.type !== 'prompt' && this.epoch === undefined) throw e;
			return await this.client.send<T>(c);
		}
	}
	/**
	 * Whether the page shows what it sent as `id` itself: not when the host's replay showed it, nor
	 * when the host answers that it had the prompt before (after a rebuild the snapshot holds it).
	 */
	private showLocally(id: string, answer?: { duplicate?: boolean } | null): boolean {
		if (answer?.duplicate || this.sent.get(id) === 'echoed') return false;
		this.sent.set(id, 'local');
		return true;
	}

	async prompt(text: string, images: Image[] = []) {
		const via = this.busy ? 'steer' : 'prompt';
		const request_id = newId();
		const answer = await this.sendOnce<{ duplicate?: boolean } | null>(
			this.busy
				? { type: 'steer', text, images, request_id }
				: { type: 'prompt', text, images, request_id }
		);
		if (!this.showLocally(request_id, answer)) return;
		this.model = addLocalUser(
			{ ...this.model, runs: { ...this.model.runs, lead: { busy: true } } },
			text,
			via,
			images.length,
			'lead',
			images.map((im) => `data:${im.mime};base64,${im.data}`)
		);
	}
	async followUp(text: string) {
		const request_id = newId();
		await this.sendOnce({ type: 'follow_up', text, request_id });
		if (!this.showLocally(request_id)) return;
		// Frames that arrived while it was sent are applied first, so that a queue frame among them does not drop it.
		this.flush();
		// It waits in the queue above the message box; the run that takes it up makes it a message.
		this.model = addQueued(this.model, 'follow_up', text, request_id);
	}
	/** Changes a queued message; the host says the new queue to every client, this one too. */
	queueEdit(id: string, text: string) {
		return this.client.send({ type: 'queue_edit', entry: id, text });
	}
	queueRemove(id: string) {
		return this.client.send({ type: 'queue_remove', entry: id });
	}
	/** `to` counts the messages that wait for the agent to be done; 0 goes next. */
	queueMove(id: string, to: number) {
		return this.client.send({ type: 'queue_move', entry: id, to });
	}
	queueSendNow(id: string) {
		return this.client.send({ type: 'queue_send_now', entry: id });
	}
	/** Always a new prompt, whatever the page believes about the run (edit and resend). */
	async promptNow(text: string) {
		const request_id = newId();
		const answer = await this.sendOnce<{ duplicate?: boolean } | null>({
			type: 'prompt',
			text,
			images: [],
			request_id
		});
		if (!this.showLocally(request_id, answer)) return;
		this.model = addLocalUser(
			{ ...this.model, runs: { ...this.model.runs, lead: { busy: true } } },
			text,
			'prompt',
			0
		);
	}
	/** `@name text`. False when `name` is neither an agent nor a definition: the caller sends a prompt. */
	async mention(name: string, text: string): Promise<boolean> {
		const r = await this.client.send<{ agent: string } | null>({
			type: 'agent_mention',
			name,
			text
		});
		if (r === null) return false;
		this.model = addLocalUser(this.model, `@${name} ${text}`, 'prompt', 0);
		return true;
	}
	abort() {
		return this.client.send({ type: 'abort' });
	}

	async approve(requestId: string, decision: Decision, feedback?: string) {
		await this.client.send({
			type: 'approval_response',
			request_id: requestId,
			decision,
			feedback
		});
		this.closeRequest(requestId);
	}
	async answer(requestId: string, value: unknown) {
		await this.client.send({
			type: 'ui_response',
			request_id: requestId,
			value
		});
		this.closeRequest(requestId);
	}
	private closeRequest(id: string) {
		this.model = { ...this.model, requests: this.model.requests.filter((r) => r.id !== id) };
	}

	async setModel(model: string) {
		await this.client.send({ type: 'set_model', chain: [model] });
		await this.refreshState();
	}
	async setMode(mode: string) {
		await this.client.send({ type: 'set_mode', mode });
		await this.refreshState();
	}
	async setThinking(level: string) {
		await this.client.send({ type: 'set_thinking', level });
		await this.refreshState();
	}
	async setAgent(agent: string) {
		await this.client.send({ type: 'set_agent', agent });
		await this.refreshState();
	}
	agentSend(to: string, message: string) {
		return this.client.send({ type: 'agent_send', to, message });
	}
	agentStop(agent: string) {
		return this.client.send({ type: 'agent_stop', agent });
	}
}

/** The paths a write, edit or patch call names, relative to the session's folder `cwd` where they lie inside it. */
function writtenPaths(tool: string, input: unknown, cwd: string): string[] {
	const i = (input ?? {}) as { path?: string; patch_text?: string };
	const raw =
		tool === 'patch'
			? (i.patch_text ?? '')
					.split('\n')
					.map(
						(l) => /^\*\*\* (?:Add File|Update File|Delete File|Move to): (.+)$/.exec(l.trim())?.[1]
					)
					.filter((p): p is string => !!p)
			: i.path
				? [i.path]
				: [];
	const root = cwd.replace(/\\/g, '/').replace(/\/$/, '');
	return raw.map((p) => {
		const q = p.trim().replace(/\\/g, '/');
		return root && q.toLowerCase().startsWith(root.toLowerCase() + '/')
			? q.slice(root.length + 1)
			: q;
	});
}
