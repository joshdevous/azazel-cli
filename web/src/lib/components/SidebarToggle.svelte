<script lang="ts">
	// The button at the left of a page's header: it folds the sidebar to its rail, or opens the
	// drawer at 768px and below. A folded sidebar has the button that brings it back on its rail.
	import * as Sidebar from '$lib/components/ui/sidebar';
	import { keyHint } from '$lib/keys.svelte';
	import { viewport } from '$lib/media.svelte';
	import Tip from './Tip.svelte';
	import PanelLeft from '@lucide/svelte/icons/panel-left';

	let { class: className = '' }: { class?: string } = $props();
	const sidebar = Sidebar.useSidebar();
</script>

{#if sidebar.isMobile}
	<Tip
		text="Open the sidebar"
		side="bottom"
		size={viewport.coarse ? 'icon-lg' : 'icon-sm'}
		class="text-muted-foreground {className}"
		aria-label="Open the sidebar"
		onclick={() => sidebar.toggle()}><PanelLeft /></Tip
	>
{:else if sidebar.state === 'expanded'}
	<Tip
		text="Hide the sidebar{keyHint('sidebar')}"
		side="bottom"
		class="text-muted-foreground {className}"
		aria-label="Hide the sidebar"
		aria-expanded="true"
		onclick={() => sidebar.toggle()}><PanelLeft /></Tip
	>
{/if}
