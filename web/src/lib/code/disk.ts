/** Whether the file on disk is no longer what the editor started from (the banner's condition). */
export const changedOnDisk = (base: string | null | undefined, disk: string | null | undefined) =>
	disk !== base;
