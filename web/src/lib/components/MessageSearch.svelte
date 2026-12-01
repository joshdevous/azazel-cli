<script lang="ts">
	// Search across the text of every saved session. A hit opens its session at the message; going on
	// with a saved session needs a device that may start sessions, so others only read the hits.
	import { ui } from '$lib/ui.svelte';
	import { sessions } from '$lib/sessions.svelte';
	import { resume } from '$lib/resume.svelte';
	import { oneShot } from '$lib/rpc/oneshot';
	import { ago } from '$lib/format';
	import { homePath, titleOf } from '$lib/sidebar';
	import type { SessionHit } from '$lib/protocol';
	import Sheet from './Sheet.svelte';
	import * as InputGroup from '$lib/components/ui/input-group';
	import * as Item from '$lib/components/ui/item';
	import * as Alert from '$lib/components/ui/alert';
	import Search from '@lucide/svelte/icons/search';

	let query = $state('');
	let hits = $state.raw<SessionHit[]>([]);
	let error = $state<string | null>(null);
	let loading = $state(false);
	let done = $state('');
	let busy = $state<string | null>(null);
	let asked = 0;

	$effect(() => {
		if (!ui.messages) return;
		query = '';
		hits = [];
		done = '';
		error = null;
		void sessions.refresh();
	});

	async function run() {
		const q = query.trim();
		const mine = ++asked;
		if (!q) {
			hits = [];
			done = '';
			return;
		}
		// The search is a command of a session's socket: any running session carries it.
		const host = sessions.list[0];
		if (!host) {
			error = 'Start a session first: the search runs through one.';
			return;
		}
		loading = true;
		error = null;
		try {
			const r = await oneShot<SessionHit[]>(host.id, { type: 'search_sessions', query: q });
			if (mine !== asked) return;
			hits = r;
			done = q;
		} catch (e) {
			if (mine === asked) error = e instanceof Error ? e.message : String(e);
		} finally {
			if (mine === asked) loading = false;
		}
	}
	let timer: ReturnType<typeof setTimeout> | undefined;
	function typed() {
		clearTimeout(timer);
		timer = setTimeout(() => void run(), 300);
	}
	async function open(h: SessionHit) {
		if (busy) return;
		busy = h.entry_id;
		try {
			await resume.continueWith(h.session_id, h.entry_id);
			ui.messages = false;
		} catch (e) {
			error = e instanceof Error ? e.message : String(e);
		} finally {
			busy = null;
		}
	}
	const part = (h: SessionHit, from: number, to?: number) =>
		[...h.snippet].slice(from, to).join('');
</script>

<Sheet
	open={ui.messages}
	title="Search messages"
	subtitle="The text of every saved session"
	onclose={() => (ui.messages = false)}
>
	<div class="grid grid-cols-1 gap-3" data-message-search>
		<InputGroup.Root>
			<InputGroup.Addon><Search /></InputGroup.Addon>
			<InputGroup.Input
				placeholder="Search what was said"
				aria-label="Search what was said"
				autocomplete="off"
				spellcheck="false"
				bind:value={query}
				oninput={typed}
				onkeydown={(e) => {
					if (e.key === 'Enter') {
						clearTimeout(timer);
						void run();
					}
				}}
			/>
		</InputGroup.Root>
		{#if error}
			<Alert.Root variant="destructive" role="alert"
				><Alert.Description>{error}</Alert.Description></Alert.Root
			>
		{/if}
		{#if loading}<p class="px-1 text-sm text-muted-foreground" role="status">Searching…</p>{/if}
		{#if done && !loading && !error && !hits.length}
			<p class="px-1 text-sm text-muted-foreground" role="status">No message mentions “{done}”.</p>
		{/if}
		<ul class="-mx-2.5 grid grid-cols-1 gap-0.5" aria-label="Messages">
			{#each hits as h (h.session_id + h.entry_id)}
				<li>
					<Item.Root size="xs" class="w-full flex-nowrap text-left hover:bg-muted">
						{#snippet child({ props })}
							<button
								type="button"
								{...props}
								disabled={!!busy || !resume.available}
								title={resume.available ? undefined : 'This device cannot open saved sessions'}
								onclick={() => void open(h)}
							>
								<Item.Content class="min-w-0">
									<Item.Title class="w-full">
										<span class="min-w-0 flex-1 truncate" data-row-text
											>{titleOf({ name: h.name ?? null, cwd: h.cwd })}</span
										>
										<span class="shrink-0 text-xs font-normal text-muted-foreground"
											>{ago(h.updated)}</span
										>
									</Item.Title>
									<span class="line-clamp-2 w-full text-xs text-muted-foreground" data-hit-snippet
										>{h.role}: {part(h, 0, h.start)}<mark
											class="rounded-sm bg-warning/30 text-foreground"
											>{part(h, h.start, h.end)}</mark
										>{part(h, h.end)}</span
									>
									<span class="w-full truncate font-mono text-xs text-muted-foreground"
										>{homePath(h.cwd)}</span
									>
								</Item.Content>
							</button>
						{/snippet}
					</Item.Root>
				</li>
			{/each}
		</ul>
	</div>
</Sheet>
