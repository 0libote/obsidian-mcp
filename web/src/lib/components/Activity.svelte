<script lang="ts">
  import { onMount } from 'svelte';
  import { errorMessage, fetchActivity, isAuthError, saveRetention, type ActivityPage } from '../api';

  let { onExpired }: { onExpired: () => void } = $props();
  let history = $state<ActivityPage>();
  let name = $state('');
  let outcome = $state('');
  let busy = $state(false);
  let error = $state('');
  const last = $derived(history ? Math.max(0, Math.ceil(history.total / history.size) - 1) : 0);

  async function load(page = 0, anchor?: number, retention?: number) {
    if (busy) return;
    busy = true;
    error = '';
    try {
      if (retention) await saveRetention(retention);
      history = await fetchActivity(name, outcome, page, anchor);
    } catch (err) {
      if (isAuthError(err)) onExpired();
      else error = errorMessage(err);
    } finally {
      busy = false;
    }
  }

  function goTo(page: number) {
    if (history) void load(page, history.anchor);
  }

  function changeLimit(select: HTMLSelectElement) {
    if (!history) return;
    const limit = Number(select.value);
    select.value = String(history.retention);
    if (limit < history.retention && !confirm(`Keep only the newest ${limit.toLocaleString()} events across all connections? Older events will be permanently deleted.`)) return;
    void load(0, undefined, limit);
  }

  onMount(() => { void load(); });
</script>

<div class="controls">
  <label>Connection
    <select disabled={busy} value={name} onchange={(e) => { name = e.currentTarget.value; void load(); }}>
      <option value="">All connections</option>
      {#if name && !history?.names.includes(name)}<option value={name}>{name}</option>{/if}
      {#each history?.names ?? [] as client}
        <option value={client}>{client}</option>
      {/each}
    </select>
  </label>
  <label>Outcome
    <select disabled={busy} value={outcome} onchange={(e) => { outcome = e.currentTarget.value; void load(); }}>
      <option value="">All outcomes</option>
      <option value="ok">Successful</option>
      <option value="failed">Failed</option>
      <option value="denied">Denied</option>
    </select>
  </label>
  <label>Keep across all connections
    <select disabled={busy || !history} value={String(history?.retention)} onchange={(e) => changeLimit(e.currentTarget)}>
      {#each [500, 1000, 5000, 10000, 50000] as limit}
        <option value={String(limit)}>{limit.toLocaleString()} events</option>
      {/each}
    </select>
  </label>
  <button disabled={busy} onclick={() => load()}>Refresh</button>
</div>
{#if error}
  <p role="alert">{error}</p>
{:else if history}
  <nav aria-label="Activity pages">
    <span role="status">
      {#if history.total}
        {history.page * history.size + 1}–{history.page * history.size + history.rows.length} of {history.total.toLocaleString()}
      {:else}
        No matching events
      {/if}
    </span>
    <div>
      <button disabled={busy || !history.page} onclick={() => goTo(0)}>First</button>
      <button disabled={busy || !history.page} onclick={() => goTo((history?.page ?? 0) - 1)}>Previous</button>
      <button disabled={busy || history.page >= last} onclick={() => goTo((history?.page ?? 0) + 1)}>Next</button>
      <button disabled={busy || history.page >= last} onclick={() => goTo(last)}>Last</button>
    </div>
  </nav>
  {#each history.rows as row}
    <div class="entry">
      <time>{row.time} UTC</time>
      <strong>{row.name ?? '—'}</strong>
      <span class={{ issue: row.outcome === 'failed' || row.outcome === 'denied' }}>{row.event}</span>
    </div>
  {/each}
{:else}
  <p role="status">Loading activity…</p>
{/if}

<style>
  .controls, nav, nav div { display: flex; align-items: end; flex-wrap: wrap; gap: 10px; }
  .controls { padding-top: 16px; }
  label { display: grid; gap: 5px; min-width: 0; flex: 1 1 170px; }
  label, time, nav { color: var(--muted); font-size: 13px; }
  select, button { min-width: 0; border: 1px solid #424349; background: #202124; color: #ececef; border-radius: 6px; padding: 7px 9px; font-size: 13px; cursor: pointer; }
  button:disabled, select:disabled { opacity: .55; cursor: default; }
  button:enabled:hover, select:enabled:hover { border-color: var(--muted); }
  nav { align-items: center; justify-content: space-between; padding: 14px 0; border-bottom: 1px solid var(--line); }
  nav div { gap: 5px; }
  .entry { display: grid; grid-template-columns: 180px minmax(0, 1fr) minmax(0, 2fr); gap: 12px; align-items: center; padding: 12px 0; border-bottom: 1px solid var(--line); overflow-wrap: anywhere; }
  time, nav { font-variant-numeric: tabular-nums; }
  strong { font-weight: 500; }
  .issue, [role=alert] { color: #ffadad; }
  @media (max-width: 600px) {
    .entry { grid-template-columns: 1fr; gap: 3px; }
  }
</style>
