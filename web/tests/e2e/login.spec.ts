// The sign-in page against a real `azazel serve`.
import { test, expect } from './stack';

test('signs in, shows the sessions, and a revoke-all sends back to the sign-in page', async ({
	page,
	hosted
}) => {
	await page.goto(hosted.url);
	await expect(page).toHaveURL(/\/login$/);
	await page.getByLabel('User name').fill(hosted.user);
	await page.getByLabel('Password').fill(hosted.password);
	await page.getByRole('button', { name: 'Sign in' }).click();
	await expect(page).not.toHaveURL(/\/login/);

	await page.goto(`${hosted.url}/settings/security`);
	const list = page.getByRole('list', { name: 'Signed-in sessions' });
	await expect(list.getByText('This browser')).toBeVisible();
	await page.getByRole('button', { name: 'Sign everyone out…' }).click();
	await page.getByRole('button', { name: 'Sign everyone out', exact: true }).click();
	await expect(page).toHaveURL(/\/login/);
	await page.goto(`${hosted.url}/settings/security`);
	await expect(page).toHaveURL(/\/login\?next=%2Fsettings%2Fsecurity$/);
});

test('a wrong password and a wrong user give the same message', async ({ page, hosted }) => {
	await page.goto(`${hosted.url}/login`);
	const alert = page.getByRole('alert');
	await page.getByLabel('User name').fill(hosted.user);
	await page.getByLabel('Password').fill('nope');
	await page.getByRole('button', { name: 'Sign in' }).click();
	await expect(alert).toBeVisible();
	await expect(page.getByRole('button', { name: 'Sign in' })).toBeEnabled();
	const first = await alert.innerText();
	await page.getByLabel('User name').fill('someone');
	await page.getByLabel('Password').fill(hosted.password);
	const second = page.waitForResponse('**/api/login');
	await page.getByRole('button', { name: 'Sign in' }).click();
	await second;
	await expect(alert).toHaveText(first);
});

test('a deep link survives sign-in through next', async ({ page, hosted }) => {
	await page.goto(`${hosted.url}/settings/security`);
	await expect(page).toHaveURL(/\/login\?next=/);
	await page.getByLabel('User name').fill(hosted.user);
	await page.getByLabel('Password').fill(hosted.password);
	await page.getByRole('button', { name: 'Sign in' }).click();
	await expect(page).toHaveURL(/\/settings\/security$/);
	await expect(page.getByRole('heading', { name: 'Security' })).toBeVisible();
});

test('an address outside this site in next is ignored', async ({ page, hosted }) => {
	await page.goto(`${hosted.url}/login?next=https%3A%2F%2Fevil.example%2F`);
	await page.getByLabel('User name').fill(hosted.user);
	await page.getByLabel('Password').fill(hosted.password);
	await page.getByRole('button', { name: 'Sign in' }).click();
	await expect(page).toHaveURL(`${hosted.url}/`);
});

test('Back after signing out lands on the sign-in page, not on Connecting', async ({
	page,
	hosted
}) => {
	await page.goto(`${hosted.url}/login`);
	await page.getByLabel('User name').fill(hosted.user);
	await page.getByLabel('Password').fill(hosted.password);
	await page.getByRole('button', { name: 'Sign in' }).click();
	await expect(page).not.toHaveURL(/\/login/);
	// Reach the security page inside the app, so that Back is a same-document popstate.
	await page.keyboard.press('Control+.');
	const win = page.locator('[role=dialog][data-settings]');
	await win
		.getByRole('tab', { name: /devices|account/i })
		.first()
		.click();
	await win.getByRole('button', { name: 'Open' }).click();
	await expect(page).toHaveURL(/\/settings\/security$/);
	await page.getByRole('button', { name: 'Sign out' }).click();
	await expect(page).toHaveURL(`${hosted.url}/login`);
	await page.goBack();
	await expect(page).toHaveURL(/\/login/);
	await expect(page.locator('[data-login]')).toBeVisible();
});

test('a failing /api/setup keeps the sign-in page where it is', async ({ page, hosted }) => {
	await page.goto(`${hosted.url}/login`);
	await page.getByLabel('User name').fill(hosted.user);
	await page.getByLabel('Password').fill(hosted.password);
	await page.getByRole('button', { name: 'Sign in' }).click();
	await expect(page).not.toHaveURL(/\/login/);
	await page.goto(`${hosted.url}/settings/security`);
	await expect(page.getByRole('list', { name: 'Signed-in sessions' })).toBeVisible();
	await page.route('**/api/setup', (route) => route.abort());
	let setups = 0;
	page.on('request', (r) => r.url().endsWith('/api/setup') && (setups += 1));
	await page.getByRole('button', { name: 'Sign out' }).click();
	await expect(page.locator('[data-login]')).toBeVisible();
	await expect.poll(() => setups).toBeGreaterThan(0);
	await expect(page.locator('[data-login]')).toBeVisible();
	await expect(page).toHaveURL(/\/login$/);
	expect(setups).toBeLessThan(4);
});

