// The thin bar at the top while a route loads. A navigation that is over in 120 ms shows nothing,
// and one that did show stays for 400 ms: a bar that blinks is worse than none.
const SHOW_AFTER_MS = 120;
const SHOW_AT_LEAST_MS = 400;

export interface BarTimers {
	setTimeout(fn: () => void, ms: number): unknown;
	clearTimeout(handle: unknown): void;
	now(): number;
}
const real: BarTimers = {
	setTimeout: (fn, ms) => setTimeout(fn, ms),
	clearTimeout: (h) => clearTimeout(h as ReturnType<typeof setTimeout>),
	now: () => performance.now()
};

export class LoadBar {
	visible = $state(false);
	private timer: unknown = null;
	private shownAt = 0;
	private readonly t: BarTimers;
	constructor(timers: BarTimers = real) {
		this.t = timers;
	}
	private clear() {
		if (this.timer !== null) this.t.clearTimeout(this.timer);
		this.timer = null;
	}
	/** `loading` is true from the start of a navigation until it completes. */
	set(loading: boolean) {
		this.clear();
		if (loading) {
			if (this.visible) return;
			this.timer = this.t.setTimeout(() => {
				this.timer = null;
				this.visible = true;
				this.shownAt = this.t.now();
			}, SHOW_AFTER_MS);
		} else if (this.visible) {
			const left = SHOW_AT_LEAST_MS - (this.t.now() - this.shownAt);
			if (left <= 0) this.visible = false;
			else
				this.timer = this.t.setTimeout(() => {
					this.timer = null;
					this.visible = false;
				}, left);
		}
	}
}
export const loadBar = new LoadBar();
