<script lang="ts">
	// Opens a dev server the agent started on the host (`/preview/{port}/`) in a new tab.
	import { Button } from '$lib/components/ui/button';
	import { Input } from '$lib/components/ui/input';

	let port = $state('');
	const valid = $derived(/^\d{1,5}$/.test(port) && +port >= 1 && +port <= 65535);
	function open(e: SubmitEvent) {
		e.preventDefault();
		if (valid) window.open(`/preview/${+port}/`, '_blank', 'noopener');
	}
</script>

<section aria-label="Preview" class="grid gap-3 p-4" data-preview>
	<p class="text-sm text-muted-foreground">
		Open a server the agent started on this machine. Start it with the base path
		<code class="font-mono">/preview/&lt;port&gt;/</code> (Vite: <code class="font-mono">--base</code>).
	</p>
	<form class="flex gap-2" onsubmit={open}>
		<Input
			bind:value={port}
			inputmode="numeric"
			placeholder="Port, e.g. 5173"
			aria-label="Port to preview"
			class="flex-1"
		/>
		<Button type="submit" disabled={!valid}>Open</Button>
	</form>
</section>
