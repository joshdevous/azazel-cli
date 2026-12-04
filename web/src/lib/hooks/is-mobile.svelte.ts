import { MediaQuery } from 'svelte/reactivity';

// At 768px the sidebar is still a drawer (Layout-Rules of the design handover): it stands from 769px.
const DEFAULT_MOBILE_BREAKPOINT = 769;

export class IsMobile extends MediaQuery {
	constructor(breakpoint: number = DEFAULT_MOBILE_BREAKPOINT) {
		super(`max-width: ${breakpoint - 1}px`);
	}
}
