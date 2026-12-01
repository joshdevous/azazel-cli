<script lang="ts">
	// Text search over the session's folder: results grouped by file, a click opens the file at the line.
	import type { Session } from '$lib/session/session.svelte';
	import type { TextHit } from '$lib/protocol';
	import * as InputGroup from '$lib/components/ui/input-group';
	import { Toggle } from '$lib/components/ui/toggle';
	import { Spinner } from '$lib/components/ui/spinner';
	import { SvelteMap } from 'svelte/reactivity';
	import Search from '@lucide/svelte/icons/search';

	let { session, onopen }: { session: Session; onopen: (path: string, line: number) => void } =
		$props();

	let query = $state('');
	let regex = $state(false);
	let exact = $state(false);
	let hits = $state.raw<TextHit[]>([]);
	let truncated = $state(false);
	let error = $state<string | null>(null);
	let busy = $state(false);
	let done = $state('');
	let asked = 0;

	async function run() {
		const q = query;
		const mine = ++asked;
		if (!q.trim()) {
			hits = [];
			done = '';
			error = null;
			return;
		}
		busy = true;
		try {
			const r = await session.searchText(q, regex, exact);
			if (mine !== asked) return;
			hits = r.hits;
			truncated = r.truncated;
			error = null;
			done = q;
		} catch (e) {
			if (mine !== asked) return;
			hits = [];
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
	const groups = $derived.by(() => {
		const by = new SvelteMap<string, TextHit[]>();
		for (const h of hits) by.set(h.path, [...(by.get(h.path) ?? []), h]);
		return [...by];
	});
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
		<Toggle
			size="sm"
			variant="outline"
			aria-label="Regular expression"
			bind:pressed={regex}
			onPressedChange={() => void run()}>.*</Toggle
		>
		<Toggle
			size="sm"
			variant="outline"
			aria-label="Match case"
			bind:pressed={exact}
			onPressedChange={() => void run()}>Aa</Toggle
		>
	</div>
	{#if busy}<p class="flex items-center gap-2 px-1 text-xs text-muted-foreground" role="status">
			<Spinner /> Searching…
		</p>{/if}
	{#if error}<p class="px-1 text-sm text-destructive" role="alert">{error}</p>{/if}
	{#if done && !busy && !error && !hits.length}
		<p class="px-1 text-sm text-muted-foreground" role="status">Nothing matches “{done}”.</p>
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
									>{[...h.text].slice(0, h.start).join('')}<mark
										class="rounded-sm bg-warning/30 text-foreground"
										>{[...h.text].slice(h.start, h.end).join('')}</mark
									>{[...h.text].slice(h.end).join('')}</span
								>
							</button>
						</li>
					{/each}
				</ul>
			</li>
		{/each}
	</ul>
	{#if truncated}<p class="px-1 text-xs text-muted-foreground">
			More matches exist than are shown. Narrow the search.
		</p>{/if}
</div>
