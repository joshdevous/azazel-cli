<script lang="ts">
	// One setting: its name, a note and tags at the left, its control at the right, 60px tall above its rule.
	// `responsive` lets the control wrap under the text when the pane is narrow; `vertical` always
	// puts it underneath, for a control that needs the whole width.
	import type { Snippet } from 'svelte';
	import { Label } from '$lib/components/ui/label';
	import { cn } from '$lib/utils';

	let {
		label,
		hint,
		id,
		for: htmlFor,
		orientation = 'horizontal',
		mono = false,
		lead,
		badges,
		extra,
		children,
		class: className,
		...rest
	}: {
		label: string;
		hint?: string;
		/** The id of the name, for a control that is labelled by it. */
		id?: string;
		/** The id of the control the name is the label of. */
		for?: string;
		orientation?: 'horizontal' | 'vertical' | 'responsive';
		mono?: boolean;
		/** A mark before the name: a legend dot. */
		lead?: Snippet;
		/** Tags after the name. */
		badges?: Snippet;
		/** More lines under the note. */
		extra?: Snippet;
		children?: Snippet;
		class?: string;
		[k: `data-${string}`]: string | boolean | undefined;
	} = $props();

	const name = $derived(cn('min-w-0 wrap-anywhere', mono ? 'font-mono text-sm' : 'text-base'));
</script>

<div
	role="group"
	data-slot="settings-row"
	class={cn(
		'flex min-h-[3.8125rem] gap-x-3 gap-y-2 border-b py-1.5 pr-3 pl-4 last:border-b-0',
		orientation === 'vertical' ? 'flex-col justify-center py-3' : 'items-center',
		orientation === 'responsive' && 'flex-wrap',
		className
	)}
	{...rest}
>
	<div
		class={cn(
			'flex min-w-0 flex-col',
			orientation !== 'vertical' && 'flex-1',
			orientation === 'responsive' && 'basis-40'
		)}
	>
		<div class="flex min-w-0 flex-wrap items-center gap-x-2 gap-y-0.5">
			{@render lead?.()}
			{#if htmlFor}
				<Label for={htmlFor} {id} class={cn(name, 'leading-5 font-normal')}>{label}</Label>
			{:else}
				<span {id} class={cn(name, 'leading-5')}>{label}</span>
			{/if}
			{@render badges?.()}
		</div>
		{#if hint}
			<p class="text-(length:--text-label) leading-[1.125rem] text-muted-foreground">{hint}</p>
		{/if}
		{@render extra?.()}
	</div>
	{@render children?.()}
</div>
