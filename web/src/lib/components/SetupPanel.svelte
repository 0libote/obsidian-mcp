<script lang="ts">
  import { connectVault, errorMessage, isAuthError, loginObsidian } from '../api';
  import Icon from './Icon.svelte';

  interface Props {
    onRefresh: () => Promise<void>;
    onExpired: () => void;
  }

  let { onRefresh, onExpired }: Props = $props();

  let email = $state('');
  let password = $state('');
  let mfa = $state('');
  let vaults = $state<string[]>([]);
  let selectedVault = $state('');
  let vaultPassword = $state('');
  let write = $state(false);

  let loginBusy = $state(false);
  let loginError = $state('');
  let loginStatus = $state<{ tone: 'success' | 'info'; text: string } | null>(null);

  let connectBusy = $state(false);
  let connectError = $state('');
  let connectSuccess = $state('');

  async function handleLogin(event: SubmitEvent) {
    event.preventDefault();
    if (loginBusy) return;

    loginError = '';
    loginStatus = null;
    connectError = '';
    connectSuccess = '';

    if (!email.trim()) {
      loginError = 'Enter the email for your Obsidian account.';
      return;
    }
    if (!password) {
      loginError = 'Enter your Obsidian account password.';
      return;
    }

    loginBusy = true;
    try {
      const result = await loginObsidian({
        email: email.trim(),
        password,
        mfa: mfa.trim(),
      });

      vaults = result.vaults;
      selectedVault = vaults[0] ?? '';
      password = '';
      mfa = '';

      if (vaults.length === 0) {
        loginStatus = { tone: 'info', text: 'No vaults were found for this account.' };
      } else if (vaults.length === 1) {
        loginStatus = { tone: 'success', text: '1 vault found. Connect it below.' };
      } else {
        loginStatus = { tone: 'success', text: `${vaults.length} vaults found. Choose one below.` };
      }
    } catch (err) {
      if (isAuthError(err)) {
        onExpired();
        return;
      }
      loginError = errorMessage(err);
    } finally {
      loginBusy = false;
    }
  }

  async function handleConnect(event: SubmitEvent) {
    event.preventDefault();
    if (connectBusy) return;

    connectError = '';
    connectSuccess = '';

    if (!selectedVault) {
      connectError = 'Find and select a vault first.';
      return;
    }
    if (!vaultPassword) {
      connectError = 'Enter the selected vault password.';
      return;
    }

    connectBusy = true;
    try {
      await connectVault({
        vault: selectedVault,
        password: vaultPassword,
        write,
      });

      connectSuccess = `Connected to ${selectedVault}. Sync will begin automatically.`;
      vaultPassword = '';

      try {
        await onRefresh();
      } catch (refreshError) {
        if (isAuthError(refreshError)) onExpired();
      }
    } catch (err) {
      if (isAuthError(err)) {
        onExpired();
        return;
      }
      connectError = errorMessage(err);
    } finally {
      connectBusy = false;
    }
  }
</script>

