<script lang="ts">
	// Where a change is kept: this session, every session (home), or this project.
	import * as NativeSelect from '$lib/components/ui/native-select';
	import { Label } from '$lib/components/ui/label';
	import { app } from '$lib/app.svelte';
	import type { SaveTo } from '$lib/protocol';

	let {
		value = $bindable(),
		project = true,
		bare = false
	}: {
		value: SaveTo;
		project?: boolean;
		/** Only the select: the row it stands in names it. */
		bare?: boolean;
	} = $props();
	const uid = $props.id();
</script>

<!-- The select is as wide as its longest option ("Every session (needs full access)"), which a
     phone has no room for beside a heading: it gives way, the label does not. -->
<div class="flex min-w-0 items-center gap-2">
	{#if !bare}
		<Label
			for="{uid}-scope"
			class="shrink-0 text-(length:--text-label) font-normal text-muted-foreground">Save for</Label
		>
	{/if}
	<NativeSelect.Root
		id="{uid}-scope"
		size="sm"
		bind:value
		class="min-w-0"
		aria-label="Where a change is saved"
	>
		<NativeSelect.Option value="session">This session</NativeSelect.Option>
		<NativeSelect.Option value="home" disabled={!app.fullAccess}
			>Every session{app.fullAccess ? '' : ' (needs full access)'}</NativeSelect.Option
		>
		<NativeSelect.Option value="project" disabled={!app.fullAccess || !project}
			>This project{app.fullAccess ? '' : ' (needs full access)'}</NativeSelect.Option
		>
	</NativeSelect.Root>
</div>
