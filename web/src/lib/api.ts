export type Permission = 'read' | 'search' | 'create' | 'edit' | 'append' | 'delete';

export interface Grant {
  id: string;
  name: string;
  folder: string;
  permissions: string[];
  kind: string;
}


export interface Status {
  configured: boolean;
  origin: string;
  sync: string;
  notes: number;
  semantic: string;
  grants: Grant[];
  events: string[];
  retention: number | null;
  usage: {
    operation: string;
    calls: number;
    failures: number;
    denials: number;
    avgMs: number | null;
    maxMs: number | null;
  }[];
}

export interface LoginInput {
  email: string;
  password: string;
  mfa: string;
}

export interface ConnectInput {
  vault: string;
  password: string;
  write: boolean;
}

export interface ApproveInput {
  name: string;
  query: string;
  folder: string;
  permissions: string[];
}

export class ApiError extends Error {
  status: number;

  constructor(message: string, status: number) {
    super(message);
    this.name = 'ApiError';
    this.status = status;
  }
}

export function isAuthError(error: unknown): boolean {
  return error instanceof ApiError && error.status === 401;
}

export function errorMessage(error: unknown): string {
  if (error instanceof ApiError) return error.message;
  if (error instanceof Error && error.message) return error.message;
  return 'Something went wrong. Please try again.';
}

interface RequestOptions {
  method?: 'GET' | 'POST';
  body?: unknown;
}

async function apiRequest<T>(path: string, options: RequestOptions = {}): Promise<T> {
  const { method = 'GET', body } = options;
  const headers: Record<string, string> = { Accept: 'application/json' };
  let payload: string | undefined;
  if (body !== undefined) {
    headers['Content-Type'] = 'application/json';
    payload = JSON.stringify(body);
  }

  let response: Response;
  try {
    response = await fetch(path, { method, headers, body: payload });
  } catch {
    throw new ApiError('Could not reach the server. Check that the container is running and try again.', 0);
  }

  let parsed: unknown = null;
  const text = await response.text();
  if (text) {
    try {
      parsed = JSON.parse(text);
    } catch {
      parsed = undefined;
    }
  }

  if (!response.ok) {
    let serverMessage = '';
    if (parsed && typeof parsed === 'object' && 'error' in parsed) {
      const raw = (parsed as { error?: unknown }).error;
      if (typeof raw === 'string') serverMessage = raw;
    }

    let fallback = `Request failed with status ${response.status}.`;
    if (response.status === 401) fallback = 'Sign in required.';
    else if (response.status === 403) fallback = 'This action is not allowed.';
    else if (response.status === 404) fallback = 'The requested endpoint was not found.';
    else if (response.status >= 500) fallback = 'The server ran into a problem. Please try again.';

    throw new ApiError(serverMessage || fallback, response.status);
  }

  if (parsed === undefined) {
    throw new ApiError('The server returned an unexpected response.', response.status);
  }

  return (parsed ?? {}) as T;
}

export async function fetchStatus(): Promise<Status> {
  const raw = await apiRequest<Partial<Status>>('/api/status');
  return {
    configured: raw.configured === true,
    origin: typeof raw.origin === 'string' ? raw.origin : '',
    sync: typeof raw.sync === 'string' ? raw.sync : 'unknown',
    semantic: typeof raw.semantic === 'string' ? raw.semantic : 'unknown',
    notes: typeof raw.notes === 'number' && Number.isFinite(raw.notes) ? raw.notes : 0,
    grants: Array.isArray(raw.grants)
      ? raw.grants
          .filter((grant): grant is Grant => Boolean(grant) && typeof grant === 'object')
          .map((grant) => ({
            id: String(grant.id ?? ''),
            name: String(grant.name ?? 'Untitled grant'),
            folder: String(grant.folder ?? ''),
            permissions: Array.isArray(grant.permissions) ? grant.permissions.map(String) : [],
            kind: String(grant.kind ?? 'grant'),
          }))
      : [],
    usage: Array.isArray(raw.usage) ? raw.usage : [],
    retention: typeof raw.retention === 'number' ? raw.retention : null,
    events: Array.isArray(raw.events) ? raw.events.map(String) : [],
  };
}

export function createGrant(input: { name: string; folder: string; permissions: string[] }): Promise<{ key: string }> {
  return apiRequest<{ key: string }>('/api/grants', { method: 'POST', body: input });
}

export function editGrant(input: Omit<Grant, 'kind'>) {
  return apiRequest('/api/edit', { method: 'POST', body: input });
}

export function revokeGrant(id: string): Promise<Record<string, unknown>> {
  return apiRequest<Record<string, unknown>>('/api/revoke', { method: 'POST', body: { id } });
}

export function loginObsidian(input: LoginInput): Promise<{ vaults: string[] }> {
  return apiRequest<{ vaults: string[] }>('/api/login', { method: 'POST', body: input }).then((result) => ({
    vaults: Array.isArray(result?.vaults) ? result.vaults.map(String) : [],
  }));
}

export function connectVault(input: ConnectInput): Promise<Record<string, unknown>> {
  return apiRequest<Record<string, unknown>>('/api/connect', { method: 'POST', body: input });
}

export function reindexVault(): Promise<Record<string, unknown>> {
  return apiRequest<Record<string, unknown>>('/api/reindex', { method: 'POST', body: {} });
}

export function approveOAuth(input: ApproveInput): Promise<{ redirect: string }> {
  return apiRequest<{ redirect: string }>('/api/approve', { method: 'POST', body: input }).then((result) => {
    if (!result || typeof result.redirect !== 'string' || !result.redirect) {
      throw new ApiError('The server did not return a redirect URL.', 0);
    }
    return result;
  });
}

export function setupState() {
  return apiRequest<{ configured: boolean; claimed: boolean }>('/api/setup');
}

export function authenticate(username: string, password: string, key?: string) {
  return apiRequest(key === undefined ? '/api/sign-in' : '/api/claim', {
    method: 'POST', body: { username, password, key }
  });
}

export function logout() {
  return apiRequest('/api/logout', {method:'POST', body:{}});
}

export interface ActivityPage {
  rows: { time: string; name: string | null; outcome: string | null; event: string }[];
  names: string[];
  total: number;
  retained: number;
  retention: number;
  page: number;
  size: number;
  anchor: number;
}

export function fetchActivity(name: string, outcome: string, page: number, anchor?: number) {
  return apiRequest<ActivityPage>('/api/activity', { method: 'POST', body: { name, outcome, page, anchor } });
}

export function saveRetention(retention: number) {
  return apiRequest('/api/retention', { method: 'POST', body: { retention } });
}
