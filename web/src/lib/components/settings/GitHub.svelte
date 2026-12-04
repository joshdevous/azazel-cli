<script lang="ts">
	// GitHub on `azazel serve`: the account `gh` is signed in as on the server, with Sign out, or a
	// masked token field to sign in. Cloning, pushing and pull requests use this account.
	import { untrack } from 'svelte';
	import { api, type GitHubState } from '$lib/api';
	import { toasts } from '$lib/toasts.svelte';
	import * as AlertDialog from '$lib/components/ui/alert-dialog';
	import { Button } from '$lib/components/ui/button';
	import GitHubToken from '$lib/components/projects/GitHubToken.svelte';
	import { Loaded } from './load.svelte';
	import Unavailable from './Unavailable.svelte';
	import Section from './Section.svelte';
	import Row from './Row.svelte';

	const account = new Loaded<GitHubState>(() => api.github());
	$effect(() => {
		untrack(() => void account.load());
	});
	let leaving = $state(false);

	async function leave() {
		leaving = false;
		try {
			await api.githubSignOut();
			toasts.push('GitHub: signed out.', 'success', 2500);
		} catch (e) {
			toasts.push(e instanceof Error ? e.message : String(e), 'error');
		}
		void account.load(true);
	}
</script>

<Section title="GitHub" foot="Cloning, pushing and pull requests on this server use this account.">
	{#if account.state !== 'ready'}
		<Unavailable of={account} what="GitHub" />
	{:else if account.data?.signed_in}
		<Row
			label="GitHub"
			hint={account.data.login ? `Signed in as ${account.data.login}` : 'Signed in'}
			orientation="responsive"
			data-github
		>
			<Button
				variant="outline"
				size="sm"
				class="pointer-coarse:h-(--control-touch)"
				aria-label="Sign out of GitHub"
				onclick={() => (leaving = true)}>Sign out</Button
			>
		</Row>
	{:else}
		<Row label="GitHub" hint="Not signed in" orientation="vertical" data-github>
			<GitHubToken
				onsignedin={(s) => {
					toasts.push(`GitHub: signed in${s.login ? ` as ${s.login}` : ''}.`, 'success', 2500);
					void account.load(true);
				}}
			/>
		</Row>
	{/if}
</Section>

<AlertDialog.Root open={leaving} onOpenChange={(v) => !v && (leaving = false)}>
	<AlertDialog.Content>
		<AlertDialog.Header>
			<AlertDialog.Title>Sign out of GitHub?</AlertDialog.Title>
			<AlertDialog.Description>
				The server forgets the token. Cloning, pushing and pull requests stop working until someone
				signs in again; sessions keep their work.
			</AlertDialog.Description>
		</AlertDialog.Header>
		<AlertDialog.Footer>
			<AlertDialog.Cancel>Cancel</AlertDialog.Cancel>
			<Button variant="destructive" onclick={leave}>Sign out</Button>
		</AlertDialog.Footer>
	</AlertDialog.Content>
</AlertDialog.Root>
