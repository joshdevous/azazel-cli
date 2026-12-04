<script lang="ts">
	// "New folder": an empty folder in the workspaces, named under the rules the server checks.
	import { untrack } from 'svelte';
	import { api, type ProjectRow } from '$lib/api';
	import { folderNameProblem } from '$lib/projects';
	import { viewport } from '$lib/media.svelte';
	import Sheet from '$lib/components/Sheet.svelte';
	import { Button } from '$lib/components/ui/button';
	import { Input } from '$lib/components/ui/input';

	let {
		open,
		onclose,
		ondone
	}: { open: boolean; onclose: () => void; ondone: (project: ProjectRow) => void } = $props();

	let name = $state('');
	let error = $state('');
	let busy = $state(false);
	$effect(() => {
		if (open) untrack(() => (name = error = ''));
	});
	// Said once something is typed, so an empty field does not open with a complaint.
	const problem = $derived(name ? folderNameProblem(name) : null);

	async function make() {
		if (busy || !name || problem) return;
		busy = true;
		error = '';
		try {
			ondone(await api.makeFolder(name));
		} catch (e) {
			error = e instanceof Error ? e.message : String(e);
		} finally {
			busy = false;
		}
	}
</script>

<Sheet
	{open}
	title="New folder"
	subtitle="An empty project in the workspaces folder"
	onclose={busy ? undefined : onclose}
	dismissible={!busy}
	data-folder-sheet
>
	<form
		id="new-folder"
		class="flex flex-col gap-2 pt-1"
		onsubmit={(e) => {
			e.preventDefault();
			void make();
		}}
	>
		<label for="folder-name" class="text-sm font-medium">Name</label>
		<Input
			id="folder-name"
			class="pointer-coarse:h-(--control-touch)"
			bind:value={name}
			autocomplete="off"
			autocapitalize="off"
			spellcheck="false"
			placeholder="scratch"
			aria-invalid={problem || error ? 'true' : undefined}
			aria-describedby="folder-name-note"
		/>
		<p
			id="folder-name-note"
			class="text-(length:--text-label) {problem || error
				? 'text-destructive'
				: 'text-muted-foreground'}"
			role={problem || error ? 'alert' : undefined}
		>
			{error || problem || 'Letters, digits, spaces, -, _ and dots inside the name.'}
		</p>
	</form>
	{#snippet footer()}
		<Button
			type="submit"
			form="new-folder"
			size={viewport.coarse ? 'lg' : 'default'}
			class="sm:min-w-28"
			disabled={busy || !name || !!problem}>{busy ? 'Making…' : 'Make folder'}</Button
		>
	{/snippet}
</Sheet>
