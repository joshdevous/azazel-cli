// The soft keyboard on a phone. iOS Safari does not shrink the layout viewport when it opens: it
// shrinks the visual viewport and may pan it. The shell is as tall as what is left, so the composer
// stays above the keys. Chrome's `resizes-content` shrinks `innerHeight` too: the inset is then 0,
// and nothing is taken off twice.

type Viewport = { innerHeight: number; vvHeight: number; vvOffsetTop: number; scale?: number };

/**
 * The height the keyboard covers at the bottom, in px; 0 for a gap under `min` (a browser bar, not keys)
 * and while pinch-zoomed, when the visual viewport is innerHeight / scale tall without any keys.
 */
export function keyboardInset(
	{ innerHeight, vvHeight, vvOffsetTop, scale = 1 }: Viewport,
	min = 80
): number {
	if (Math.abs(scale - 1) > 0.01) return 0;
	const inset = innerHeight - vvHeight - vvOffsetTop;
	return inset >= min ? inset : 0;
}

const NO_TEXT = new Set([
	'button',
	'checkbox',
	'radio',
	'range',
	'file',
	'submit',
	'reset',
	'image',
	'color'
]);

/** Whether `el` is something the soft keyboard opens for. */
export function isTyping(el: Element | null): boolean {
	if (!el) return false;
	if (el instanceof HTMLTextAreaElement) return true;
	if (el instanceof HTMLInputElement) return !NO_TEXT.has(el.type);
	if (!(el instanceof HTMLElement)) return false;
	// jsdom has no isContentEditable; the attribute says the same.
	const editable = el.getAttribute('contenteditable');
	return el.isContentEditable === true || (editable !== null && editable !== 'false');
}

/** The inset now, for what has to follow it (a transcript that is at its bottom stays there). */
export const keyboard = $state({ inset: 0 });

/**
 * Keeps `--keyboard-inset` and `data-keyboard` on <html> in step with the visual viewport, and
 * `data-typing` while a field has the focus: the home-indicator padding under the composer is
 * then wasted room, whether or not this browser reports the keyboard.
 */
export function watchKeyboard(): () => void {
	const root = document.documentElement;
	// Only a touch screen has a soft keyboard: on a desktop the padding under the composer stays put.
	const touch = () => window.matchMedia?.('(pointer: coarse)').matches === true;
	const typing = () =>
		root.toggleAttribute('data-typing', touch() && isTyping(document.activeElement));
	document.addEventListener('focusin', typing);
	document.addEventListener('focusout', typing);
	typing();
	const stopTyping = () => {
		document.removeEventListener('focusin', typing);
		document.removeEventListener('focusout', typing);
		root.removeAttribute('data-typing');
	};
	const vv = window.visualViewport;
	if (!vv) return stopTyping;
	const update = () => {
		const inset = keyboardInset({
			innerHeight: window.innerHeight,
			vvHeight: vv.height,
			vvOffsetTop: vv.offsetTop,
			scale: vv.scale
		});
		// A visual-viewport scroll fires often; most of them leave the inset as it was.
		if (inset === keyboard.inset) return;
		keyboard.inset = inset;
		root.style.setProperty('--keyboard-inset', `${inset}px`);
		if (inset > 0) root.dataset.keyboard = '';
		else delete root.dataset.keyboard;
	};
	update();
	vv.addEventListener('resize', update);
	vv.addEventListener('scroll', update);
	return () => {
		stopTyping();
		vv.removeEventListener('resize', update);
		vv.removeEventListener('scroll', update);
		keyboard.inset = 0;
		root.style.removeProperty('--keyboard-inset');
		delete root.dataset.keyboard;
	};
}
