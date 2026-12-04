<script lang="ts">
	// "Trust this folder?": asked before a session starts in a folder nobody trusted, when the server
	// leaves the decision to the page (`azazel serve`). Escape and "Not now" start nothing.
	import * as AlertDialog from '$lib/components/ui/alert-dialog';
	import { trust } from '$lib/trust.svelte';
</script>

<AlertDialog.Root open={!!trust.asking} onOpenChange={(v) => !v && trust.answer(false)}>
	<AlertDialog.Content
		class="gap-3 p-4.5 text-sm leading-normal data-[size=default]:sm:max-w-md"
		data-trust-dialog
	>
		<AlertDialog.Title class="text-sm font-semibold">Trust this folder?</AlertDialog.Title>
		{#if trust.asking?.folder}
			<pre
				class="rounded-lg border bg-sunken px-3 py-2.5 font-mono text-(length:--text-label) break-all whitespace-pre-wrap">{trust
					.asking.folder}</pre>
		{/if}
		<AlertDialog.Description class="grid gap-3 text-left text-sm text-pretty text-foreground/80">
			<span>Trusting it lets this project's own settings apply for this session:</span>
			<ul class="grid list-disc gap-0.5 pl-5">
				<li>its hooks and permission rules</li>
				<li>its extensions, skills and MCP servers</li>
			</ul>
			<span class="text-muted-foreground"
				>Those settings can run commands on the computer. Without trust the session does not start.</span
			>
		</AlertDialog.Description>
		<div class="flex justify-end gap-1.5 max-sm:flex-col-reverse">
			<AlertDialog.Cancel class="px-3.5">Not now</AlertDialog.Cancel>
			<AlertDialog.Action class="px-3.5 font-semibold" onclick={() => trust.answer(true)}
				>Trust</AlertDialog.Action
			>
		</div>
	</AlertDialog.Content>
</AlertDialog.Root>
