// A row that scrolls sideways shows where more is: its edge fades on the side with something hidden.
export function fadeEdges(el: { scrollLeft: number; clientWidth: number; scrollWidth: number }) {
	return {
		start: el.scrollLeft > 1,
		end: el.scrollLeft + el.clientWidth < el.scrollWidth - 1
	};
}

/** An attachment: `<div {@attach overflowFade}>` sets `data-fade-start` and `data-fade-end` (see app.css). */
export function overflowFade(node: HTMLElement) {
	const update = () => {
		const { start, end } = fadeEdges(node);
		node.toggleAttribute('data-fade-start', start);
		node.toggleAttribute('data-fade-end', end);
	};
	update();
	node.addEventListener('scroll', update, { passive: true });
	const watch = typeof ResizeObserver === 'undefined' ? null : new ResizeObserver(update);
	watch?.observe(node);
	for (const child of node.children) watch?.observe(child);
	const kids = typeof MutationObserver === 'undefined' ? null : new MutationObserver(update);
	kids?.observe(node, { childList: true });
	return () => {
		node.removeEventListener('scroll', update);
		watch?.disconnect();
		kids?.disconnect();
		node.removeAttribute('data-fade-start');
		node.removeAttribute('data-fade-end');
	};
}
