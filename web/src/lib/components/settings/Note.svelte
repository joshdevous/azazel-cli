<script lang="ts">
	// A line of plain words inside a group, where its rows would be.
	import type { Snippet } from 'svelte';
	import { cn } from '$lib/utils';

	let {
		children,
		class: className,
		...rest
	}: {
		children: Snippet;
		class?: string;
		role?: 'status' | 'alert';
		[k: `data-${string}`]: string | boolean | undefined;
	} = $props();
</script>

<p
	class={cn(
		'px-4 py-3 text-(length:--text-label) leading-[1.125rem] text-muted-foreground',
		className
	)}
	{...rest}
>
	{@render children()}
</p>
