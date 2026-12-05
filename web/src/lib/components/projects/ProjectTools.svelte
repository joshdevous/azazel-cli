<script lang="ts">
	// A project's terminal or its files (read-only), in a sheet over the Projects page. The panels
	// are the ones a session uses; loaded when first opened.
	import Sheet from '$lib/components/Sheet.svelte';

	let {
		kind,
		id,
		name,
		onclose
	}: { kind: 'terminal' | 'files'; id: string; name: string; onclose: () => void } = $props();
</script>

<Sheet
	open
	title={kind === 'terminal' ? `Terminal · ${name}` : `Files · ${name}`}
	subtitle={kind === 'terminal' ? 'A shell in the project folder' : 'Read-only'}
	{onclose}
	class="h-[min(calc(var(--shell-h)*0.82),48rem)] sm:max-w-3xl"
	data-project-tools={kind}
>
	<div class="h-[min(calc(var(--shell-h)*0.7),40rem)] min-h-64">
		{#if kind === 'terminal'}
			{#await import('$lib/components/TerminalPanel.svelte') then m}
				<m.default {id} project cwd={name} active />
			{/await}
		{:else}
			{#await import('$lib/components/CodePanel.svelte') then m}
				<m.default project={id} active />
			{/await}
		{/if}
	</div>
</Sheet>
