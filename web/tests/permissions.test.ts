import { afterEach, expect, mock, spyOn, test } from 'bun:test';
import { editGrant, fetchStatus } from '../src/lib/api';
import { DEFAULT_PERMISSIONS } from '../src/lib/permissions';

afterEach(() => {
  mock.restore();
});

test('new connections start with read and search only', () => {
  expect(DEFAULT_PERMISSIONS).toEqual(['read', 'search']);
});

test('malformed permissions leave an existing grant with no boxes selected', async () => {
  spyOn(globalThis, 'fetch').mockResolvedValue(Response.json({
    grants: [{ permissions: 'delete' }, { permissions: null }, {}],
  }));
  const { grants } = await fetchStatus();
  expect(grants.map((grant) => grant.permissions)).toEqual([[], [], []]);
});

test('the dashboard keeps each connection’s permissions with its folder', async () => {
  const grants = [
    { id: '1', name: 'Work', folder: 'Projects', kind: 'key', permissions: ['read', 'edit'] },
    { id: '2', name: 'Home', folder: 'Private', kind: 'oauth', permissions: ['search'] },
  ];
  spyOn(globalThis, 'fetch').mockResolvedValue(Response.json({ grants: [grants[0], null, grants[1]] }));
  expect((await fetchStatus()).grants).toEqual(grants);
});

test('saving reduced access updates the existing connection with only the selected permissions', async () => {
  const fetch = spyOn(globalThis, 'fetch').mockResolvedValue(Response.json({}));
  const grant = { id: '1', name: 'Work', folder: 'Projects', permissions: ['read'] };
  await editGrant(grant);
  expect(fetch).toHaveBeenCalledWith('/api/edit', expect.objectContaining({
    method: 'POST',
    body: JSON.stringify(grant),
  }));
});
