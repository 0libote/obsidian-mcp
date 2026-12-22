<script lang="ts">
  import { createGrant, errorMessage, isAuthError, type CreatedGrant } from '../api';
  import { DEFAULT_PERMISSIONS, type Permission } from '../permissions';
  import CopyButton from './CopyButton.svelte';
  import Icon from './Icon.svelte';
  import PermissionPicker from './PermissionPicker.svelte';

  interface Props {
    createdGrant: CreatedGrant | null;
    onCreated: (grant: CreatedGrant) => void;
    onDismiss: () => void;
    onRefresh: () => Promise<void>;
    onExpired: () => void;
  }

  let { createdGrant, onCreated, onDismiss, onRefresh, onExpired }: Props = $props();

  let name = $state('');
  let folder = $state('/');
  let permissions = $state<Permission[]>([...DEFAULT_PERMISSIONS]);
  let submitting = $state(false);
  let error = $state('');
  let nameInput: HTMLInputElement | undefined = $state();

  async function handleSubmit(event: SubmitEvent) {
    event.preventDefault();
    if (submitting) return;
    error = '';

    const trimmedName = name.trim();
    const trimmedFolder = folder.trim() || '/';

    if (!trimmedName) {
      error = 'Give this grant a name.';
      nameInput?.focus();
      return;
    }

    if (permissions.length === 0) {
      error = 'Select at least one permission for this grant.';
      return;
    }

    const requestedPermissions = [...permissions];
    submitting = true;

    try {
      const result = await createGrant({
        name: trimmedName,
        folder: trimmedFolder,
        permissions: requestedPermissions,
      });

      if (!result || typeof result.key !== 'string' || !result.key) {
        error = 'The server did not return a grant key.';
        return;
      }

      onCreated({
        key: result.key,
        name: trimmedName,
        folder: trimmedFolder,
        permissions: requestedPermissions,
      });
      name = '';
      folder = '/';
      permissions = [...DEFAULT_PERMISSIONS];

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
      error = errorMessage(err);
    } finally {
      submitting = false;
    }
  }
</script>

