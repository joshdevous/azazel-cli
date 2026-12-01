<script lang="ts">
	// Text search over the session's folder: results grouped by file, a click opens the file at the line.
	import type { Session } from '$lib/session/session.svelte';
	import type { TextHit } from '$lib/protocol';
	import * as InputGroup from '$lib/components/ui/input-group';
	import { Toggle } from '$lib/components/ui/toggle';
	import { Spinner } from '$lib/components/ui/spinner';
	import { around, byPath } from '$lib/search';
	import Search from '@lucide/svelte/icons/search';

	// The panel owns the query and the hits, so they survive opening a hit and coming back.
	let {
		session,
		onopen,
		kept
	}: {
		session: Session;
		onopen: (path: string, line: number) => void;
		kept: {
			query: string;
			regex: boolean;
			exact: boolean;
			hits: TextHit[];
			truncated: boolean;
			done: string;
		};
	} = $props();

	let error = $state<string | null>(null);
	let busy = $state(false);
	let asked = 0;

	async function run() {
		const q = kept.query;
		const mine = ++asked;
		if (!q.trim()) {
			kept.hits = [];
			kept.truncated = false;
			kept.done = '';
			error = null;
			busy = false;
			return;
		}
		busy = true;
		try {
			const r = await session.searchText(q, kept.regex, kept.exact);
			if (mine !== asked) return;
			kept.hits = r.hits;
			kept.truncated = r.truncated;
			error = null;
			kept.done = q;
		} catch (e) {
			if (mine !== asked) return;
			kept.hits = [];
			kept.truncated = false;
			kept.done = '';
			error = e instanceof Error ? e.message : String(e);
		} finally {
			if (mine === asked) busy = false;
		}
	}
	let timer: ReturnType<typeof setTimeout> | undefined;
	function typed() {
		clearTimeout(timer);
		timer = setTimeout(() => void run(), 250);
	}
	const groups = $derived(byPath(kept.hits));
</script>

<div data-code-search class="flex flex-col gap-2">
	<div class="flex items-center gap-1">
		<InputGroup.Root class="min-w-0 flex-1">
			<InputGroup.Addon><Search /></InputGroup.Addon>
			<InputGroup.Input
				placeholder="Search the files"
				aria-label="Search the files"
				autocomplete="off"
				spellcheck="false"
				bind:value={kept.query}
				oninput={typed}
				onkeydown={(e) => {
					if (e.key === 'Enter') {
						clearTimeout(timer);
						void run();
					}
				}}
			/>
		</InputGroup.Root>
		<Toggle
			size="sm"
			variant="outline"
			aria-label="Regular expression"
			bind:pressed={kept.regex}
			onPressedChange={() => void run()}>.*</Toggle
		>
		<Toggle
			size="sm"
			variant="outline"
			aria-label="Match case"
			bind:pressed={kept.exact}
			onPressedChange={() => void run()}>Aa</Toggle
		>
	</div>
	{#if busy}<p class="flex items-center gap-2 px-1 text-xs text-muted-foreground" role="status">
			<Spinner /> Searching…
		</p>{/if}
	{#if error}<p class="px-1 text-sm text-destructive" role="alert">{error}</p>{/if}
	{#if kept.done && !busy && !error && !kept.hits.length}
		<p class="px-1 text-sm text-muted-foreground" role="status">Nothing matches “{kept.done}”.</p>
	{/if}
	<ul class="flex flex-col gap-2" aria-label="Results">
		{#each groups as [path, list] (path)}
			<li>
				<p class="truncate px-1 font-mono text-xs text-muted-foreground" title={path}>{path}</p>
				<ul>
					{#each list as h (h.line + ':' + h.start)}
						<li>
							<button
								type="button"
								class="flex w-full items-baseline gap-2 rounded-md px-2 py-1 text-left font-mono text-xs hover:bg-accent"
								onclick={() => onopen(h.path, h.line)}
							>
								<span class="shrink-0 tabular-nums text-muted-foreground">{h.line}</span>
								<span class="min-w-0 flex-1 truncate" data-hit-text
									>{around(h.text, h.start, h.end)[0]}<mark
										class="rounded-sm bg-warning/30 text-foreground"
										>{around(h.text, h.start, h.end)[1]}</mark
									>{around(h.text, h.start, h.end)[2]}</span
								>
							</button>
						</li>
					{/each}
				</ul>
			</li>
		{/each}
	</ul>
	{#if kept.truncated}<p class="px-1 text-xs text-muted-foreground">
			More matches exist than are shown. Narrow the search.
		</p>{/if}
</div>
