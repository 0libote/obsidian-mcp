<script lang="ts">
  import { tick } from 'svelte';
  import {
    approveOAuth,
    clearStoredSecret,
    errorMessage,
    getStoredSecret,
    isAuthError,
    storeSecret,
  } from '../api';
  import { DEFAULT_PERMISSIONS, PERMISSIONS, type Permission } from '../permissions';
  import CopyButton from './CopyButton.svelte';
  import Icon from './Icon.svelte';
  import Logo from './Logo.svelte';
  import PermissionPicker from './PermissionPicker.svelte';

  const query = window.location.search;
  const params = new URLSearchParams(query);
  const clientId = params.get('client_id') ?? '';
  const redirectUri = params.get('redirect_uri') ?? '';
  const missingRequest = !clientId || !redirectUri;
  const storedSecret = getStoredSecret();

  let folder = $state('/');
  let permissions = $state<Permission[]>([...DEFAULT_PERMISSIONS]);
  let usingStoredSecret = $state(Boolean(storedSecret));
  let secret = $state(storedSecret);
  let showSecret = $state(false);
  let busy = $state(false);
  let redirecting = $state(false);
  let error = $state('');
  let secretInput: HTMLInputElement | undefined = $state();

  async function handleUseDifferentSecret() {
    usingStoredSecret = false;
    secret = '';
    showSecret = false;
    error = '';
    await tick();
    secretInput?.focus();
  }

  async function handleApprove(event: SubmitEvent) {
    event.preventDefault();
    if (busy) return;
    error = '';

    if (missingRequest) {
      error = 'This authorization request is missing required details.';
      return;
    }

    const trimmedFolder = folder.trim();
    if (!trimmedFolder) {
      error = 'Enter a folder to scope this access, or use / for the entire vault.';
      return;
    }

    if (permissions.length === 0) {
      error = 'Select at least one permission to approve.';
      return;
    }

    const token = secret.trim();
    if (!token) {
      error = 'Enter the owner secret to approve this request.';
      secretInput?.focus();
      return;
    }

    busy = true;
    try {
      const result = await approveOAuth(
        {
          query,
          folder: trimmedFolder,
          permissions: [...permissions],
        },
        token,
      );

      storeSecret(token);
      redirecting = true;
      window.location.assign(result.redirect);
    } catch (err) {
      if (isAuthError(err)) {
        if (usingStoredSecret) clearStoredSecret();
        usingStoredSecret = false;
        secret = '';
        showSecret = false;
        error = 'That owner secret was not accepted. Read it again from /data/owner and retry.';
        await tick();
        secretInput?.focus();
      } else {
        error = errorMessage(err);
      }
    } finally {
      if (!redirecting) busy = false;
    }
  }

  function handleDeny() {
    if (!busy) window.location.replace('/');
  }
</script>

