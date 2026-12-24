export type Permission = 'read' | 'search' | 'create' | 'edit' | 'append' | 'delete';

export interface PermissionMeta {
  id: Permission;
  label: string;
  description: string;
  color: string;
  icon: 'file-text' | 'search' | 'file-plus' | 'edit' | 'list-plus' | 'trash';
}

export const PERMISSIONS: PermissionMeta[] = [
  { id: 'read', label: 'Read', description: 'Read the overview, notes, history, Bases and attachments', color: '#60a5fa', icon: 'file-text' },
  { id: 'search', label: 'Search', description: 'Search accessible notes and find related content', color: '#22d3ee', icon: 'search' },
  { id: 'create', label: 'Create', description: 'Create notes, folders, Bases and attachments', color: '#34d399', icon: 'file-plus' },
  { id: 'edit', label: 'Edit', description: 'Change existing notes and Bases', color: '#a78bfa', icon: 'edit' },
  { id: 'append', label: 'Append', description: 'Add content to the end of notes', color: '#fbbf24', icon: 'list-plus' },
  { id: 'delete', label: 'Delete', description: 'Trash notes and remove empty folders', color: '#fb7185', icon: 'trash' },
];

export const PERMISSION_IDS: Permission[] = PERMISSIONS.map((permission) => permission.id);

const permissionLookup = new Map(PERMISSIONS.map((permission) => [permission.id, permission]));

export const DEFAULT_PERMISSIONS: Permission[] = ['read', 'search'];

export function getPermission(id: string): PermissionMeta | undefined {
  return permissionLookup.get(id as Permission);
}

export function normalizePermissions(value: unknown): Permission[] {
  if (!Array.isArray(value)) return [];
  const selected = new Set(value.filter((item): item is string => typeof item === 'string'));
  return PERMISSION_IDS.filter((id) => selected.has(id));
}

export function togglePermission(current: Permission[], id: Permission): Permission[] {
  const next = new Set(current);
  if (next.has(id)) next.delete(id);
  else next.add(id);
  return PERMISSION_IDS.filter((permission) => next.has(permission));
}
