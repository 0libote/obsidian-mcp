<script lang="ts">
  import { onMount } from 'svelte';
  import { authenticate, errorMessage, fetchStatus, isAuthError, logout, setupState, type Status } from './lib/api';
  import ConsentPage from './lib/components/ConsentPage.svelte';
  import Dashboard from './lib/components/Dashboard.svelte';
  import LockScreen from './lib/components/LockScreen.svelte';

  const consent = window.location.pathname === '/authorize';
  let status = $state<Status | null>(null);
  let claimed = $state(false);
  let booting = $state(true);
  let error = $state('');
  let failed = $state(false);

  onMount(() => {
    try { sessionStorage.removeItem('obsidian-mcp:owner-secret'); } catch {}
    void boot();
  });

  async function boot() {
    booting = true;
    failed = false;
    try {
      claimed = (await setupState()).claimed;
      if (claimed) await refresh();
    } catch (err) {
      failed = !isAuthError(err);
    } finally {
      booting = false;
    }
  }

  let sessionRevision = 0;

  async function refresh() {
    const revision = sessionRevision;
    const next = await fetchStatus();
    if (revision === sessionRevision) status = next;
  }

  async function unlock(username: string, password: string, key?: string) {
    error = '';
    await authenticate(username, password, key);
    claimed = true;
    await refresh();
  }

  function expire() {
    sessionRevision++;
    status = null;
    error = 'Your session expired. Sign in again.';
  }

  async function signOut() {
    try {
      await logout();
      sessionRevision++;
      status = null;
      error = '';
    } catch (err) {
      error = errorMessage(err);
    }
  }
</script>

{#if booting}
  <div class="state-screen" role="status">Loading…</div>
{:else if failed}
  <div class="state-screen"><button class="btn btn-secondary" onclick={boot}>Connection failed. Retry</button></div>
{:else if status && consent}
  <ConsentPage onExpired={expire} />
{:else if status?.configured}
  {#if error}<p role="alert">{error}</p>{/if}
  <Dashboard {status} onRefresh={refresh} onLock={signOut} onExpired={expire} />
{:else}
  <LockScreen {claimed} verified={Boolean(status)} {error}
    onUnlock={unlock} onRefresh={refresh} onExpired={expire} onLock={signOut} />
{/if}

<style>
  .state-screen { min-height: 100dvh; display:grid; place-items:center; color:var(--muted); }
</style>
