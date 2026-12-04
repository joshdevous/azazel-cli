<script lang="ts">
	// A usage window as a settings row: its name and when it resets, the share used at the right,
	// and a thin Progress under the text.
	import { Progress } from '$lib/components/ui/progress';
	import Row from './Row.svelte';

	let {
		label,
		value,
		figure,
		note = '',
		bad = false
	}: { label: string; value: number; figure?: string; note?: string; bad?: boolean } = $props();
	const pct = $derived(Math.max(0, Math.min(100, value)));
	// The fill: the accent, amber when it runs high, red when it is nearly full or refused.
	const fill = $derived(
		bad || pct > 85
			? '[&>[data-slot=progress-indicator]]:bg-destructive'
			: pct > 65
				? '[&>[data-slot=progress-indicator]]:bg-warning'
				: '[&>[data-slot=progress-indicator]]:bg-primary'
	);
</script>

<Row {label} hint={note || undefined}>
	{#snippet extra()}
		<Progress
			value={Math.round(pct)}
			max={100}
			aria-label="{label} used"
			class="mt-1.5 mb-1 h-1 {fill}"
		/>
	{/snippet}
	<span class="num shrink-0 text-(length:--text-label) text-muted-foreground"
		>{figure ?? `${Math.round(pct)}%`}</span
	>
</Row>
