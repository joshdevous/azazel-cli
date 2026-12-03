import { clsx, type ClassValue } from 'clsx';
import { extendTailwindMerge } from 'tailwind-merge';

// The sizes and radii src/app.css adds to Tailwind's: without them `text-chat` is taken for a colour
// and `rounded-menu` does not replace `rounded-lg`.
const twMerge = extendTailwindMerge({
	extend: {
		theme: {
			text: ['chat', 'title', 'page'],
			radius: ['box', 'menu', 'dialog', 'bubble', 'pill']
		}
	}
});

export function cn(...inputs: ClassValue[]) {
	return twMerge(clsx(inputs));
}

// Types the shadcn-svelte components import.
// eslint-disable-next-line @typescript-eslint/no-explicit-any
export type WithoutChild<T> = T extends { child?: any } ? Omit<T, 'child'> : T;
// eslint-disable-next-line @typescript-eslint/no-explicit-any
export type WithoutChildren<T> = T extends { children?: any } ? Omit<T, 'children'> : T;
export type WithoutChildrenOrChild<T> = WithoutChildren<WithoutChild<T>>;
export type WithElementRef<T, U extends HTMLElement = HTMLElement> = T & { ref?: U | null };
