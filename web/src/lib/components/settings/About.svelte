<script lang="ts">
	import { app } from '$lib/app.svelte';
	import Brand from '../Brand.svelte';
	import Section from './Section.svelte';
	import Row from './Row.svelte';

	const rows = $derived<[string, string][]>([
		['Version', app.me?.version ?? 'unknown'],
		['Server', typeof location === 'undefined' ? '' : location.host],
		['Protocol', String(app.me?.protocol ?? '')],
		[
			'This device',
			app.fullAccess ? 'Full access' : app.canControl ? 'Full control' : 'Watch only'
		],
		[
			'Signed in until',
			app.me?.expires
				? new Date(app.me.expires).toLocaleString([], { dateStyle: 'medium', timeStyle: 'short' })
				: ''
		]
	]);
</script>

<div class="flex shrink-0 items-center gap-3 px-3">
	<Brand size={32} word={false} />
	<div class="min-w-0">
		<p class="text-base leading-5 font-medium">azazel</p>
		<p class="text-(length:--text-label) leading-[1.125rem] text-muted-foreground">
			A coding agent on your computer, driven from this browser.
		</p>
	</div>
</div>
<Section title="This install">
	{#each rows as [k, v] (k)}
		{#if v}
			<Row label={k}>
				<span
					class="num max-w-[60%] shrink-0 truncate font-mono text-(length:--text-label) text-secondary-foreground"
					data-about={k}>{v}</span
				>
			</Row>
		{/if}
	{/each}
</Section>
