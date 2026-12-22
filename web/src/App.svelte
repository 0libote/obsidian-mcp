<script lang="ts">
  import { onMount } from 'svelte';
  import {
    ApiError,
    configured,
    clearStoredSecret,
    errorMessage,
    fetchStatus,
    getStoredSecret,
    isAuthError,
    storeSecret,
    type Status,
  } from './lib/api';
  import ConsentPage from './lib/components/ConsentPage.svelte';
  import Dashboard from './lib/components/Dashboard.svelte';

  import LockScreen from './lib/components/LockScreen.svelte';


  const isConsentRoute =
    window.location.pathname === '/authorize' || window.location.pathname === '/authorize/';

  const initialSecret = isConsentRoute ? '' : getStoredSecret();

  let secret = $state(initialSecret);
  let status = $state<Status | null>(null);
  let booting = $state(!isConsentRoute);
  let linked = $state(false);
  let unlocking = $state(false);
  let lockError = $state('');
  let bootError = $state('');

  onMount(() => {
    if (!isConsentRoute) void retryBoot();
  });

  async function unlock(value: string) {
    if (unlocking) return;
    unlocking = true;
    lockError = '';

    try {
      const next = await fetchStatus(value);
      storeSecret(value);
      secret = value;
      linked = next.configured;
      status = next;
      bootError = '';
    } catch (err) {
      if (isAuthError(err)) {
        lockError = 'That owner secret was not accepted. Check /data/owner and try again.';
      } else {
        lockError = errorMessage(err);
      }
    } finally {
      unlocking = false;
    }
  }

  async function refresh() {
    if (!secret) throw new ApiError('The owner secret is missing.', 401);
    const next = await fetchStatus(secret);
    linked = next.configured;
    status = next;
  }

  function lock() {
    clearStoredSecret();
    secret = '';
    status = null;
    lockError = '';
    bootError = '';
    unlocking = false;
    booting = false;
  }

  function expire() {
    clearStoredSecret();
    secret = '';
    status = null;
    bootError = '';
    lockError = 'Your owner session expired. Enter the owner secret to continue.';
    unlocking = false;
    booting = false;
  }

  async function retryBoot() {

    booting = true;
    bootError = '';
    try {
      linked = await configured();
      if (secret) status = await fetchStatus(secret);
    } catch (err) {
      if (isAuthError(err)) {
        expire();
      } else {
        bootError = errorMessage(err);
      }
    } finally {
      booting = false;
    }
  }
</script>

{#if isConsentRoute}
  <ConsentPage />
{:else if booting}
  <div class="state-screen" role="status">Loading…</div>
{:else if bootError && !status}
  <div class="state-screen"><button class="btn btn-secondary" onclick={retryBoot}>Connection failed. Retry</button></div>
{:else if status?.configured}
  <Dashboard {status} onRefresh={refresh} onLock={lock} onExpired={expire} />
{:else}
  <LockScreen {linked} verified={Boolean(status)} busy={unlocking} error={lockError}
    onUnlock={unlock} onRefresh={refresh} onExpired={expire} onLock={lock} />
{/if}

<style>
  .state-screen { min-height: 100dvh; display:grid; place-items:center; color:var(--muted); }
</style>
