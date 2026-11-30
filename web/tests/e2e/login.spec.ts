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
	await expect(list.getByText('this one')).toBeVisible();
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
	const first = await alert.innerText();
	await page.getByLabel('User name').fill('someone');
	await page.getByLabel('Password').fill(hosted.password);
	await page.getByRole('button', { name: 'Sign in' }).click();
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
