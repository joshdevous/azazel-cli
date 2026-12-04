<script lang="ts">
	// The sidebar, on the shadcn Sidebar: the wordmark and the search, New chat / Needs you / Resume,
	// the sessions by project folder, and at the bottom what this device may do beside the way into
	// Settings. Folded it is a rail of the same actions as icons; at 768px and below it is a drawer.
	import { page } from '$app/state';
	import { app } from '$lib/app.svelte';
	import { ui } from '$lib/ui.svelte';
	import { viewport } from '$lib/media.svelte';
	import { newChat } from '$lib/newchat.svelte';
	import { resume } from '$lib/resume.svelte';
	import { sessions } from '$lib/sessions.svelte';
	import { inbox } from '$lib/attention';
	import { keyHint, keyLabel } from '$lib/keys.svelte';
	import * as Sidebar from '$lib/components/ui/sidebar';
	import Brand from './Brand.svelte';
	import Tip from './Tip.svelte';
	import SessionList from './SessionList.svelte';
	import PanelLeft from '@lucide/svelte/icons/panel-left';
	import Plus from '@lucide/svelte/icons/plus';
	import Inbox from '@lucide/svelte/icons/inbox';
	import Search from '@lucide/svelte/icons/search';
	import MessagesSquare from '@lucide/svelte/icons/messages-square';
	import History from '@lucide/svelte/icons/history';
	import Folders from '@lucide/svelte/icons/folders';
	import SlidersHorizontal from '@lucide/svelte/icons/sliders-horizontal';
	import ShieldAlert from '@lucide/svelte/icons/shield-alert';
	import ShieldCheck from '@lucide/svelte/icons/shield-check';
	import Eye from '@lucide/svelte/icons/eye';

	let { class: className }: { class?: string } = $props();

	const sidebar = Sidebar.useSidebar();
	ui.sidebar = sidebar;

	const current = $derived(page.params.id ?? null);
	const asking = $derived(inbox(sessions.list, sessions.unread).map((a) => a.session));
	const waiting = $derived(asking.length);
	const access = $derived(
		app.fullAccess ? 'Full access' : app.canControl ? 'Full control' : 'Watch only'
	);
	const folded = $derived(!sidebar.isMobile && sidebar.state === 'collapsed');
	const close = () => sidebar.setOpenMobile(false);
	const search = () => {
		close();
		ui.search = true;
	};
	const inInbox = $derived(page.url.pathname === '/inbox');
	const inProjects = $derived(page.url.pathname === '/projects');
	const searchLabel = $derived(
		waiting ? `Search sessions, ${waiting} need you` : 'Search sessions'
	);
	const key = 'font-mono text-[0.6875rem] font-normal text-label pointer-coarse:hidden';
	// On the rail every button is the 36px control in the middle of the 56px.
	const railPad = 'group-data-[collapsible=icon]:px-2.5';
</script>

