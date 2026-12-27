<script lang="ts">
  import { onMount } from 'svelte';
  import { errorMessage, isAuthError, reindexVault, revokeGrant, saveRetention, type Grant, type Status } from '../api';
  import Activity from './Activity.svelte';
  import CopyButton from './CopyButton.svelte';
  import GrantDialog from './GrantDialog.svelte';
  import Icon from './Icon.svelte';
  import Logo from './Logo.svelte';

  interface Props {
    status: Status;
    onRefresh: () => Promise<void>;
    onLock: () => void;
    onExpired: () => void;
  }

  let { status, onRefresh, onLock, onExpired }: Props = $props();
  let editor = $state<Grant | 'new' | null>(null);
  let busy = $state('');
  let error = $state('');
  let stale = $state(false);
  let expanded = $state(false);
  const endpoint = $derived((status.origin || window.location.origin) + '/mcp');

  async function refresh() {
    try {
      await onRefresh();
      stale = false;
    } catch (err) {
      if (isAuthError(err)) onExpired();
      else stale = true;
    }
  }

  async function run(action: string, operation?: () => Promise<unknown>) {
    if (busy) return;
    busy = action;
    if (action !== 'auto') error = '';
    try {
      if (operation) await operation();
      await refresh();
    } catch (err) {
      if (isAuthError(err)) onExpired();
      else error = errorMessage(err);
    } finally {
      busy = '';
    }
  }

  function changeLimit(select: HTMLSelectElement) {
    if (status.retention === null || busy) return;
    const limit = Number(select.value);
    select.value = String(status.retention);
    if (limit < status.retention && !confirm(`Keep only the latest ${limit.toLocaleString()} activity events across all connections? Any events beyond this limit will be permanently deleted now. Your notes will stay intact.`)) return;
    void run('retention', () => saveRetention(limit));
  }

  function revoke(grant: Grant) {
    if (confirm(`Revoke access for “${grant.name}”?`)) {
      void run('revoke', () => revokeGrant(grant.id));
    }
  }

  onMount(() => {
    function update() {
      if (!document.hidden && !editor) void run('auto');
    }
    const timer = setInterval(update, 15000);
    document.addEventListener('visibilitychange', update);
    return () => {
      clearInterval(timer);
      document.removeEventListener('visibilitychange', update);
    };
  });
</script>