<section class="card setup-card" aria-labelledby="setup-title">
  <div class="setup-header">
    <div class="setup-heading">
      <span class="setup-icon"><Icon name="server" size={18} /></span>
      <div>
        <h3 id="setup-title">Connect Obsidian</h3>
        <p>Only needed if your vault isn't connected yet. Already syncing? You can skip this.</p>
      </div>
    </div>
    <span class="badge badge-amber optional-badge">Optional</span>
  </div>

  <div class="setup-steps">
    <form class="step" onsubmit={handleLogin} novalidate>
      <div class="step-head">
        <span class="step-num">01</span>
        <div>
          <h4>Discover vaults</h4>
          <p>Sign in to list the vaults on your Obsidian account.</p>
        </div>
      </div>

      <div class="step-fields">
        <div class="field">
          <label class="field-label" for="setup-email">Email</label>
          <input
            id="setup-email"
            class="input"
            type="email"
            bind:value={email}
            placeholder="you@example.com"
            autocomplete="username"
            inputmode="email"
            disabled={loginBusy}
          />
        </div>

        <div class="field-row">
          <div class="field">
            <label class="field-label" for="setup-password">Account password</label>
            <input
              id="setup-password"
              class="input"
              type="password"
              bind:value={password}
              placeholder="••••••••••"
              autocomplete="current-password"
              disabled={loginBusy}
            />
          </div>
          <div class="field">
            <label class="field-label" for="setup-mfa">MFA code <span class="optional">optional</span></label>
            <input
              id="setup-mfa"
              class="input"
              type="text"
              bind:value={mfa}
              placeholder="123456"
              autocomplete="one-time-code"
              inputmode="numeric"
              disabled={loginBusy}
            />
          </div>
        </div>
      </div>

      {#if loginError}
        <div class="alert alert-error" role="alert">
          <Icon name="alert-circle" size={15} />
          <span>{loginError}</span>
        </div>
      {/if}

      {#if loginStatus}
        <div
          class="alert {loginStatus.tone === 'success' ? 'alert-success' : 'alert-info'}"
          role="status"
        >
          <Icon name={loginStatus.tone === 'success' ? 'check-circle' : 'info'} size={15} />
          <span>{loginStatus.text}</span>
        </div>
      {/if}

      <button type="submit" class="btn btn-secondary btn-block step-button" disabled={loginBusy}>
        {#if loginBusy}
          <span class="spinner"></span>
          <span>Signing in…</span>
        {:else}
          <span>List vaults</span>
          <Icon name="arrow-right" size={16} />
        {/if}
      </button>
    </form>

    <div class="step-divider" aria-hidden="true">
      <span class="divider-line"></span>
      <span class="divider-icon"><Icon name="arrow-right" size={14} /></span>
      <span class="divider-line"></span>
    </div>

    <form class="step" onsubmit={handleConnect} novalidate>
      <div class="step-head">
        <span class="step-num">02</span>
        <div>
          <h4>Connect a vault</h4>
          <p>Choose a vault and unlock it for syncing.</p>
        </div>
      </div>

      <div class="step-fields">
        <div class="field">
          <label class="field-label" for="setup-vault">Vault</label>
          <select
            id="setup-vault"
            class="select"
            bind:value={selectedVault}
            disabled={connectBusy || vaults.length === 0}
          >
            <option value="" disabled>{vaults.length === 0 ? 'List vaults first' : 'Choose a vault'}</option>
            {#each vaults as vault (vault)}
              <option value={vault}>{vault}</option>
            {/each}
          </select>
        </div>

        <div class="field">
          <label class="field-label" for="setup-vault-password">Vault password</label>
          <input
            id="setup-vault-password"
            class="input"
            type="password"
            bind:value={vaultPassword}
            placeholder="Enter vault password"
            autocomplete="current-password"
            disabled={connectBusy}
          />
        </div>

        <label class="switch-row">
          <input type="checkbox" class="sr-only" bind:checked={write} disabled={connectBusy} />
          <span class="switch-ui" aria-hidden="true"><span class="switch-thumb"></span></span>
          <span class="switch-copy">
            <strong>Allow write access</strong>
            <span>Create, edit, append, and delete notes. Leave off for read-only.</span>
          </span>
        </label>
      </div>

      {#if connectError}
        <div class="alert alert-error" role="alert">
          <Icon name="alert-circle" size={15} />
          <span>{connectError}</span>
        </div>
      {/if}

      {#if connectSuccess}
        <div class="alert alert-success" role="status">
          <Icon name="check-circle" size={15} />
          <span>{connectSuccess}</span>
        </div>
      {/if}

      <button type="submit" class="btn btn-primary btn-block step-button" disabled={connectBusy}>
        {#if connectBusy}
          <span class="spinner"></span>
          <span>Connecting…</span>
        {:else}
          <Icon name="key" size={16} />
          <span>Connect vault</span>
        {/if}
      </button>
    </form>
  </div>
</section>

<style>
  .setup-card {
    overflow: hidden;
  }

  .setup-header {
    display: flex;
    align-items: flex-start;
    justify-content: space-between;
    gap: 16px;
    padding: 20px 20px 17px;
  }

  .setup-heading {
    display: flex;
    align-items: center;
    gap: 11px;
    min-width: 0;
  }

  .setup-icon {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    flex: 0 0 auto;
    width: 36px;
    height: 36px;
    color: #93c5fd;
    background: rgba(96, 165, 250, 0.1);
    border: 1px solid rgba(96, 165, 250, 0.22);
    border-radius: 11px;
  }

  .setup-heading h3 {
    color: var(--text);
    font-size: 14.5px;
    font-weight: 650;
    letter-spacing: -0.015em;
  }

  .setup-heading p {
    margin-top: 2px;
    color: var(--muted);
    font-size: 12.25px;
    line-height: 1.45;
  }

  .optional-badge {
    flex: 0 0 auto;
    margin-top: 2px;
  }

  .setup-steps {
    display: grid;
    grid-template-columns: minmax(0, 1fr) 28px minmax(0, 1fr);
    gap: 12px;
    padding: 0 20px 20px;
  }

  .step {
    display: flex;
    flex-direction: column;
    gap: 13px;
    min-width: 0;
    padding: 17px;
    background: rgba(255, 255, 255, 0.022);
    border: 1px solid var(--border);
    border-radius: 16px;
  }

  .step-head {
    display: flex;
    align-items: flex-start;
    gap: 10px;
  }

  .step-num {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    flex: 0 0 auto;
    height: 25px;
    padding: 0 7px;
    color: var(--accent-bright);
    background: var(--accent-soft);
    border: 1px solid rgba(139, 123, 247, 0.24);
    border-radius: 8px;
    font-family: var(--font-mono);
    font-size: 10px;
    font-weight: 650;
    letter-spacing: 0.03em;
  }

  .step-head h4 {
    margin: 0;
    color: var(--text);
    font-size: 13.5px;
    font-weight: 630;
    letter-spacing: -0.01em;
    line-height: 1.35;
  }

  .step-head p {
    margin-top: 2px;
    color: var(--faint);
    font-size: 11.75px;
    line-height: 1.45;
  }

  .step-fields {
    display: flex;
    flex-direction: column;
    gap: 12px;
    flex: 1;
  }

  .field-row {
    display: grid;
    grid-template-columns: minmax(0, 1.05fr) minmax(0, 0.95fr);
    gap: 10px;
  }

  .step-button {
    margin-top: 2px;
    height: 41px;
  }

  .step-divider {
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    gap: 7px;
    padding: 24px 0;
  }

  .divider-line {
    flex: 1;
    width: 1px;
    background: linear-gradient(180deg, transparent, var(--border-strong), transparent);
  }

  .divider-icon {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    width: 26px;
    height: 26px;
    color: var(--faint);
    background: rgba(255, 255, 255, 0.04);
    border: 1px solid var(--border);
    border-radius: 50%;
  }

  .switch-row {
    display: flex;
    align-items: flex-start;
    gap: 10px;
    padding: 10px 11px;
    background: rgba(255, 255, 255, 0.02);
    border: 1px solid var(--border);
    border-radius: 11px;
    cursor: pointer;
    transition: border-color 150ms ease, background-color 150ms ease;
  }

  .switch-row:hover {
    border-color: var(--border-strong);
    background: rgba(255, 255, 255, 0.032);
  }

  .switch-row:has(input:disabled) {
    opacity: 0.55;
    cursor: not-allowed;
  }

  .switch-ui {
    position: relative;
    flex: 0 0 auto;
    width: 36px;
    height: 20px;
    margin-top: 1px;
    background: rgba(255, 255, 255, 0.1);
    border: 1px solid var(--border-strong);
    border-radius: 999px;
    transition:
      background-color 170ms ease,
      border-color 170ms ease;
  }

  .switch-thumb {
    position: absolute;
    top: 2px;
    left: 2px;
    width: 14px;
    height: 14px;
    border-radius: 50%;
    background: #b6bccb;
    box-shadow: 0 1px 3px rgba(0, 0, 0, 0.35);
    transition:
      transform 170ms cubic-bezier(0.2, 0.8, 0.2, 1),
      background-color 170ms ease;
  }

  .switch-row input:checked + .switch-ui {
    background: linear-gradient(180deg, #9386ff, #7665ee);
    border-color: rgba(176, 164, 255, 0.6);
  }

  .switch-row input:checked + .switch-ui .switch-thumb {
    background: #fff;
    transform: translateX(16px);
  }

  .switch-row input:focus-visible + .switch-ui {
    outline: 2px solid var(--accent-bright);
    outline-offset: 2px;
  }

  .switch-copy {
    display: flex;
    flex-direction: column;
    gap: 2px;
    min-width: 0;
  }

  .switch-copy strong {
    color: var(--text-soft);
    font-size: 12.25px;
    font-weight: 600;
    line-height: 1.35;
  }

  .switch-copy span {
    color: var(--faint);
    font-size: 11px;
    line-height: 1.45;
  }

  .step :global(.alert) {
    padding: 9px 11px;
    font-size: 11.75px;
  }

  @media (max-width: 980px) {
    .setup-steps {
      grid-template-columns: minmax(0, 1fr);
    }

    .step-divider {
      flex-direction: row;
      padding: 0 8px;
      height: 26px;
    }

    .divider-line {
      flex: 1;
      width: auto;
      height: 1px;
      background: linear-gradient(90deg, transparent, var(--border-strong), transparent);
    }

    .divider-icon {
      transform: rotate(90deg);
    }
  }

  @media (max-width: 480px) {
    .setup-header {
      padding: 16px;
    }

    .setup-steps {
      padding: 0 16px 16px;
    }

    .step {
      padding: 14px;
    }

    .field-row {
      grid-template-columns: minmax(0, 1fr);
    }
  }
</style>