<section class="card create-card" aria-labelledby="create-grant-title">
  <div class="card-head">
    <div class="head-left">
      <span class="head-icon"><Icon name="key" size={18} /></span>
      <div>
        <h3 id="create-grant-title">New grant</h3>
        <p>Issue a scoped key for one folder.</p>
      </div>
    </div>
  </div>

  <div class="card-body">
    {#if createdGrant}
      <div class="key-reveal" role="status">
        <div class="key-reveal-head">
          <span class="key-reveal-icon"><Icon name="check-circle" size={17} /></span>
          <div class="key-reveal-title">
            <strong>Grant created</strong>
            <span>{createdGrant.name} · {createdGrant.folder}</span>
          </div>
          <button
            type="button"
            class="reveal-dismiss"
            aria-label="Dismiss new grant key"
            onclick={onDismiss}
          >
            <Icon name="x" size={15} />
          </button>
        </div>
        <div class="key-box">
          <code>{createdGrant.key}</code>
          <CopyButton value={createdGrant.key} label="Copy key" ariaLabel="Copy grant key" />
        </div>
        <p class="key-note"><Icon name="info" size={13} /> Copy this key now. It won't be shown again.</p>
      </div>
    {/if}

    <form class="create-form" onsubmit={handleSubmit} novalidate>
      <div class="field">
        <label class="field-label" for="grant-name">Grant name</label>
        <input
          id="grant-name"
          class="input"
          type="text"
          bind:value={name}
          bind:this={nameInput}
          placeholder="e.g. Research assistant"
          maxlength="80"
          autocomplete="off"
          disabled={submitting}
        />
      </div>

      <div class="field">
        <label class="field-label" for="grant-folder">Folder scope</label>
        <div class="input-wrap">
          <span class="input-icon"><Icon name="folder" size={16} /></span>
          <input
            id="grant-folder"
            class="input mono-input"
            type="text"
            bind:value={folder}
            placeholder="/"
            autocomplete="off"
            autocapitalize="off"
            spellcheck="false"
            disabled={submitting}
          />
        </div>
        <p class="field-hint">Vault-relative path. Use <code>/</code> for the whole vault.</p>
      </div>

      <div class="field">
        <div class="field-label-row">
          <span class="field-label" id="grant-permissions-label">Permissions</span>
          <span class="perm-count">{permissions.length} selected</span>
        </div>
        <PermissionPicker value={permissions} onChange={(next) => (permissions = next)} disabled={submitting} />
      </div>

      {#if error}
        <div class="alert alert-error" role="alert">
          <Icon name="alert-circle" size={16} />
          <span>{error}</span>
        </div>
      {/if}

      <button type="submit" class="btn btn-primary btn-block create-submit" disabled={submitting}>
        {#if submitting}
          <span class="spinner"></span>
          <span>Creating grant…</span>
        {:else}
          <Icon name="plus" size={17} />
          <span>Create grant</span>
        {/if}
      </button>
    </form>
  </div>
</section>

<style>
  .create-card {
    overflow: hidden;
  }

  .card-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
    padding: 19px 20px 17px;
    border-bottom: 1px solid var(--border);
  }

  .head-left {
    display: flex;
    align-items: center;
    gap: 11px;
    min-width: 0;
  }

  .head-icon {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    flex: 0 0 auto;
    width: 36px;
    height: 36px;
    border: 1px solid rgba(139, 123, 247, 0.24);
    border-radius: 11px;
    color: #c7beff;
    background: var(--accent-soft);
  }

  .card-head h3 {
    color: var(--text);
    font-size: 14.5px;
    font-weight: 650;
    letter-spacing: -0.015em;
    line-height: 1.25;
  }

  .card-head p {
    margin-top: 2px;
    color: var(--muted);
    font-size: 12px;
    line-height: 1.4;
  }

  .card-body {
    display: flex;
    flex-direction: column;
    gap: 16px;
    padding: 18px 20px 20px;
  }

  .key-reveal {
    padding: 13px;
    background: linear-gradient(180deg, rgba(52, 211, 153, 0.1), rgba(52, 211, 153, 0.04));
    border: 1px solid rgba(52, 211, 153, 0.26);
    border-radius: 14px;
  }

  .key-reveal-head {
    display: flex;
    align-items: center;
    gap: 9px;
  }

  .key-reveal-icon {
    display: inline-flex;
    flex: 0 0 auto;
    color: var(--emerald-bright);
  }

  .key-reveal-title {
    display: flex;
    flex-direction: column;
    min-width: 0;
    flex: 1;
  }

  .key-reveal-title strong {
    color: #b6f5db;
    font-size: 12.5px;
    font-weight: 650;
    line-height: 1.3;
  }

  .key-reveal-title span {
    overflow: hidden;
    color: #6fbfa2;
    font-size: 11px;
    line-height: 1.4;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .reveal-dismiss {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    flex: 0 0 auto;
    width: 26px;
    height: 26px;
    padding: 0;
    color: #6fbfa2;
    background: transparent;
    border: 0;
    border-radius: 7px;
    transition:
      color 150ms ease,
      background-color 150ms ease;
  }

  .reveal-dismiss:hover {
    color: #d1fae5;
    background: rgba(52, 211, 153, 0.12);
  }

  .key-box {
    display: flex;
    align-items: flex-start;
    gap: 8px;
    margin-top: 11px;
    padding: 9px 9px 9px 11px;
    background: rgba(4, 8, 7, 0.56);
    border: 1px solid rgba(52, 211, 153, 0.16);
    border-radius: 10px;
  }

  .key-box code {
    flex: 1;
    min-width: 0;
    padding-top: 5px;
    color: #d8fff0;
    font-size: 11.75px;
    line-height: 1.5;
    overflow-wrap: anywhere;
    word-break: break-all;
    user-select: all;
  }

  .key-box :global(.copy-btn) {
    height: 32px;
    color: #c8fbe7;
    background: rgba(52, 211, 153, 0.13);
    border-color: rgba(52, 211, 153, 0.22);
  }

  .key-box :global(.copy-btn:hover) {
    background: rgba(52, 211, 153, 0.22);
  }

  .key-note {
    display: flex;
    align-items: center;
    gap: 6px;
    margin-top: 9px;
    color: #79bda5;
    font-size: 11px;
    line-height: 1.4;
  }

  .create-form {
    display: flex;
    flex-direction: column;
    gap: 16px;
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

  .create-submit {
    margin-top: 2px;
  }

  @media (max-width: 480px) {
    .card-head {
      padding: 16px;
    }

    .card-body {
      padding: 16px;
    }
  }
</style>
