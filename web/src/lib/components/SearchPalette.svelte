<script lang="ts">
	// Search over the sessions, as the Command palette: type, arrows, Enter. With nothing typed it
	// also offers the two things people open it for besides a session.
	import { untrack } from 'svelte';
	import { goto } from '$app/navigation';
	import { ui } from '$lib/ui.svelte';
	import { sessions, STATE_LABEL } from '$lib/sessions.svelte';
	import { GROUPS, allActions, keyOf, search } from '$lib/actions';
	import { makeCtx } from '$lib/actionctx.svelte';
	import { keys } from '$lib/keys.svelte';
	import { isMac, keysOf } from '$lib/shortcuts';
	import { homePath, searchSessions, titleOf } from '$lib/sidebar';
	import * as Command from '$lib/components/ui/command';
	import StateDot from './StateDot.svelte';

	let query = $state('');
	const found = $derived(searchSessions(sessions.list, query).slice(0, 30));
	const mac = isMac(typeof navigator === 'undefined' ? '' : navigator.platform);
	// The sessions have their own section; the rest is the registry, for what this page can do now.
	const shown = $derived.by(() => {
		const c = makeCtx();
		const hits = search(
			allActions(c).filter(
				(a) => !a.id.startsWith('open:') && a.id !== 'palette' && (a.enabled?.(c) ?? true)
			),
			query
		);
		return GROUPS.map((group) => ({ group, items: hits.filter((a) => a.group === group) })).filter(
			(g) => g.items.length
		);
	});

	// Opening resets the query and reloads the list.
	$effect(() => {
		if (!ui.search) return;
		// Not tracked: the commands arriving must not clear what was typed meanwhile.
		untrack(() => {
			query = '';
			void sessions.refresh();
			void ui.session?.loadCommands().catch(() => {});
		});
	});

	function run(fn: () => void) {
		ui.search = false;
		fn();
	}
</script>

<!-- The sessions are filtered here (title, folder, state), so the Command does not filter again. -->
<Command.Dialog
	bind:open={ui.search}
	shouldFilter={false}
	title="Command palette"
	description="Find a session or run an action"
	class="top-[calc(var(--shell-h)*0.12)] sm:max-w-xl"
>
	<Command.Input
		placeholder="Search sessions and actions…"
		aria-label="Command palette"
		bind:value={query}
	/>
	<Command.List
		class="scroll-thin max-h-[min(24rem,calc(var(--shell-h)*0.56))]"
		aria-label="Results"
	>
		{#if found.length}
			<Command.Group heading="Sessions">
				{#each found as s (s.id)}
					<Command.Item
						value="session:{s.id}"
						onSelect={() => run(() => void goto(`/s/${encodeURIComponent(s.id)}`))}
					>
						<StateDot state={s.state} />
						<span class="min-w-0 flex-1 truncate" data-row-text>{titleOf(s)}</span>
						<span class="sr-only">{STATE_LABEL[s.state] ?? s.state}</span>
						<span class="max-w-[45%] shrink-0 truncate font-mono text-xs text-muted-foreground"
							>{homePath(s.cwd)}</span
						>
					</Command.Item>
				{/each}
			</Command.Group>
		{:else if !query.trim() ? false : !shown.length}
			<!-- Not Command.Empty: the list is filtered here, so the component cannot tell. -->
			<p class="px-3 py-6 text-center text-sm text-muted-foreground" role="status">
				Nothing matches “{query.trim()}”.
			</p>
		{/if}
		{#each shown as g, i (g.group)}
			{#if found.length || i > 0}<Command.Separator />{/if}
			<Command.Group heading={g.group}>
				{#each g.items as a (a.id)}
					<Command.Item value="action:{a.id}" onSelect={() => run(() => a.run(makeCtx()))}>
						<span class="min-w-0 flex-1 truncate" data-row-text>{a.title}</span>
						{#if keyOf(a, keys.map)}
							<Command.Shortcut class="tracking-normal"
								>{keysOf(keyOf(a, keys.map)!, mac).join(mac ? '' : '+')}</Command.Shortcut
							>
						{/if}
					</Command.Item>
				{/each}
			</Command.Group>
		{/each}
	</Command.List>
</Command.Dialog>
