<script lang="ts">
	// Account security of `azazel serve`: change the password, see and end the signed-in sessions,
	// read the recent sign-in attempts.
	import { onMount } from 'svelte';
	import { goto } from '$app/navigation';
	import { api, ApiError, type AccountSession, type SignInRecord } from '$lib/api';
	import { app } from '$lib/app.svelte';
	import { ago } from '$lib/format';
	import { toasts } from '$lib/toasts.svelte';
	import { Button } from '$lib/components/ui/button';
	import { Badge } from '$lib/components/ui/badge';
	import { Input } from '$lib/components/ui/input';
	import * as Card from '$lib/components/ui/card';
	import * as Field from '$lib/components/ui/field';
	import * as Alert from '$lib/components/ui/alert';
	import * as AlertDialog from '$lib/components/ui/alert-dialog';
	import ArrowLeft from '@lucide/svelte/icons/arrow-left';

	let user = $state('');
	let sessions = $state<AccountSession[]>([]);
	let history = $state<SignInRecord[]>([]);
	let loadError = $state<string | null>(null);
	let old = $state('');
	let fresh = $state('');
	let again = $state('');
	let problem = $state<string | null>(null);
	let saving = $state(false);
	let confirmAll = $state(false);

	async function load() {
		try {
			const r = await api.accountSessions();
			sessions = r.sessions;
			history = r.history;
			loadError = null;
		} catch (e) {
			loadError = e instanceof Error ? e.message : String(e);
		}
	}
	onMount(() => {
		// A server without accounts has no security page.
		if (!app.accounts) return void goto('/', { replaceState: true });
		api.account().then(
			(a) => (user = a.user),
			() => {}
		);
		void load();
	});

	async function change(e: SubmitEvent) {
		e.preventDefault();
		problem = null;
		if (fresh !== again) {
			problem = 'The two new passwords differ.';
			return;
		}
		saving = true;
		try {
			await api.changePassword(old, fresh);
			old = fresh = again = '';
			toasts.push('Password changed. Every other session is signed out.', 'success');
			await load();
		} catch (e) {
			problem = e instanceof ApiError ? e.message : String(e);
		} finally {
			saving = false;
		}
	}

	async function revoke(s: AccountSession) {
		try {
			await api.revokeSession(s.id);
		} catch (e) {
			if (!(e instanceof ApiError && e.status === 404))
				return void toasts.push(e instanceof Error ? e.message : String(e), 'error');
		}
		if (s.current) await app.logout();
		else await load();
	}

	async function revokeAll() {
		confirmAll = false;
		try {
			await api.revokeAllSessions();
		} catch (e) {
			return void toasts.push(e instanceof Error ? e.message : String(e), 'error');
		}
		await app.logout();
	}

	const when = (t: string) =>
		new Date(t).toLocaleString([], { dateStyle: 'medium', timeStyle: 'short' });
</script>

<svelte:head><title>Security · azazel</title></svelte:head>

<div class="min-h-0 flex-1 overflow-y-auto p-4" data-security>
	<div class="mx-auto grid w-full max-w-2xl gap-4">
		<div class="flex items-center gap-2">
			<Button variant="ghost" size="icon" aria-label="Back to sessions" onclick={() => goto('/')}
				><ArrowLeft /></Button
			>
			<h1 class="text-lg font-medium">Security</h1>
			{#if user}<span class="text-sm text-muted-foreground">{user}</span>{/if}
		</div>

		<Card.Root>
			<form onsubmit={change}>
				<Card.Header>
					<Card.Title>Change password</Card.Title>
					<Card.Description>Every other session is signed out; this one stays.</Card.Description>
				</Card.Header>
				<Card.Content class="grid gap-4 py-4">
					{#if problem}
						<Alert.Root variant="destructive" role="alert"
							><Alert.Description>{problem}</Alert.Description></Alert.Root
						>
					{/if}
					<Field.Field>
						<Field.Label for="pw-old">Current password</Field.Label>
						<Input
							id="pw-old"
							type="password"
							autocomplete="current-password"
							required
							bind:value={old}
						/>
					</Field.Field>
					<Field.Field>
						<Field.Label for="pw-new">New password</Field.Label>
						<Input
							id="pw-new"
							type="password"
							autocomplete="new-password"
							required
							bind:value={fresh}
						/>
					</Field.Field>
					<Field.Field>
						<Field.Label for="pw-again">New password again</Field.Label>
						<Input
							id="pw-again"
							type="password"
							autocomplete="new-password"
							required
							bind:value={again}
						/>
					</Field.Field>
				</Card.Content>
				<Card.Footer>
					<Button type="submit" disabled={saving}>Change password</Button>
				</Card.Footer>
			</form>
		</Card.Root>

		<Card.Root>
			<Card.Header>
				<Card.Title>Signed-in sessions</Card.Title>
			</Card.Header>
			<Card.Content class="grid grid-cols-[minmax(0,1fr)] gap-2 py-4">
				{#if loadError}
					<Alert.Root variant="destructive" role="alert"
						><Alert.Description>{loadError}</Alert.Description></Alert.Root
					>
				{/if}
				<ul aria-label="Signed-in sessions" class="grid grid-cols-[minmax(0,1fr)] gap-2">
					{#each sessions as s (s.id)}
						<li class="flex items-center gap-3 border-b pb-2 last:border-b-0" data-session={s.id}>
							<div class="min-w-0 flex-1 text-sm">
								<div class="flex flex-wrap items-center gap-2">
									<span class="truncate">{s.agent || 'Unknown browser'}</span>
									{#if s.current}<Badge variant="secondary">this one</Badge>{/if}
								</div>
								<div class="truncate text-xs text-muted-foreground">
									{s.address} · last used {ago(s.last_used)} · until {when(s.expires)}
								</div>
							</div>
							<Button variant="outline" size="sm" onclick={() => revoke(s)}
								>{s.current ? 'Sign out' : 'Revoke'}</Button
							>
						</li>
					{/each}
				</ul>
			</Card.Content>
			<Card.Footer>
				<Button variant="destructive" onclick={() => (confirmAll = true)}>Sign everyone out…</Button
				>
			</Card.Footer>
		</Card.Root>

		{#if history.length}
			<Card.Root>
				<Card.Header><Card.Title>Recent sign-ins</Card.Title></Card.Header>
				<Card.Content class="py-4">
					<ul aria-label="Recent sign-ins" class="grid gap-2 text-sm">
						{#each history as h (h.at + h.address + h.why)}
							<li class="flex flex-wrap items-center gap-2">
								<Badge variant={h.ok ? 'secondary' : 'destructive'}>{h.ok ? 'ok' : 'failed'}</Badge>
								<span class="text-xs text-muted-foreground"
									>{when(h.at)} · {h.address}{h.ok || !h.why ? '' : ` · ${h.why}`}</span
								>
							</li>
						{/each}
					</ul>
				</Card.Content>
			</Card.Root>
		{/if}
	</div>
</div>

<AlertDialog.Root open={confirmAll} onOpenChange={(v) => !v && (confirmAll = false)}>
	<AlertDialog.Content>
		<AlertDialog.Header>
			<AlertDialog.Title>Sign everyone out?</AlertDialog.Title>
			<AlertDialog.Description>
				Every session ends, this one too. You will sign in again with your password.
			</AlertDialog.Description>
		</AlertDialog.Header>
		<AlertDialog.Footer>
			<AlertDialog.Cancel>Cancel</AlertDialog.Cancel>
			<Button variant="destructive" onclick={revokeAll}>Sign everyone out</Button>
		</AlertDialog.Footer>
	</AlertDialog.Content>
</AlertDialog.Root>
