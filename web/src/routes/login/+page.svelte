<script lang="ts">
	import { tabs } from '$lib/tabs.svelte';
	// The sign-in page of `azazel serve` (docs/hosted.md): user and password, then the code of an
	// authenticator app when the account has one. One Card in the middle, as the pairing screen.
	import { onMount } from 'svelte';
	import { goto } from '$app/navigation';
	import { ApiError, api } from '$lib/api';
	import { app } from '$lib/app.svelte';
	import { landing, signIn, type SignIn } from '$lib/login';
	import Brand from '$lib/components/Brand.svelte';
	import { Button } from '$lib/components/ui/button';
	import { Input } from '$lib/components/ui/input';
	import { Switch } from '$lib/components/ui/switch';
	import { Label } from '$lib/components/ui/label';
	import * as Card from '$lib/components/ui/card';
	import * as Field from '$lib/components/ui/field';
	import * as Alert from '$lib/components/ui/alert';
	import { Spinner } from '$lib/components/ui/spinner';

	let user = $state('');
	let password = $state('');
	let code = $state('');
	let recovery = $state(false);
	let step = $state<'password' | 'code'>('password');
	let busy = $state(false);
	let result = $state<SignIn | null>(null);
	let noAccount = $state(false);
	// A deadline, not a counter: a throttled background tab still counts down right.
	let until = $state(0);
	let now = $state(Date.now());
	const wait = $derived(Math.max(0, Math.ceil((until - now) / 1000)));
	const waitText = $derived(
		wait >= 60
			? `${Math.ceil(wait / 60)} ${Math.ceil(wait / 60) === 1 ? 'minute' : 'minutes'}`
			: `${wait} ${wait === 1 ? 'second' : 'seconds'}`
	);

	onMount(() => {
		// Already signed in: go where the address says. A server without accounts has no sign-in page.
		api.account().then(
			() => void go(),
			() => {}
		);
		api.setup().then(
			(s) => (noAccount = !s.exists),
			(e) => {
				// Only a 404 means "no accounts here"; a server that is down must not bounce this page.
				if (e instanceof ApiError && e.status === 404) void goto('/', { replaceState: true });
			}
		);
		const tick = setInterval(() => (now = Date.now()), 1000);
		return () => clearInterval(tick);
	});

	async function go() {
		await app.init();
		if (app.auth === 'ok') tabs.announceAuth('in');
		if (app.auth === 'ok') await goto(landing(location.search), { replaceState: true });
		else
			result = {
				kind: 'error',
				message:
					app.auth === 'error' && app.error
						? app.error
						: 'Signed in, but this browser did not keep the session. Allow cookies and try again.'
			};
	}

	async function submit(e: SubmitEvent) {
		e.preventDefault();
		if (busy) return;
		busy = true;
		result = await signIn(user, password, step === 'code' ? code : undefined, recovery);
		busy = false;
		if (result.kind === 'ok') {
			password = '';
			await go();
		} else if (result.kind === 'totp') {
			step = 'code';
			result = null;
		} else if (result.kind === 'no-account') noAccount = true;
		else if (result.kind === 'limited') {
			now = Date.now();
			until = now + result.seconds * 1000;
		} else if (result.kind === 'wrong' && step === 'code') {
			result = { kind: 'wrong', message: 'That code is wrong or has expired.' };
		}
	}
</script>

<svelte:head><title>Sign in · azazel</title></svelte:head>

<div
	class="flex h-(--shell-h) overflow-y-auto bg-background p-4 pt-[max(1rem,env(safe-area-inset-top))]"
>
	<Card.Root class="m-auto w-full max-w-md" data-login>
		<form onsubmit={submit}>
			<Card.Header>
				<div class="mb-4"><Brand /></div>
				<Card.Title role="heading" aria-level={1} class="text-lg">Sign in</Card.Title>
				<Card.Description>
					{step === 'code'
						? 'Enter the code of your authenticator app.'
						: 'Sign in to the azazel server.'}
				</Card.Description>
			</Card.Header>
			<Card.Content class="grid gap-4 py-4">
				{#if noAccount}
					<Alert.Root data-state="no-account">
						<Alert.Title>There is no account yet</Alert.Title>
						<Alert.Description>
							Start the server with <code class="font-mono">AZAZEL_ADMIN_USER</code> and
							<code class="font-mono">AZAZEL_ADMIN_PASSWORD</code> (or
							<code class="font-mono">AZAZEL_ADMIN_PASSWORD_FILE</code>) set, then reload this page.
						</Alert.Description>
					</Alert.Root>
				{/if}
				{#if wait > 0}
					<Alert.Root variant="destructive" role="alert" data-state="limited">
						<Alert.Description>Too many attempts. Try again in {waitText}.</Alert.Description>
					</Alert.Root>
				{:else if result?.kind === 'wrong' || result?.kind === 'error'}
					<Alert.Root variant="destructive" role="alert" data-state="wrong">
						<Alert.Description>{result.message}</Alert.Description>
					</Alert.Root>
				{/if}
				{#if step === 'password'}
					<Field.Field>
						<Field.Label for="login-user">User name</Field.Label>
						<Input
							id="login-user"
							name="user"
							autocomplete="username"
							autocapitalize="none"
							required
							bind:value={user}
						/>
					</Field.Field>
					<Field.Field>
						<Field.Label for="login-password">Password</Field.Label>
						<Input
							id="login-password"
							name="password"
							type="password"
							autocomplete="current-password"
							required
							bind:value={password}
						/>
					</Field.Field>
				{:else}
					<Field.Field>
						<Field.Label for="login-code">{recovery ? 'Recovery code' : 'Code'}</Field.Label>
						<Input
							id="login-code"
							name={recovery ? 'recovery' : 'totp'}
							inputmode={recovery ? 'text' : 'numeric'}
							autocomplete="one-time-code"
							required
							bind:value={code}
						/>
						<div class="flex items-center gap-2">
							<Switch
								id="login-recovery"
								checked={recovery}
								onCheckedChange={(v) => {
									recovery = v;
									code = '';
								}}
							/>
							<Label for="login-recovery">Use a recovery code</Label>
						</div>
					</Field.Field>
				{/if}
			</Card.Content>
			<Card.Footer class="gap-2">
				<Button type="submit" class="flex-1" disabled={busy || wait > 0}>
					{#if busy}<Spinner />{/if}
					{step === 'code' ? 'Verify' : 'Sign in'}
				</Button>
				{#if step === 'code'}
					<Button
						type="button"
						variant="outline"
						onclick={() => {
							step = 'password';
							code = '';
							recovery = false;
							result = null;
						}}>Back</Button
					>
				{/if}
			</Card.Footer>
		</form>
	</Card.Root>
</div>
