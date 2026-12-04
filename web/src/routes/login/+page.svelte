<script lang="ts">
	// The sign-in page of `azazel serve` (docs/hosted.md): user and password, then the 6-digit code of
	// an authenticator app (or a recovery code) when the account has one. One card in the middle of
	// the window, as the Getting-In boards draw it.
	import { tabs } from '$lib/tabs.svelte';
	import { onMount, tick } from 'svelte';
	import { goto } from '$app/navigation';
	import { ApiError, api } from '$lib/api';
	import { app } from '$lib/app.svelte';
	import { landing, signIn, type SignIn } from '$lib/login';
	import GateCard from '$lib/components/GateCard.svelte';
	import { Button } from '$lib/components/ui/button';
	import { Input } from '$lib/components/ui/input';
	import * as InputOTP from '$lib/components/ui/input-otp';
	import * as Field from '$lib/components/ui/field';
	import * as Alert from '$lib/components/ui/alert';
	import { Spinner } from '$lib/components/ui/spinner';
	import ArrowLeft from '@lucide/svelte/icons/arrow-left';

	let user = $state('');
	let password = $state('');
	let code = $state('');
	let recovery = $state(false);
	let step = $state<'password' | 'code'>('password');
	let busy = $state(false);
	let result = $state<SignIn | null>(null);
	let noAccount = $state(false);
	let codeField = $state<HTMLInputElement | null>(null);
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

	async function submit(e?: SubmitEvent) {
		e?.preventDefault();
		if (busy || wait > 0) return;
		busy = true;
		result = await signIn(user, password, step === 'code' ? code : undefined, recovery);
		busy = false;
		if (result.kind === 'ok') {
			password = '';
			await go();
		} else if (result.kind === 'totp') {
			step = 'code';
			result = null;
			await focusCode();
		} else if (result.kind === 'no-account') noAccount = true;
		else if (result.kind === 'limited') {
			now = Date.now();
			until = now + result.seconds * 1000;
		} else if (result.kind === 'wrong' && step === 'code') {
			result = {
				kind: 'wrong',
				message: recovery
					? 'That recovery code is wrong or was used already.'
					: 'That code is wrong or has expired.'
			};
			code = '';
			await focusCode();
		}
	}

	async function focusCode() {
		await tick();
		codeField?.focus();
	}

	async function switchCode() {
		recovery = !recovery;
		code = '';
		result = null;
		await focusCode();
	}

	function back() {
		step = 'password';
		code = '';
		recovery = false;
		result = null;
	}

	const failed = $derived(result?.kind === 'wrong' || result?.kind === 'error');
</script>

<svelte:head><title>Sign in · azazel</title></svelte:head>

<GateCard data-login>
	<form onsubmit={submit} class="flex flex-col gap-4" novalidate={step === 'code'}>
		<div class="flex flex-col gap-2">
			<h1 class="text-page font-semibold">{step === 'code' ? 'Enter your code' : 'Sign in'}</h1>
			{#if step === 'code'}
				<p class="text-base text-muted-foreground">
					{recovery
						? 'Type one of the recovery codes you saved when you turned two-step sign-in on.'
						: 'Type the 6-digit code from your authenticator app.'}
				</p>
			{/if}
		</div>
		{#if noAccount}
			<Alert.Root data-state="no-account">
				<Alert.Title>There is no account yet</Alert.Title>
				<Alert.Description>
					<p>
						Start the server with <code class="font-mono">AZAZEL_ADMIN_USER</code> and
						<code class="font-mono">AZAZEL_ADMIN_PASSWORD</code> (or
						<code class="font-mono">AZAZEL_ADMIN_PASSWORD_FILE</code>) set, then reload this page.
					</p>
				</Alert.Description>
			</Alert.Root>
		{/if}
		{#if step === 'password'}
			<Field.Field class="gap-1.5">
				<Field.Label for="login-user" class="font-normal text-muted-foreground"
					>User name</Field.Label
				>
				<Input
					id="login-user"
					name="user"
					autocomplete="username"
					autocapitalize="none"
					required
					bind:value={user}
				/>
			</Field.Field>
			<Field.Field class="gap-1.5">
				<Field.Label for="login-password" class="font-normal text-muted-foreground"
					>Password</Field.Label
				>
				<Input
					id="login-password"
					name="password"
					type="password"
					autocomplete="current-password"
					required
					bind:value={password}
				/>
			</Field.Field>
		{:else if recovery}
			<Field.Field class="gap-1.5">
				<Field.Label for="login-code" class="font-normal text-muted-foreground"
					>Recovery code</Field.Label
				>
				<Input
					id="login-code"
					name="recovery"
					autocomplete="off"
					autocapitalize="none"
					spellcheck={false}
					class="font-mono"
					aria-invalid={failed || undefined}
					bind:ref={codeField}
					bind:value={code}
				/>
			</Field.Field>
		{:else}
			<!-- One field drawn as six cells: a pasted or autofilled code fills them all. -->
			<InputOTP.Root
				inputId="login-code"
				name="totp"
				aria-label="Code"
				maxlength={6}
				pattern="^\d+$"
				pushPasswordManagerStrategy="none"
				bind:inputRef={codeField}
				bind:value={code}
			>
				{#snippet children({ cells })}
					<InputOTP.Group>
						{#each cells as cell, i (i)}
							<InputOTP.Slot {cell} aria-invalid={failed || undefined} />
						{/each}
					</InputOTP.Group>
				{/snippet}
			</InputOTP.Root>
		{/if}
		<Button
			type="submit"
			class="w-full font-semibold pointer-coarse:max-md:h-(--control-touch)"
			disabled={busy || wait > 0}
		>
			{#if busy}<Spinner />{/if}
			{step === 'code' ? 'Verify' : 'Sign in'}
		</Button>
		{#if step === 'code'}
			<div class="-my-1 flex items-center justify-between gap-2">
				<Button type="button" variant="ghost" class="-ml-3 text-muted-foreground" onclick={back}
					><ArrowLeft />Back</Button
				>
				<Button
					type="button"
					variant="ghost"
					class="-mr-3 text-muted-foreground"
					onclick={switchCode}
					>{recovery ? 'Use the app instead' : 'Use a recovery code instead'}</Button
				>
			</div>
		{/if}
		{#if wait > 0}
			<Alert.Root
				variant="destructive"
				role="alert"
				class="border-0 bg-destructive/10 px-3"
				data-state="limited"
			>
				<Alert.Description>Too many attempts. Try again in {waitText}.</Alert.Description>
			</Alert.Root>
		{:else if result?.kind === 'wrong' || result?.kind === 'error'}
			<Alert.Root
				variant="destructive"
				role="alert"
				class="border-0 bg-destructive/10 px-3"
				data-state="wrong"
			>
				<Alert.Description>{result.message}</Alert.Description>
			</Alert.Root>
		{/if}
	</form>
</GateCard>
