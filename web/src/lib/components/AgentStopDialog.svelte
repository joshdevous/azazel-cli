<script lang="ts">
	// The question before an agent is stopped. `id` names the agent asked about; null closes it.
	import type { Session } from '$lib/session/session.svelte';
	import * as AlertDialog from '$lib/components/ui/alert-dialog';
	import { Button } from '$lib/components/ui/button';
	import { toasts } from '$lib/toasts.svelte';

	let { session, id = $bindable(null) }: { session: Session; id?: string | null } = $props();

	async function stop(agent: string) {
		try {
			await session.agentStop(agent);
			toasts.push(`Stopped ${agent}.`, 'success');
		} catch (e) {
			toasts.push(e instanceof Error ? e.message : String(e), 'error');
		} finally {
			id = null;
		}
	}
</script>

<AlertDialog.Root open={id !== null} onOpenChange={(v) => !v && (id = null)}>
	<AlertDialog.Content>
		<AlertDialog.Header>
			<AlertDialog.Title>Stop {id}?</AlertDialog.Title>
			<AlertDialog.Description>
				It stops now, and so do the agents it started. What it did so far stays in its transcript.
			</AlertDialog.Description>
		</AlertDialog.Header>
		<AlertDialog.Footer>
			<AlertDialog.Cancel>Keep</AlertDialog.Cancel>
			<Button variant="destructive" onclick={() => id && stop(id)}>Stop</Button>
		</AlertDialog.Footer>
	</AlertDialog.Content>
</AlertDialog.Root>
