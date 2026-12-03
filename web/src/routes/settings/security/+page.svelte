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

	// Two-step sign-in: off, setting up (secret and QR shown), or on.
	let totpOn = $state(false);
	let setup = $state<{ secret: string; uri: string; qr: boolean[][] } | null>(null);
	let totpCode = $state('');
	let totpPassword = $state('');
	let totpStopCode = $state('');
	let totpProblem = $state<string | null>(null);
	let recovery = $state<string[]>([]);
	let turningOff = $state(false);
	let starting = $state(false);

	// The server draws the code's modules; one path makes the whole image, so no library is loaded.
	const qrPath = (m: boolean[][]) =>
		m.flatMap((row, y) => row.map((d, x) => (d ? `M${x + 4},${y + 4}h1v1h-1z` : ''))).join('');

	async function totpAct(work: () => Promise<void>) {
		totpProblem = null;
		try {
			await work();
		} catch (e) {
			totpProblem = e instanceof ApiError ? e.message : String(e);
		}
	}
	const startTotp = (e: SubmitEvent) => {
		e.preventDefault();
		return totpAct(async () => {
			setup = await api.totpStart(totpPassword);
			totpPassword = '';
			totpCode = '';
			starting = false;
		});
	};
	const confirmTotp = (e: SubmitEvent) => {
		e.preventDefault();
		return totpAct(async () => {
			recovery = (await api.totpConfirm(totpCode)).recovery;
			setup = null;
			totpOn = true;
			totpCode = '';
		});
	};
	const stopTotp = (e: SubmitEvent) => {
		e.preventDefault();
		return totpAct(async () => {
			await api.totpStop(totpPassword, totpStopCode);
			totpPassword = totpStopCode = '';
			totpOn = turningOff = false;
			toasts.push('Two-step sign-in is off.', 'success');
		});
	};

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
			(a) => ((user = a.user), (totpOn = a.totp)),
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
		if (s.current) await app.signedOut();
		else await load();
	}

	async function revokeAll() {
		confirmAll = false;
		try {
			await api.revokeAllSessions();
		} catch (e) {
			return void toasts.push(e instanceof Error ? e.message : String(e), 'error');
		}
		await app.signedOut();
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
				<Card.Title>Two-step sign-in</Card.Title>
				<Card.Description>
					{totpOn
						? 'On: signing in asks for a code from your authenticator app.'
						: 'Ask for a code from an authenticator app as well as the password.'}
				</Card.Description>
			</Card.Header>
			<Card.Content class="grid gap-4 py-4" data-totp>
				{#if totpProblem}
					<Alert.Root variant="destructive" role="alert"
						><Alert.Description>{totpProblem}</Alert.Description></Alert.Root
					>
				{/if}
				{#if recovery.length}
					<Alert.Root>
						<Alert.Description>
							<p class="mb-2">
								Keep these recovery codes somewhere safe. Each works once, and they are not shown
								again.
							</p>
							<ul aria-label="Recovery codes" class="grid grid-cols-2 gap-1 font-mono text-sm">
								{#each recovery as c (c)}<li>{c}</li>{/each}
							</ul>
							<Button class="mt-3" size="sm" variant="outline" onclick={() => (recovery = [])}
								>I have saved them</Button
							>
						</Alert.Description>
					</Alert.Root>
				{/if}
				{#if setup}
					<form onsubmit={confirmTotp} class="grid gap-4">
						<svg
							viewBox="0 0 {setup.qr.length + 8} {setup.qr.length + 8}"
							class="size-48 rounded-md bg-white"
							role="img"
							aria-label="QR code for your authenticator app"
							shape-rendering="crispEdges"
						>
							<path d={qrPath(setup.qr)} fill="#000" />
						</svg>
						<p class="text-sm text-muted-foreground">
							Scan it, or type this key: <code class="break-all">{setup.secret}</code>
						</p>
						<Field.Field>
							<Field.Label for="totp-code">Code from the app</Field.Label>
							<Input
								id="totp-code"
								inputmode="numeric"
								autocomplete="one-time-code"
								required
								bind:value={totpCode}
							/>
						</Field.Field>
						<div class="flex gap-2">
							<Button type="submit">Turn on</Button>
							<Button type="button" variant="outline" onclick={() => (setup = null)}>Cancel</Button>
						</div>
					</form>
				{:else if totpOn}
					{#if turningOff}
						<form onsubmit={stopTotp} class="grid gap-4">
							<Field.Field>
								<Field.Label for="totp-pw">Password</Field.Label>
								<Input
									id="totp-pw"
									type="password"
									autocomplete="current-password"
									required
									bind:value={totpPassword}
								/>
							</Field.Field>
							<Field.Field>
								<Field.Label for="totp-stop-code">Code or recovery code</Field.Label>
								<Input
									id="totp-stop-code"
									autocomplete="one-time-code"
									required
									bind:value={totpStopCode}
								/>
							</Field.Field>
							<div class="flex gap-2">
								<Button type="submit" variant="destructive">Turn off</Button>
								<Button type="button" variant="outline" onclick={() => (turningOff = false)}
									>Cancel</Button
								>
							</div>
						</form>
					{:else}
						<div>
							<Button variant="outline" onclick={() => (turningOff = true)}>Turn off…</Button>
						</div>
					{/if}
				{:else if starting}
					<form onsubmit={startTotp} class="grid gap-4">
						<Field.Field>
							<Field.Label for="totp-start-pw">Password</Field.Label>
							<Input
								id="totp-start-pw"
								type="password"
								autocomplete="current-password"
								required
								bind:value={totpPassword}
							/>
						</Field.Field>
						<div class="flex gap-2">
							<Button type="submit">Continue</Button>
							<Button type="button" variant="outline" onclick={() => (starting = false)}
								>Cancel</Button
							>
						</div>
					</form>
				{:else}
					<div><Button onclick={() => (starting = true)}>Turn on…</Button></div>
				{/if}
			</Card.Content>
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
						{#each history as h, i (i)}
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