<div class="consent-screen">
  <header class="consent-top">
    <Logo size={34} />
    <span class="secure-pill"><Icon name="lock" size={13} /> Secure consent</span>
  </header>

  <main class="consent-card card">
    <div class="card-glow" aria-hidden="true"></div>

    <div class="consent-head">
      <div class="consent-mark">
        <Icon name="shield-check" size={24} />
      </div>
      <div class="consent-head-copy">
        <p class="eyebrow">OAuth authorization</p>
        <h1>Allow this client to access your vault?</h1>
        <p class="consent-sub">Review the request, then choose exactly which folder and actions you want to allow.</p>
      </div>
    </div>

    <div class="request-panel" aria-label="Authorization request">
      <div class="request-row">
        <span class="request-label">Client ID</span>
        <div class="request-value">
          <code class={clientId ? '' : 'missing'}>{clientId || 'Missing from request'}</code>
          {#if clientId}
            <CopyButton value={clientId} ariaLabel="Copy client ID" />
          {/if}
        </div>
      </div>
      <div class="request-row">
        <span class="request-label">Redirect URI</span>
        <div class="request-value">
          <code class={redirectUri ? '' : 'missing'}>{redirectUri || 'Missing from request'}</code>
          {#if redirectUri}
            <CopyButton value={redirectUri} ariaLabel="Copy redirect URI" />
          {/if}
        </div>
      </div>
    </div>

    {#if missingRequest}
      <div class="alert alert-error" role="alert">
        <Icon name="alert-circle" size={16} />
        <span>This authorization link is incomplete. Return to the client and start the connection again.</span>
      </div>
    {/if}

    <form class="consent-form" onsubmit={handleApprove} novalidate>
      <div class="field">
        <label class="field-label" for="consent-folder">Folder scope</label>
        <div class="input-wrap">
          <span class="input-icon"><Icon name="folder" size={16} /></span>
          <input
            id="consent-folder"
            class="input mono-input"
            type="text"
            bind:value={folder}
            placeholder="/"
            autocomplete="off"
            autocapitalize="off"
            spellcheck="false"
            disabled={busy}
          />
        </div>
        <p class="field-hint">The client can only reach notes inside this folder. Use <code>/</code> for the entire vault.</p>
      </div>

      <div class="field">
        <div class="field-label-row">
          <span class="field-label">Permissions</span>
          <span class="perm-count">{permissions.length} of {PERMISSIONS.length} selected</span>
        </div>
        <PermissionPicker
          value={permissions}
          onChange={(next) => (permissions = next)}
          showDescriptions
          disabled={busy}
        />
      </div>

      <div class="owner-panel">
        {#if usingStoredSecret}
          <div class="owner-session">
            <span class="owner-session-icon"><Icon name="shield-check" size={17} /></span>
            <div class="owner-session-copy">
              <strong>Owner secret loaded</strong>
              <span>Using the owner session from this tab.</span>
            </div>
            <button type="button" class="text-link owner-change" onclick={handleUseDifferentSecret} disabled={busy}>
              Change
            </button>
          </div>
        {:else}
          <div class="field">
            <label class="field-label" for="consent-owner-secret">Owner secret</label>
            <div class="secret-input compact">
              <span class="leading-icon"><Icon name="key" size={16} /></span>
              <input
                id="consent-owner-secret"
                type={showSecret ? 'text' : 'password'}
                bind:value={secret}
                bind:this={secretInput}
                placeholder="Enter the owner secret to approve"
                autocomplete="current-password"
                autocapitalize="off"
                spellcheck="false"
                disabled={busy}
              />
              <button
                type="button"
                class="reveal-btn"
                onclick={() => (showSecret = !showSecret)}
                aria-label={showSecret ? 'Hide owner secret' : 'Show owner secret'}
                aria-pressed={showSecret}
                disabled={busy}
              >
                <Icon name={showSecret ? 'eye-off' : 'eye'} size={17} />
              </button>
            </div>
            <p class="field-hint">
              Only the owner can approve access. Read it on your server with
              <code>docker compose exec obsidian-mcp cat /data/owner</code>.
            </p>
          </div>
        {/if}
      </div>

      {#if error}
        <div class="alert alert-error" role="alert">
          <Icon name="alert-circle" size={16} />
          <span>{error}</span>
        </div>
      {/if}

      <div class="consent-actions">
        <button type="button" class="btn btn-secondary btn-lg deny-btn" onclick={handleDeny} disabled={busy || !redirectUri}>
          Deny
        </button>
        <button type="submit" class="btn btn-primary btn-lg approve-btn" disabled={busy || missingRequest}>
          {#if busy}
            <span class="spinner"></span>
            <span>{redirecting ? 'Redirecting…' : 'Approving…'}</span>
          {:else}
            <Icon name="shield-check" size={17} />
            <span>Approve access</span>
          {/if}
        </button>
      </div>

      <p class="consent-foot">
        <Icon name="lock" size={13} />
        You can revoke this access at any time from the dashboard.
      </p>
    </form>
  </main>

  <p class="consent-footer">Obsidian MCP <span></span> Self-hosted authorization</p>
</div>

<style>
  .consent-screen {
    position: relative;
    display: flex;
    flex-direction: column;
    align-items: center;
    min-height: 100dvh;
    padding: 26px 24px 30px;
    overflow: hidden;
  }

  .consent-screen::before {
    content: '';
    position: absolute;
    top: -280px;
    left: 50%;
    width: 780px;
    height: 640px;
    border-radius: 50%;
    background: radial-gradient(circle, rgba(124, 108, 240, 0.2), transparent 67%);
    transform: translateX(-50%);
    pointer-events: none;
  }

  .consent-screen::after {
    content: '';
    position: absolute;
    right: -240px;
    bottom: -280px;
    width: 620px;
    height: 620px;
    border-radius: 50%;
    background: radial-gradient(circle, rgba(16, 185, 129, 0.08), transparent 68%);
    pointer-events: none;
  }

  .consent-top {
    position: relative;
    z-index: 1;
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 16px;
    width: 100%;
    max-width: 664px;
    margin-bottom: 24px;
  }

  .secure-pill {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    height: 27px;
    padding: 0 10px;
    color: var(--text-soft);
    background: rgba(255, 255, 255, 0.04);
    border: 1px solid var(--border);
    border-radius: 999px;
    font-size: 11px;
    font-weight: 600;
    letter-spacing: 0.01em;
  }

  .consent-card {
    position: relative;
    z-index: 1;
    width: 100%;
    max-width: 664px;
    padding: 30px;
    overflow: hidden;
    border-radius: 24px;
    background: linear-gradient(180deg, rgba(22, 25, 40, 0.95) 0%, rgba(13, 16, 26, 0.97) 100%);
    border-color: rgba(255, 255, 255, 0.09);
  }

  .card-glow {
    position: absolute;
    top: -180px;
    right: -120px;
    width: 360px;
    height: 360px;
    border-radius: 50%;
    background: radial-gradient(circle, rgba(139, 123, 247, 0.17), transparent 68%);
    pointer-events: none;
  }

  .consent-head {
    position: relative;
    display: flex;
    align-items: flex-start;
    gap: 15px;
  }

  .consent-mark {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    flex: 0 0 auto;
    width: 48px;
    height: 48px;
    color: #d5ceff;
    background: linear-gradient(180deg, rgba(139, 123, 247, 0.26), rgba(139, 123, 247, 0.1));
    border: 1px solid rgba(139, 123, 247, 0.32);
    border-radius: 14px;
    box-shadow:
      inset 0 1px 0 rgba(255, 255, 255, 0.12),
      0 12px 26px -14px rgba(124, 108, 240, 0.7);
  }

  .consent-head-copy {
    min-width: 0;
  }

  .consent-head h1 {
    margin-top: 5px;
    color: var(--text);
    font-size: clamp(23px, 3vw, 28px);
    font-weight: 660;
    letter-spacing: -0.035em;
    line-height: 1.17;
  }

  .consent-sub {
    margin-top: 8px;
    color: var(--muted);
    font-size: 13.25px;
    line-height: 1.6;
  }

  .request-panel {
    position: relative;
    margin-top: 22px;
    background: rgba(5, 7, 12, 0.55);
    border: 1px solid var(--border);
    border-radius: 15px;
    overflow: hidden;
  }

  .request-row {
    display: grid;
    grid-template-columns: 98px minmax(0, 1fr);
    align-items: start;
    gap: 12px;
    padding: 12px 14px;
  }

  .request-row + .request-row {
    border-top: 1px solid var(--border);
  }

  .request-label {
    padding-top: 5px;
    color: var(--faint);
    font-size: 10px;
    font-weight: 700;
    letter-spacing: 0.09em;
    line-height: 1.4;
    text-transform: uppercase;
  }

  .request-value {
    display: flex;
    align-items: flex-start;
    gap: 8px;
    min-width: 0;
  }

  .request-value code {
    flex: 1;
    min-width: 0;
    padding-top: 3px;
    color: #dfe2f2;
    font-size: 11.75px;
    line-height: 1.55;
    overflow-wrap: anywhere;
    word-break: break-word;
    user-select: all;
  }

  .request-value code.missing {
    color: #fca5a5;
    font-family: var(--font-sans);
    font-size: 12.5px;
  }

  .request-value :global(.copy-btn) {
    width: 30px;
    height: 30px;
    border-radius: 8px;
  }

  .consent-form {
    position: relative;
    display: flex;
    flex-direction: column;
    gap: 18px;
    margin-top: 22px;
  }

  .mono-input {
    font-family: var(--font-mono);
    font-size: 12.5px;
  }

  .perm-count {
    color: var(--faint);
    font-size: 11px;
    font-weight: 550;
  }

  .owner-panel {
    padding-top: 2px;
  }

  .owner-session {
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 11px 12px;
    background: rgba(52, 211, 153, 0.055);
    border: 1px solid rgba(52, 211, 153, 0.19);
    border-radius: 12px;
  }

  .owner-session-icon {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    flex: 0 0 auto;
    width: 30px;
    height: 30px;
    color: var(--emerald-bright);
    background: rgba(52, 211, 153, 0.11);
    border-radius: 9px;
  }

  .owner-session-copy {
    display: flex;
    flex: 1;
    flex-direction: column;
    min-width: 0;
  }

  .owner-session-copy strong {
    color: #b6f5db;
    font-size: 12.25px;
    font-weight: 630;
    line-height: 1.35;
  }

  .owner-session-copy span {
    color: #78b9a3;
    font-size: 11px;
    line-height: 1.4;
  }

  .owner-change {
    flex: 0 0 auto;
    font-size: 11.5px;
  }

  .consent-actions {
    display: flex;
    align-items: center;
    gap: 10px;
    margin-top: 2px;
  }

  .deny-btn {
    flex: 0 0 auto;
    min-width: 96px;
  }

  .approve-btn {
    flex: 1;
  }

  .consent-foot {
    display: flex;
    align-items: center;
    justify-content: center;
    gap: 6px;
    color: var(--faint);
    font-size: 11px;
    line-height: 1.5;
    text-align: center;
  }

  .consent-footer {
    position: relative;
    z-index: 1;
    display: flex;
    align-items: center;
    gap: 8px;
    margin-top: 22px;
    color: var(--faint);
    font-size: 11.5px;
  }

  .consent-footer span {
    width: 3px;
    height: 3px;
    border-radius: 50%;
    background: var(--faint);
    opacity: 0.7;
  }

  @media (max-width: 600px) {
    .consent-screen {
      padding: 18px 12px 24px;
    }

    .consent-top {
      margin-bottom: 18px;
      padding: 0 4px;
    }

    .consent-card {
      padding: 20px 17px;
      border-radius: 20px;
    }

    .consent-head {
      gap: 11px;
    }

    .consent-mark {
      width: 42px;
      height: 42px;
      border-radius: 12px;
    }

    .consent-head h1 {
      font-size: 22px;
    }

    .consent-sub {
      font-size: 12.5px;
    }

    .request-row {
      grid-template-columns: minmax(0, 1fr);
      gap: 5px;
      padding: 11px 12px;
    }

    .request-label {
      padding-top: 0;
    }

    .consent-form {
      gap: 16px;
      margin-top: 18px;
    }

    .owner-session {
      flex-wrap: wrap;
    }

    .owner-change {
      margin-left: 40px;
    }

    .consent-actions {
      gap: 8px;
    }

    .deny-btn {
      min-width: 82px;
      padding-left: 12px;
      padding-right: 12px;
    }

    .approve-btn {
      padding-left: 12px;
      padding-right: 12px;
    }

    .consent-footer {
      margin-top: 18px;
      font-size: 11px;
    }
  }

  @media (max-width: 360px) {
    .consent-card {
      padding: 18px 14px;
    }

    .secure-pill {
      display: none;
    }
  }
</style>
