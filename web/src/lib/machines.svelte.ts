// The connected PCs as the rest of the page knows them: enough to put a PC's name on the sessions
// that work on it. The list is asked for once a session names a PC it has not seen, and whenever the
// Machines pane or the new-chat sheet reads it fresh.
import { api, type MachineRow } from '$lib/api';
import { machineName } from '$lib/machines';

class Machines {
	rows = $state.raw<MachineRow[]>([]);
	private asking: Promise<void> | null = null;
	/** Ids asked about that the list did not have: not asked about again. */
	private missing = new Set<string>();

	set(rows: MachineRow[]) {
		this.rows = rows;
	}
	/** Reads the list; one request at a time. Failures leave the names as ids. */
	load(): Promise<void> {
		this.asking ??= api
			.machines()
			.then((rows) => {
				this.rows = rows;
			})
			.catch(() => {})
			.finally(() => (this.asking = null));
		return this.asking;
	}
	/** The name of a PC; a list that lacks it is read again, once per id. */
	name(id: string): string {
		if (!this.rows.some((m) => m.id === id) && !this.missing.has(id)) {
			this.missing.add(id);
			queueMicrotask(() => void this.load());
		}
		return machineName(id, this.rows);
	}
}
export const machines = new Machines();
