import type { HandleClientError } from '@sveltejs/kit';

// Without this a route that fails to load shows "Internal Error"; the fallback's Details folds the
// real message away, which is as much as a person is shown.
export const handleError: HandleClientError = ({ error, message }) => {
	console.error(error);
	return { message: error instanceof Error ? error.message : message };
};