<Sidebar.Root collapsible="icon" class={className} aria-label="Sidebar">
	<Sidebar.Header
		class="h-[calc(var(--header-height)+var(--notch))] flex-row items-center gap-2 py-0 pt-(--notch) pr-2 pl-3.5 group-data-[collapsible=icon]:h-auto group-data-[collapsible=icon]:justify-center group-data-[collapsible=icon]:px-0 group-data-[collapsible=icon]:pt-3.5 group-data-[collapsible=icon]:pb-2.5"
	>
		<a
			href="/"
			class="mr-auto rounded-md outline-none group-data-[collapsible=icon]:mr-0 focus-visible:ring-2 focus-visible:ring-sidebar-ring"
			aria-label="azazel, all sessions"
			onclick={close}
		>
			{#if folded}<Brand size={24} word={false} />{:else}<Brand />{/if}
		</a>
		{#if !folded}
			{#if sidebar.isMobile}
				<!-- The drawer closes with a touch beside it and with Escape; this is for a screen reader. -->
				<button
					type="button"
					class="sr-only rounded-md px-2 text-sm focus:not-sr-only"
					onclick={close}>Close the sidebar</button
				>
			{/if}
			<Tip
				text="Command palette{keyHint('palette')}"
				side="bottom"
				size={viewport.coarse ? 'icon-lg' : 'icon'}
				class="text-muted-foreground"
				aria-label={searchLabel}
				onclick={search}><Search /></Tip
			>
		{/if}
	</Sidebar.Header>

	<Sidebar.Content class="scroll-thin gap-0 overscroll-contain">
		<Sidebar.Group class="pt-1 {railPad} group-data-[collapsible=icon]:pt-0">
			<Sidebar.GroupContent>
				<Sidebar.Menu class="gap-0.5 group-data-[collapsible=icon]:gap-1">
					{#if folded}
						<Sidebar.MenuItem>
							<Sidebar.MenuButton
								tooltipContent="Show the sidebar{keyHint('sidebar')}"
								aria-label="Show the sidebar"
								aria-expanded="false"
								class="text-muted-foreground"
								onclick={() => sidebar.toggle()}
							>
								<PanelLeft />
							</Sidebar.MenuButton>
						</Sidebar.MenuItem>
					{/if}
					{#if newChat.available}
						<Sidebar.MenuItem class="mb-1 group-data-[collapsible=icon]:mb-0">
							<Sidebar.MenuButton
								variant="outline"
								tooltipContent="New chat{keyHint('new-chat')}"
								aria-label="New chat"
								class="gap-2.5 bg-card px-2.5 font-medium"
								onclick={() => {
									close();
									newChat.show();
								}}
							>
								<span
									class="grid size-4 shrink-0 place-items-center rounded-full bg-primary text-primary-foreground"
									aria-hidden="true"><Plus class="size-2.5! stroke-3" /></span
								>
								<span>New chat</span>
							</Sidebar.MenuButton>
							<Sidebar.MenuBadge class="right-2.5 {key}" aria-hidden="true"
								>{keyLabel('new-chat')}</Sidebar.MenuBadge
							>
						</Sidebar.MenuItem>
					{/if}
					<Sidebar.MenuItem>
						<Sidebar.MenuButton
							tooltipContent={waiting ? `Needs you: ${waiting} waiting` : 'Nothing needs you'}
							isActive={inInbox}
							class="gap-2.5 px-2.5 font-medium"
							data-needs-you
						>
							{#snippet child({ props })}
								<a
									{...props}
									href="/inbox"
									aria-label={waiting
										? `Needs you, ${waiting} waiting`
										: 'Needs you, nothing waiting'}
									aria-current={inInbox ? 'page' : undefined}
									onclick={close}
								>
									<Inbox class="text-warning" />
									<span>Needs you</span>
								</a>
							{/snippet}
						</Sidebar.MenuButton>
						{#if waiting}
							<Sidebar.MenuBadge
								class="right-2.5 rounded-full bg-warning px-1.5 font-semibold text-background"
								aria-hidden="true">{waiting}</Sidebar.MenuBadge
							>
							<!-- On the rail the count stands on the corner of the icon. -->
							<span
								class="num pointer-events-none absolute top-px right-0 hidden h-4 min-w-4 items-center justify-center rounded-full bg-warning px-1 text-[0.6875rem] leading-none font-semibold text-background group-data-[collapsible=icon]:flex"
								aria-hidden="true">{waiting}</span
							>
						{/if}
					</Sidebar.MenuItem>
					{#if app.accounts && app.canControl}
						<Sidebar.MenuItem>
							<Sidebar.MenuButton
								tooltipContent="Projects"
								isActive={inProjects}
								class="gap-2.5 px-2.5 text-sidebar-foreground/85 [&>svg]:text-muted-foreground"
								data-projects-link
							>
								{#snippet child({ props })}
									<a
										{...props}
										href="/projects"
										aria-current={inProjects ? 'page' : undefined}
										onclick={close}
									>
										<Folders />
										<span>Projects</span>
									</a>
								{/snippet}
							</Sidebar.MenuButton>
						</Sidebar.MenuItem>
					{/if}
					{#if folded}
						<Sidebar.MenuItem>
							<Sidebar.MenuButton
								tooltipContent="Command palette{keyHint('palette')}"
								aria-label={searchLabel}
								class="text-muted-foreground"
								onclick={search}
							>
								<Search />
							</Sidebar.MenuButton>
						</Sidebar.MenuItem>
					{/if}
					{#if resume.available}
						<Sidebar.MenuItem>
							<Sidebar.MenuButton
								tooltipContent="Resume a session"
								aria-label="Resume a session"
								class="gap-2.5 px-2.5 text-sidebar-foreground/85 [&>svg]:text-muted-foreground"
								onclick={() => {
									close();
									resume.show();
								}}
							>
								<History />
								<span>Resume a session</span>
							</Sidebar.MenuButton>
						</Sidebar.MenuItem>
					{/if}
					{#if app.canControl}
						<Sidebar.MenuItem>
							<Sidebar.MenuButton
								tooltipContent="Search the text of all sessions"
								aria-label="Search messages"
								class="gap-2.5 px-2.5 text-sidebar-foreground/85 [&>svg]:text-muted-foreground"
								onclick={() => {
									close();
									ui.messages = true;
								}}
							>
								<MessagesSquare />
								<span>Search messages</span>
							</Sidebar.MenuButton>
						</Sidebar.MenuItem>
					{/if}
				</Sidebar.Menu>
			</Sidebar.GroupContent>
		</Sidebar.Group>

		<div class="group-data-[collapsible=icon]:hidden">
			<SessionList {current} onnavigate={close} />
		</div>
	</Sidebar.Content>

	<Sidebar.Footer
		class="flex-row items-center gap-1 pb-[max(0.5rem,var(--safe-bottom))] group-data-[collapsible=icon]:flex-col-reverse group-data-[collapsible=icon]:items-start {railPad}"
	>
		<!-- A 44px button as the board draws it, and the 36px control of the rail. -->
		<Tip
			text="{access} · Devices and remote"
			side={folded ? 'right' : 'top'}
			size={folded ? 'icon' : 'lg'}
			class={folded ? 'shrink-0' : 'min-w-0 flex-1 justify-start gap-2.5 px-2 font-normal'}
			aria-label="Devices and access: {access}"
			onclick={() => ui.openSettings('devices')}
		>
			<span
				class="grid size-7 shrink-0 place-items-center rounded-full bg-accent"
				aria-hidden="true"
			>
				{#if app.fullAccess}
					<ShieldAlert class="size-3.5! text-destructive" />
				{:else if app.canControl}
					<ShieldCheck class="size-3.5!" />
				{:else}
					<Eye class="size-3.5!" />
				{/if}
			</span>
			<span class="truncate group-data-[collapsible=icon]:hidden" data-access>{access}</span>
		</Tip>
		<Tip
			text="Settings{keyHint('settings')}"
			side={folded ? 'right' : 'top'}
			size="icon-lg"
			class="shrink-0 text-muted-foreground group-data-[collapsible=icon]:size-(--control)"
			aria-label="Settings"
			onclick={() => ui.openSettings(viewport.wide ? 'general' : '')}><SlidersHorizontal /></Tip
		>
	</Sidebar.Footer>
	<!-- The rail folds a sidebar that stands beside the page. In the drawer of a narrow window it has
	     no side to stand on: from 640px it lay over the drawer's left edge, half out of the window. -->
	{#if !sidebar.isMobile}<Sidebar.Rail />{/if}
</Sidebar.Root>