<div class="dashboard">
  <header>
    <div class="bar">
      <h1><Logo size={27} /></h1>
      <button class="quiet" onclick={onLock}>Sign out</button>
    </div>
  </header>

  <main>
    {#if stale}<p role="alert">Refresh failed. These details may be out of date.</p>{/if}
    {#if error}<p role="alert">{error}</p>{/if}
    <section>
      <div class="bar">
        <h2>Connection</h2>
        <button class="quiet" disabled={!!busy} onclick={() => run('refresh')}>
          <Icon name="refresh" size={14} />{busy === 'refresh' ? 'Refreshing…' : 'Refresh'}
        </button>
      </div>
      <dl>
        <div class="row">
          <dt>MCP URL</dt>
          <dd><code>{endpoint}</code><CopyButton value={endpoint} label="Copy" /></dd>
        </div>
        <div class="row"><dt>Obsidian Sync</dt><dd>{status.sync}</dd></div>
        <div class="row">
          <dt>Semantic search</dt>
          <dd>{status.semantic === 'lexical' ? 'Unavailable · keyword search only' : status.semantic}</dd>
          <dt>Notes indexed</dt>
          <dd>{status.notes.toLocaleString()}<button disabled={!!busy} onclick={() => run('index', reindexVault)}>{busy === 'index' ? 'Reindexing…' : 'Reindex'}</button></dd>
        </div>
      </dl>
    </section>

    <section>
      <div class="bar">
        <h2>Client access</h2>
        <button class="primary" disabled={!!busy} onclick={() => editor = 'new'}>New API key</button>
      </div>
      {#each status.grants as grant (grant.id)}
        <div class="grant">
          <div><strong>{grant.name}</strong><small>{grant.kind}</small></div>
          <div><code>{grant.folder || '/'}</code><small>{grant.permissions.join(', ')}</small></div>
          <div class="actions">
            <button disabled={!!busy} onclick={() => editor = grant}>Edit</button>
            <button disabled={!!busy} onclick={() => revoke(grant)}>Revoke</button>
          </div>
        </div>
      {:else}
        <p>No API keys or OAuth clients.</p>
      {/each}
    </section>

    <section>
      <div class="bar">
        <h2>Recent activity</h2>
        <button class="quiet" aria-expanded={expanded} onclick={() => expanded = !expanded}>{expanded ? 'Show less' : 'View history'}</button>
      </div>
      <div class="retention">
        <label>
          Keep the latest
          <select aria-describedby="retention-help" disabled={!!busy || status.retention === null} value={String(status.retention)} onchange={(e) => changeLimit(e.currentTarget)}>
            {#if status.retention === null}<option value="null">Unavailable</option>{/if}
            {#each [500, 1000, 5000, 10000, 50000] as limit}
              <option value={String(limit)}>{limit.toLocaleString()} events</option>
            {/each}
          </select>
        </label>
        <small id="retention-help">All connections share this limit. Older activity is deleted automatically. Your notes are unaffected.</small>
      </div>
      {#if expanded}
        {#key status.retention}
          <Activity {onExpired} />
        {/key}
      {:else}
        {#each status.events.slice(0, 5) as event}
          <div class="event">
            <time>{event.slice(0, 23)}</time>
            <span>{event.slice(23).trim()}</span>
          </div>
        {:else}
          <p>No activity recorded.</p>
        {/each}
      {/if}
    </section>
    <section>
      <div class="bar">
        <h2>MCP usage</h2>
        <small>All clients · All time</small>
      </div>
      <div class="usage">
        <table aria-label="MCP usage">
          <thead>
            <tr><th>Operation</th><th>Calls</th><th>Failed</th><th>Denied</th><th>Avg (ms)</th><th>Max (ms)</th></tr>
          </thead>
          <tbody>
            {#each status.usage as row (row.operation)}
              <tr>
                <th scope="row"><code>{row.operation}</code></th>
                <td>{row.calls.toLocaleString()}</td>
                <td class={{ issue: row.failures > 0 }}>{row.failures.toLocaleString()}</td>
                <td class={{ issue: row.denials > 0 }}>{row.denials.toLocaleString()}</td>
                <td>{row.avgMs?.toFixed(3) ?? '—'}</td>
                <td>{row.maxMs?.toFixed(3) ?? '—'}</td>
              </tr>
            {/each}
          </tbody>
        </table>
      </div>
    </section>
  </main>
  {#if editor}
    <GrantDialog grant={editor === 'new' ? undefined : editor} onDismiss={() => editor = null} onRefresh={refresh} {onExpired} />
  {/if}
</div>

<style>
  .dashboard {
    --line: #303135;
    --muted: #aaacb4;
    min-height: 100dvh;
    background: #101113;
    color: #ececef;
    font-size: 14px;
  }
  header { border-bottom: 1px solid var(--line); }
  header .bar, main { width: min(840px, 100% - 40px); margin: auto; }
  header .bar { min-height: 62px; }
  h1, h2 { font-size: 17px; font-weight: 600; letter-spacing: -.025em; }
  h1 { display: flex; }
  main { padding: 12px 0 60px; }
  section { margin-top: 36px; }
  .bar, dd, button { display: flex; align-items: center; justify-content: space-between; gap: 12px; }
  section .bar { border-bottom: 1px solid #404145; padding-bottom: 10px; }
  dl, dd { margin: 0; }
  .row, .grant, .event { display: grid; align-items: center; gap: 16px; grid-template-columns: 180px minmax(0,1fr); }
  .retention { margin-top: 14px; padding: 12px 14px; background: #191a1d; border: 1px solid var(--line); border-radius: 8px; }
  .retention label { display: flex; align-items: center; flex-wrap: wrap; gap: 8px; font-weight: 500; }
  .retention small { margin-top: 6px; line-height: 1.5; }
  .row, .grant, .event, p { padding: 14px 0; border-bottom: 1px solid var(--line); }
  dt, p, time, small { color: var(--muted); }
  time { font-size: 13px; font-variant-numeric: tabular-nums; }
  small { display: block; margin-top: 3px; font-size: 13px; }
  code { font-size: 13px; }
  dd, .grant > div, .event span { min-width: 0; overflow-wrap: anywhere; }
  .grant { grid-template-columns: minmax(0, 1fr) minmax(0, 2fr) auto; }
  .actions { display: flex; gap: 8px; }
  .usage { overflow-x: auto; }
  table { width: 100%; border-collapse: collapse; font-variant-numeric: tabular-nums; }
  th, td { padding: 10px 0 10px 16px; text-align: right; white-space: nowrap; border-bottom: 1px solid var(--line); }
  th { font-weight: 500; }
  th:first-child { text-align: left; padding-left: 0; }
  thead { color: var(--muted); font-size: 13px; }
  .issue, [role=alert] { color: #ffadad; }
  select { cursor: pointer; }
  select, button, .dashboard :global(.copy-btn) {
    border: 1px solid #424349; background: #202124; color: inherit; box-shadow: none;
    border-radius: 6px; padding: 6px 11px; flex-shrink: 0; font-size: 13px; font-weight: 500;
    line-height: 1.45; height: auto; gap: 6px;
  }
  .quiet { background: none; border-color: transparent; color: #c5c6cc; margin-right: -10px; }
  .primary { background: #b6a4ff; color: #18142c; border-color: transparent; font-weight: 600; }
  button:hover, .dashboard :global(.copy-btn:hover) { filter: brightness(1.22); }
  button:disabled { opacity: .65; }
  @media(max-width: 600px) {
    main { padding-top: 0; }
    section { margin-top: 24px; }
    .row, .event { grid-template-columns: 1fr; gap: 6px; }
    dt { font-size: 13px; }
    .grant { grid-template-columns: minmax(0,1fr) auto; gap: 6px 12px; }
    .actions { grid-column: 2; grid-row: 1 / 3; }
  }
</style>
