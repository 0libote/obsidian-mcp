import { afterEach, expect, mock, spyOn, test } from 'bun:test';
import { approveOAuth, fetchStatus, isAuthError } from '../src/lib/api';

afterEach(() => {
  mock.restore();
});

test('only a missing session prompts the owner to sign in again', async () => {
  const fetch = spyOn(globalThis, 'fetch');
  for (const status of [401, 403, 500]) {
    fetch.mockResolvedValueOnce(new Response(null, { status }));
    const error = await fetchStatus().catch((error) => error);
    expect(error).toMatchObject({ status });
    expect(isAuthError(error)).toBe(status === 401);
  }
});

test('a successful HTML response cannot masquerade as an empty dashboard', async () => {
  spyOn(globalThis, 'fetch').mockResolvedValue(new Response('<html>Loading</html>'));
  await expect(fetchStatus()).rejects.toThrow('unexpected response');
});

test('OAuth approval requires a redirect before leaving the dashboard', async () => {
  spyOn(globalThis, 'fetch').mockResolvedValue(Response.json({ redirect: '' }));
  const input = { name: 'Test', query: '', folder: 'Work', permissions: ['read'] };
  await expect(approveOAuth(input)).rejects.toThrow('redirect URL');
});
