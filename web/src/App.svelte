<script lang="ts">
  import { onMount } from 'svelte';
  import {
    ApiError,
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
  import Icon from './lib/components/Icon.svelte';
  import LockScreen from './lib/components/LockScreen.svelte';
  import Logo from './lib/components/Logo.svelte';

  const isConsentRoute =
    window.location.pathname === '/authorize' || window.location.pathname === '/authorize/';

  const initialSecret = isConsentRoute ? '' : getStoredSecret();

  let secret = $state(initialSecret);
  let status = $state<Status | null>(null);
  let booting = $state(!isConsentRoute && Boolean(initialSecret));
  let unlocking = $state(false);
  let lockError = $state('');
  let bootError = $state('');

  async function loadInitial(token: string) {
    try {
      status = await fetchStatus(token);
      bootError = '';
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

  onMount(() => {
    if (isConsentRoute || !initialSecret) return;
    void loadInitial(initialSecret);
  });

  async function unlock(value: string) {
    if (unlocking) return;
    unlocking = true;
    lockError = '';

    try {
      const next = await fetchStatus(value);
      storeSecret(value);
      secret = value;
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
    if (!secret || booting) return;
    booting = true;
    bootError = '';
    try {
      status = await fetchStatus(secret);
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
  <div class="state-screen">
    <div class="state-card card">
      <div class="state-icon"><Logo size={42} showWordmark={false} /></div>
      <h1>Checking your session</h1>
      <p>Connecting to your Obsidian MCP server…</p>
      <div class="state-loading"><span class="spinner"></span> Verifying owner access</div>
    </div>
  </div>
{:else if bootError && !status}
  <div class="state-screen">
    <div class="state-card card">
      <div class="state-icon error"><Icon name="alert-circle" size={24} /></div>
      <p class="eyebrow">Connection problem</p>
      <h1>Can't reach your server</h1>
      <p>{bootError}</p>
      <div class="alert alert-error" role="alert">
        <Icon name="alert-circle" size={16} />
        <span>Your saved owner secret is still in this tab. Try again, or clear it and enter a new one.</span>
      </div>
      <div class="state-actions">
        <button type="button" class="btn btn-primary" onclick={retryBoot}>
          <Icon name="refresh" size={16} />
          Try again
        </button>
        <button type="button" class="btn btn-secondary" onclick={lock}>Use a different secret</button>
      </div>
    </div>
  </div>
{:else if status}
  <Dashboard {status} onRefresh={refresh} onLock={lock} onExpired={expire} />
{:else}
  <LockScreen busy={unlocking} error={lockError} onUnlock={unlock} />
{/if}

<style>
  .state-screen {
    display: flex;
    align-items: center;
    justify-content: center;
    min-height: 100dvh;
    padding: 24px;
  }

  .state-card {
    display: flex;
    flex-direction: column;
    align-items: center;
    width: 100%;
    max-width: 440px;
    padding: 32px 28px;
    text-align: center;
    border-radius: 24px;
    background: linear-gradient(180deg, rgba(23, 25, 40, 0.94) 0%, rgba(13, 16, 26, 0.97) 100%);
  }

  .state-icon {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    width: 58px;
    height: 58px;
    margin-bottom: 18px;
    border-radius: 17px;
    background: rgba(139, 123, 247, 0.1);
    border: 1px solid rgba(139, 123, 247, 0.24);
  }

  .state-icon.error {
    color: #fca5a5;
    background: rgba(248, 113, 113, 0.09);
    border-color: rgba(248, 113, 113, 0.22);
  }

  .state-card h1 {
    margin-top: 5px;
    color: var(--text);
    font-size: 22px;
    font-weight: 650;
    letter-spacing: -0.03em;
    line-height: 1.2;
  }

  .state-card > p:not(.eyebrow) {
    margin-top: 8px;
    color: var(--muted);
    font-size: 13.25px;
    line-height: 1.6;
  }

  .state-loading {
    display: inline-flex;
    align-items: center;
    gap: 9px;
    margin-top: 20px;
    color: var(--text-soft);
    font-size: 12.5px;
    font-weight: 550;
  }

  .state-card :global(.alert) {
    width: 100%;
    margin-top: 18px;
    text-align: left;
  }

  .state-actions {
    display: flex;
    flex-wrap: wrap;
    justify-content: center;
    gap: 9px;
    width: 100%;
    margin-top: 18px;
  }
</style>
