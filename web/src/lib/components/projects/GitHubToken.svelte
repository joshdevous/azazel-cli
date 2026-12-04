<script lang="ts">
	// Signing GitHub in on the server with a personal access token. The field is masked like the
	// key field of Settings > Providers, and is emptied as soon as the token is sent, taken or not:
	// the page never shows it back and keeps no copy.
	import { api, type GitHubState } from '$lib/api';
	import { Button } from '$lib/components/ui/button';
	import { Input } from '$lib/components/ui/input';
	import { viewport } from '$lib/media.svelte';
	import ExternalLink from '@lucide/svelte/icons/external-link';

	let { onsignedin }: { onsignedin: (state: GitHubState) => void } = $props();

	let token = $state('');
	let busy = $state(false);
	let error = $state('');
	const size = $derived(viewport.coarse ? 'lg' : 'default');

	async function send() {
		const sent = token.trim();
		token = '';
		if (!sent || busy) return;
		busy = true;
		error = '';
		try {
			onsignedin(await api.githubSignIn(sent));
		} catch (e) {
			error = e instanceof Error ? e.message : String(e);
		} finally {
			busy = false;
		}
	}
</script>

<form
	class="flex flex-col gap-2"
	data-github-token
	onsubmit={(e) => {
		e.preventDefault();
		void send();
	}}
>
	<label for="github-token" class="text-sm font-medium">Personal access token</label>
	<div class="flex min-w-0 gap-2 max-sm:flex-col">
		<!-- Masked, but not a password field: a password manager neither offers to keep the token
		     nor fills the account's password into it. -->
		<Input
			id="github-token"
			type="text"
			class="min-w-0 sm:flex-1 font-mono text-xs [-webkit-text-security:disc] md:text-xs pointer-coarse:h-(--control-touch)"
			placeholder="github_pat_…"
			bind:value={token}
			autocomplete="off"
			autocapitalize="off"
			spellcheck="false"
			data-1p-ignore
			data-lpignore="true"
			aria-describedby="github-token-note"
		/>
		<Button type="submit" {size} disabled={busy || !token.trim()}>
			{busy ? 'Signing in…' : 'Sign in'}
		</Button>
	</div>
	<p
		id="github-token-note"
		class="text-(length:--text-label) leading-[1.125rem] text-muted-foreground"
	>
		A fine-grained token with Contents and Pull requests access is enough. It is kept by
		<code class="font-mono">gh</code> on the server and never shown back.
		<a
			class="inline-flex items-center gap-0.5 underline underline-offset-2 hover:text-foreground"
			href="https://github.com/settings/personal-access-tokens/new"
			target="_blank"
			rel="noopener noreferrer">Make one <ExternalLink class="size-3" /></a
		>
	</p>
	{#if error}
		<p class="text-sm text-destructive" role="alert">{error}</p>
	{/if}
</form>
