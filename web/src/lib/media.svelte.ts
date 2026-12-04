// Viewport facts the layout needs in script (the rest is CSS).
class Viewport {
	wide = $state(false); // >= 768: sheets dock beside the chat instead of covering the screen
	beside = $state(false); // >= 769: the sidebar stands beside the page, and a pane beside the chat
	lg = $state(false); // >= 1024: the terminal is a panel under the chat
	unfolded = $state(false); // >= 1025: the header has a button per pane instead of the panes menu
	roomy = $state(false); // >= 1101: the sidebar keeps its width beside an open pane
	small = $state(false); // <= 480: the usage and agents pane is a drawer from the right
	coarse = $state(false); // a touch screen: Enter in the composer makes a new line
	init() {
		const watch = (q: string, set: (v: boolean) => void) => {
			const m = matchMedia(q);
			set(m.matches);
			m.addEventListener('change', (e) => set(e.matches));
		};
		watch('(min-width: 768px)', (v) => (this.wide = v));
		watch('(min-width: 769px)', (v) => (this.beside = v));
		watch('(min-width: 1024px)', (v) => (this.lg = v));
		watch('(min-width: 1025px)', (v) => (this.unfolded = v));
		watch('(min-width: 1101px)', (v) => (this.roomy = v));
		watch('(max-width: 480px)', (v) => (this.small = v));
		watch('(pointer: coarse)', (v) => (this.coarse = v));
	}
}
export const viewport = new Viewport();
