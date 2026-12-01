<script lang="ts">
	// Quick open: type part of a file name, pick one, Enter. The server ranks the matches.
	import type { Session } from '$lib/session/session.svelte';
	import * as Command from '$lib/components/ui/command';
	import FileText from '@lucide/svelte/icons/file-text';

	let {
		session,
		open = $bindable(false),
		onopen
	}: { session: Session; open: boolean; onopen: (path: string) => void } = $props();

	let query = $state('');
	let files = $state.raw<string[]>([]);
	let error = $state<string | null>(null);
	let asked = 0;

	$effect(() => {
		if (!open) return;
		const q = query;
		const mine = ++asked;
		const t = setTimeout(
			() =>
				session.findFiles(q).then(
					(r) => {
						if (mine !== asked) return;
						files = r.files;
						error = null;
					},
					(e) => {
						if (mine === asked) error = e instanceof Error ? e.message : String(e);
					}
				),
			q ? 120 : 0
		);
		return () => clearTimeout(t);
	});
	$effect(() => {
		if (open) query = '';
	});
</script>

<Command.Dialog
	bind:open
	shouldFilter={false}
	title="Open a file"
	description="Find a file in the session's folder by name"
	class="top-[calc(var(--shell-h)*0.12)] sm:max-w-xl"
>
	<Command.Input placeholder="Open a file…" aria-label="Open a file" bind:value={query} />
	<Command.List class="scroll-thin max-h-[min(24rem,calc(var(--shell-h)*0.56))]" aria-label="Files">
		{#if error}
			<p class="px-3 py-6 text-center text-sm text-destructive" role="alert">{error}</p>
		{:else if !files.length && query.trim()}
			<p class="px-3 py-6 text-center text-sm text-muted-foreground" role="status">
				No file matches “{query.trim()}”.
			</p>
		{/if}
		{#each files as f (f)}
			<Command.Item
				value="file:{f}"
				onSelect={() => {
					open = false;
					onopen(f);
				}}
			>
				<FileText />
				<span class="min-w-0 flex-1 truncate font-mono text-xs" data-row-text>{f}</span>
			</Command.Item>
		{/each}
	</Command.List>
</Command.Dialog>
