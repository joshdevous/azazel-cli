<script lang="ts">
	// The small tag after a setting's name: where its value is saved, "this one", "in use".
	import type { Snippet } from 'svelte';
	import { Badge } from '$lib/components/ui/badge';
	import { cn } from '$lib/utils';

	let {
		children,
		class: className,
		title
	}: { children: Snippet; class?: string; title?: string } = $props();
</script>

<Badge variant="secondary" class={cn('font-normal', className)} {title}>
	{@render children()}
</Badge>
