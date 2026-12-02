// Files sent to the session's folder (`POST /api/uploads`): shrunk first when a photo, with
// progress and a way to cancel. A finished one hands back the `@path` the agent reads it by.
import { upload, type Upload } from '$lib/api';

export const PHOTO_SIDE = 1568;
export const MAX_UPLOAD = 25 * 1024 * 1024;

export interface Sending {
	id: number;
	name: string;
	progress: number;
	error: string | null;
	cancel(): void;
}

/** The `@` mention of an uploaded path; the server's bare form stops at `@`, `"` and trailing punctuation, so anything but plain path characters is quoted. */
export const mention = (path: string) =>
	/^[\w./-]+$/.test(path) && !path.endsWith('.') ? `@${path}` : `@"${path}"`;

/**
 * The size a photo is drawn at, or null when it is sent as it is. `width` and `height` are the
 * bitmap's after the EXIF orientation was applied (a portrait photo stored sideways is already tall).
 */
export function photoFit(width: number, height: number, bytes: number) {
	const scale = Math.min(1, PHOTO_SIDE / Math.max(width, height));
	if (scale === 1 && bytes < 1_500_000) return null;
	return {
		width: Math.max(1, Math.round(width * scale)),
		height: Math.max(1, Math.round(height * scale))
	};
}

/** A photo shrunk to PHOTO_SIDE on its long side as a JPEG; the EXIF orientation is applied. Other files pass. */
export async function shrink(file: File): Promise<{ blob: Blob; name: string }> {
	if (!file.type.startsWith('image/') || file.type === 'image/gif' || file.type === 'image/svg+xml')
		return { blob: file, name: file.name };
	// HEIC outside Safari, TIFF or a damaged picture cannot be decoded here: send the file as it is.
	const bitmap = await createImageBitmap(file, { imageOrientation: 'from-image' }).catch(
		() => null
	);
	if (!bitmap) return { blob: file, name: file.name };
	const fit = photoFit(bitmap.width, bitmap.height, file.size);
	if (!fit) {
		bitmap.close();
		return { blob: file, name: file.name };
	}
	const canvas = document.createElement('canvas');
	canvas.width = fit.width;
	canvas.height = fit.height;
	canvas.getContext('2d')?.drawImage(bitmap, 0, 0, canvas.width, canvas.height);
	bitmap.close();
	// A PNG stays a PNG: a JPEG would turn its transparency black and blur text.
	const png = file.type === 'image/png';
	const blob = await new Promise<Blob | null>((r) =>
		png ? canvas.toBlob(r, 'image/png') : canvas.toBlob(r, 'image/jpeg', 0.85)
	);
	if (!blob || blob.size >= file.size) return { blob: file, name: file.name };
	return { blob, name: file.name.replace(/\.[^.]*$/, '') + (png ? '.png' : '.jpg') };
}

let next = 1;

/** The uploads of one composer. */
export class Uploads {
	list = $state<Sending[]>([]);

	/** Sends `file`; resolves with the path it was saved at, or null when it failed or was cancelled. */
	async send(session: string, file: File): Promise<string | null> {
		const entry: Sending = $state({
			id: next++,
			name: file.name,
			progress: 0,
			error: null,
			cancel() {}
		});
		this.list = [...this.list, entry];
		const drop = () => (this.list = this.list.filter((e) => e.id !== entry.id));
		let running: Upload | null = null;
		let cancelled = false;
		entry.cancel = () => {
			cancelled = true;
			running?.cancel();
			drop();
		};
		try {
			const { blob, name } = await shrink(file);
			if (cancelled) return null;
			if (blob.size > MAX_UPLOAD) throw new Error(`${name} is larger than 25 MB and was not sent.`);
			running = upload(session, blob, name, (f) => (entry.progress = f));
			const saved = await running.done;
			drop();
			return saved.path;
		} catch (e) {
			if (cancelled) return null;
			entry.error = e instanceof Error ? e.message : String(e);
			setTimeout(drop, 6000);
			return null;
		}
	}
}
