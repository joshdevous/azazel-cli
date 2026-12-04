<script lang="ts">
	// Opens a dev server the agent started on the host (`/preview/{port}/`) in a new tab.
	import { Button } from '$lib/components/ui/button';
	import { Input } from '$lib/components/ui/input';
	import { viewport } from '$lib/media.svelte';
	import { cn } from '$lib/utils';

	// In the Panes drawer of a phone the field and its button are the 44px control.
	const touch = $derived(viewport.coarse && !viewport.wide);

	let port = $state('');
	const valid = $derived(/^\d{1,5}$/.test(port) && +port >= 1 && +port <= 65535);
	let error = $state('');
	async function open(e: SubmitEvent) {
		e.preventDefault();
		if (!valid) return;
		error = '';
		// Opened before the request, so that a popup blocker sees the click.
		const tab = window.open('about:blank', '_blank');
		if (tab) tab.opener = null;
		try {
			const res = await fetch('/api/preview', {
				method: 'POST',
				headers: { 'X-Azazel': '1', 'Content-Type': 'application/json' },
				body: JSON.stringify({ port: +port })
			});
			const body = (await res.json().catch(() => ({}))) as { url?: string; error?: string };
			if (!res.ok || !body.url) throw new Error(body.error ?? `${res.status} ${res.statusText}`);
			if (tab) tab.location.href = body.url;
			else window.open(body.url, '_blank', 'noopener');
		} catch (err) {
			tab?.close();
			error = err instanceof Error ? err.message : String(err);
		}
	}
</script>

<section aria-label="Preview" class="grid gap-3 p-4" data-preview>
	<h3 class="text-(length:--text-label) text-label">Preview</h3>
	<p class="text-sm text-muted-foreground">
		Open a server the agent started on this machine. Start it with a relative base (Vite: <code
			class="font-mono">--base ./</code
		>).
	</p>
	<form class="flex gap-1.5" onsubmit={open}>
		<Input
			bind:value={port}
			inputmode="numeric"
			placeholder="Port, e.g. 5173"
			aria-label="Port to preview"
			class={cn('num min-w-0 flex-1', touch && 'h-(--control-touch)')}
		/>
		<Button
			type="submit"
			variant="outline"
			size={touch ? 'lg' : 'default'}
			class="shrink-0 px-3"
			disabled={!valid}>Open</Button
		>
	</form>
	{#if error}<p role="alert" class="text-sm text-destructive">{error}</p>{/if}
</section>
