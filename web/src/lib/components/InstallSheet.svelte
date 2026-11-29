<script lang="ts">
	// Shown once on a phone that has not installed the page: how to put it on the home screen, said
	// for this browser. An installed page has its own window, no address bar and no bounce.
	import { onMount } from 'svelte';
	import Sheet from './Sheet.svelte';
	import { Button } from '$lib/components/ui/button';
	import { viewport } from '$lib/media.svelte';
	import {
		installKind,
		installSeen,
		installSteps,
		isStandalone,
		markInstallSeen,
		shouldOfferInstall
	} from '$lib/install';

	let open = $state(false);
	let steps = $state<string[]>([]);

	onMount(() => {
		if (
			!shouldOfferInstall({
				standalone: isStandalone(),
				coarse: viewport.coarse,
				seen: installSeen()
			})
		)
			return;
		steps = installSteps(installKind(navigator.userAgent, navigator.maxTouchPoints));
		open = true;
	});
	function close() {
		open = false;
		markInstallSeen();
	}
</script>

<Sheet {open} title="Keep azazel on your home screen" onclose={close} data-install-sheet>
	<p class="mb-3 text-sm text-muted-foreground">
		It opens like an app, in its own window, and a locked phone picks the session up where it was.
	</p>
	<ol class="grid list-decimal gap-1.5 pl-5 text-sm marker:text-muted-foreground">
		{#each steps as step (step)}<li>{step}</li>{/each}
	</ol>
	{#snippet footer()}
		<Button onclick={close}>Got it</Button>
	{/snippet}
</Sheet>
