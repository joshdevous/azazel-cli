import { beforeEach, describe, expect, it, vi } from 'vitest';
import { changedOnDisk } from '../../src/lib/code/disk';

let onProgress: (f: number) => void = () => {};
let finish: (v: { path: string; name: string; size: number }) => void = () => {};
let fail: (e: Error) => void = () => {};
const cancel = vi.fn();
vi.mock('../../src/lib/api', () => ({
	upload: (_s: string, _b: Blob, _n: string, p: (f: number) => void) => {
		onProgress = p;
		const done = new Promise<{ path: string; name: string; size: number }>((res, rej) => {
			finish = res;
			fail = rej;
		});
		return { done, cancel };
	}
}));
const { Uploads, photoFit } = await import('../../src/lib/uploads.svelte');

const file = () => new File(['x'], 'a.txt', { type: 'text/plain' });
const tick = () => new Promise((r) => setTimeout(r, 0));

describe('the changed-file banner', () => {
	it('shows only when the disk hash differs from the editor base', () => {
		expect(changedOnDisk('a', 'a')).toBe(false);
		expect(changedOnDisk('a', 'b')).toBe(true);
	});
});

describe('uploads', () => {
	beforeEach(() => cancel.mockReset());
	it('reports progress and leaves the list when done', async () => {
		const u = new Uploads();
		const p = u.send('s', file());
		await tick();
		onProgress(0.5);
		expect(u.list[0].progress).toBe(0.5);
		finish({ path: '.azazel/uploads/a.txt', name: 'a.txt', size: 1 });
		expect(await p).toBe('.azazel/uploads/a.txt');
		expect(u.list).toHaveLength(0);
	});
	it('cancel aborts the request and drops the row', async () => {
		const u = new Uploads();
		const p = u.send('s', file());
		await tick();
		u.list[0].cancel();
		fail(new Error('Upload cancelled.'));
		expect(await p).toBeNull();
		expect(cancel).toHaveBeenCalledOnce();
		expect(u.list).toHaveLength(0);
	});
	it('keeps a failed row with its message', async () => {
		vi.useFakeTimers();
		const u = new Uploads();
		const p = u.send('s', file());
		await vi.advanceTimersByTimeAsync(0);
		fail(new Error('too big'));
		expect(await p).toBeNull();
		expect(u.list[0].error).toBe('too big');
		await vi.advanceTimersByTimeAsync(6000);
		expect(u.list).toHaveLength(0);
		vi.useRealTimers();
	});
});

describe('photo shrinking', () => {
	it('sends a small photo as it is and scales a big one on its long side', () => {
		expect(photoFit(1000, 800, 200_000)).toBeNull();
		expect(photoFit(1000, 800, 2_000_000)).toEqual({ width: 1000, height: 800 });
		expect(photoFit(3136, 1568, 5e6)).toEqual({ width: 1568, height: 784 });
	});
	it('uses the oriented size, so a sideways portrait is scaled by its height', () => {
		// 4000x3000 stored sideways displays as 3000x4000 once the orientation is applied.
		expect(photoFit(3000, 4000, 5e6)).toEqual({ width: 1176, height: 1568 });
	});
	it('never makes a side zero', () => {
		expect(photoFit(100000, 10, 1)).toEqual({ width: 1568, height: 1 });
	});
});

describe('what is sent', () => {
	it('refuses a file over 25 MB with a plain message and sends nothing', async () => {
		vi.useFakeTimers();
		const u = new Uploads();
		const big = new File([new Uint8Array(25 * 1024 * 1024 + 1)], 'big.bin');
		const p = u.send('s', big);
		await vi.advanceTimersByTimeAsync(0);
		expect(await p).toBeNull();
		expect(u.list[0].error).toBe('big.bin is larger than 25 MB and was not sent.');
		vi.useRealTimers();
	});
	it('sends a picture the browser cannot decode as it is', async () => {
		vi.stubGlobal('createImageBitmap', () => Promise.reject(new Error('bad')));
		const u = new Uploads();
		const p = u.send('s', new File(['x'], 'a.heic', { type: 'image/heic' }));
		await tick();
		finish({ path: 'a.heic', name: 'a.heic', size: 1 });
		expect(await p).toBe('a.heic');
		vi.unstubAllGlobals();
	});
});
