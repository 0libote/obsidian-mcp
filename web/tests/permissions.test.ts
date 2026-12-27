import { expect, test } from 'bun:test';
import { DEFAULT_PERMISSIONS, normalizePermissions, togglePermission } from '../src/lib/permissions';

test('new connections start with read and search only', () => {
  expect(DEFAULT_PERMISSIONS).toEqual(['read', 'search']);
});

test('malformed grants never select permissions', () => {
  expect(normalizePermissions('delete')).toEqual([]);
  expect(normalizePermissions(null)).toEqual([]);
});

test('existing grants show known permissions once in dashboard order', () => {
  expect(normalizePermissions(['edit', 'admin', null, 'read', 'edit'])).toEqual(['read', 'edit']);
});

test('toggling write access preserves the original grant and unrelated permissions', () => {
  const original = normalizePermissions(['read', 'delete']);
  const edited = togglePermission(original, 'append');
  expect(edited).toEqual(['read', 'append', 'delete']);
  expect(original).toEqual(['read', 'delete']);
  expect(togglePermission(edited, 'append')).toEqual(original);
});