test('a session lost in use returns to the same page after signing in', async ({
	page,
	hosted,
	context
}) => {
	await page.goto(`${hosted.url}/login`);
	await page.getByLabel('User name').fill(hosted.user);
	await page.getByLabel('Password').fill(hosted.password);
	await page.getByRole('button', { name: 'Sign in' }).click();
	await expect(page).not.toHaveURL(/\/login/);
	await page.goto(`${hosted.url}/settings/security`);
	await expect(page.getByRole('list', { name: 'Signed-in sessions' })).toBeVisible();
	await context.clearCookies();
	await expect(page).toHaveURL(/\/login\?next=%2Fsettings%2Fsecurity$/, { timeout: 30_000 });
});

test('signing out from Settings does not reopen Settings after the next sign-in', async ({
	page,
	hosted
}) => {
	await page.goto(`${hosted.url}/login`);
	await page.getByLabel('User name').fill(hosted.user);
	await page.getByLabel('Password').fill(hosted.password);
	await page.getByRole('button', { name: 'Sign in' }).click();
	await expect(page).not.toHaveURL(/\/login/);
	await page.keyboard.press('Control+.');
	const win = page.locator('[role=dialog][data-settings]');
	await win
		.getByRole('tab', { name: /devices|account/i })
		.first()
		.click();
	await win.getByRole('button', { name: 'Sign out' }).click();
	await expect(page).toHaveURL(/\/login/);
	await page.getByLabel('User name').fill(hosted.user);
	await page.getByLabel('Password').fill(hosted.password);
	await page.getByRole('button', { name: 'Sign in' }).click();
	await expect(page).not.toHaveURL(/\/login/);
	await expect(page.locator('[role=dialog][data-settings]')).toHaveCount(0);
});

test('the settings window of an account server has no paired-device controls', async ({
	page,
	hosted
}) => {
	await page.goto(`${hosted.url}/login`);
	await page.getByLabel('User name').fill(hosted.user);
	await page.getByLabel('Password').fill(hosted.password);
	await page.getByRole('button', { name: 'Sign in' }).click();
	await expect(page).not.toHaveURL(/\/login/);
	const bad: string[] = [];
	page.on('request', (r) => r.url().includes('/api/devices') && bad.push(r.url()));
	await page.keyboard.press('Control+.');
	const win = page.locator('[role=dialog][data-settings]');
	await expect(win).toBeVisible();
	await win
		.getByRole('tab', { name: /devices|account/i })
		.first()
		.click();
	await expect(win.getByText('Account', { exact: true })).toBeVisible();
	await expect(win.getByRole('button', { name: 'New link' })).toHaveCount(0);
	await expect(win.getByRole('button', { name: 'Sign out' })).toHaveCount(1);
	expect(bad).toEqual([]);
});

test('the code step: switch, wrong code, Back', async ({ page, hosted }) => {
	let calls = 0;
	await page.route('**/api/login', (route) => {
		calls += 1;
		return route.fulfill({
			status: 401,
			contentType: 'application/json',
			body: JSON.stringify(calls === 1 ? { needs_totp: true, error: 'code' } : { error: 'bad' })
		});
	});
	await page.goto(`${hosted.url}/login`);
	await page.getByLabel('User name').fill('o');
	await page.getByLabel('Password').fill('p');
	await page.getByRole('button', { name: 'Sign in' }).click();
	await expect(page.getByLabel('Code', { exact: true })).toBeVisible();
	await page.getByLabel('Code', { exact: true }).fill('000000');
	await page.getByRole('button', { name: 'Verify' }).click();
	await expect(page.getByRole('alert')).toContainText('That code is wrong or has expired.');
	await page.getByRole('button', { name: 'Back' }).click();
	await expect(page.getByLabel('Password')).toBeVisible();
	await expect(page.getByRole('alert')).toHaveCount(0);
});

test('too many attempts shows the wait; no account shows how to make one', async ({
	page,
	hosted
}) => {
	await page.route('**/api/login', (route) =>
		route.fulfill({
			status: 429,
			headers: { 'Retry-After': '120' },
			contentType: 'application/json',
			body: JSON.stringify({ error: 'slow down' })
		})
	);
	await page.goto(`${hosted.url}/login`);
	await page.getByLabel('User name').fill('o');
	await page.getByLabel('Password').fill('p');
	await page.getByRole('button', { name: 'Sign in' }).click();
	await expect(page.getByRole('alert')).toContainText('2 minutes');
	await page.unroute('**/api/login');
	await page.route('**/api/setup', (route) =>
		route.fulfill({ contentType: 'application/json', body: JSON.stringify({ exists: false }) })
	);
	await page.reload();
	await expect(page.getByText('There is no account yet')).toBeVisible();
});
