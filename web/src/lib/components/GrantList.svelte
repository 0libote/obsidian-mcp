<script lang="ts">
  import { errorMessage, isAuthError, revokeGrant, type Grant } from '../api';
  import { getPermission } from '../permissions';
  import Icon from './Icon.svelte';

  interface Props {
    grants: Grant[];
    onRefresh: () => Promise<void>;
    onExpired: () => void;
    onRevoked?: () => void;
  }

  let { grants, onRefresh, onExpired, onRevoked }: Props = $props();
  let revokingId = $state<string | null>(null);
  let error = $state('');

  async function handleRevoke(grant: Grant) {
    if (revokingId) return;
    revokingId = grant.id;
    error = '';

    try {
      await revokeGrant(grant.id);
      await onRefresh();
      onRevoked?.();
    } catch (err) {
      if (isAuthError(err)) {
        onExpired();
        return;
      }
      error = errorMessage(err);
    } finally {
      revokingId = null;
    }
  }

  function kindIcon(kind: string): 'shield' | 'key' {
    return kind.toLowerCase().includes('oauth') ? 'shield' : 'key';
  }

  function grantPermissions(grant: Grant): string[] {
    return Array.isArray(grant.permissions) ? grant.permissions : [];
  }

  function chipColor(permission: string): string {
    return getPermission(permission)?.color ?? '#94a3b8';
  }

  function chipLabel(permission: string): string {
    return getPermission(permission)?.label ?? permission;
  }
</script>

<section class="card grants-card" aria-labelledby="active-grants-title">
  <div class="card-head">
    <div class="head-title">
      <h3 id="active-grants-title">Active grants</h3>
      <span class="count-pill">{grants.length}</span>
    </div>
    <span class="head-caption">Keys &amp; OAuth clients</span>
  </div>

  {#if error}
    <div class="list-alert">
      <div class="alert alert-error" role="alert">
        <Icon name="alert-circle" size={16} />
        <span>{error}</span>
      </div>
    </div>
  {/if}

  {#if grants.length === 0}
    <div class="empty-state">
      <div class="empty-icon">
        <Icon name="key" size={23} />
      </div>
      <p class="empty-title">No grants yet</p>
      <p class="empty-copy">Create a scoped key to let an AI client reach a folder in your vault.</p>
    </div>
  {:else}
    <ul class="grant-list">
      {#each grants as grant (grant.id)}
        <li class="grant-row">
          <span class="grant-icon {kindIcon(grant.kind) === 'shield' ? 'oauth' : ''}">
            <Icon name={kindIcon(grant.kind)} size={17} />
          </span>

          <div class="grant-info">
            <div class="grant-title-line">
              <h4>{grant.name || 'Untitled grant'}</h4>
              <span class="kind-badge">{grant.kind || 'grant'}</span>
            </div>

            <div class="grant-meta">
              <span class="meta-item" title={`Folder: ${grant.folder || '/'}`}>
                <Icon name="folder" size={13} />
                <code>{grant.folder || '/'}</code>
              </span>
              <span class="meta-dot" aria-hidden="true"></span>
              <span class="meta-item meta-id" title={`ID: ${grant.id}`}>
                <code>{grant.id}</code>
              </span>
            </div>

            <div class="chips" aria-label="Permissions">
              {#each grantPermissions(grant) as permission (permission)}
                <span class="chip" style={`--chip: ${chipColor(permission)}`}>{chipLabel(permission)}</span>
              {/each}
              {#if grantPermissions(grant).length === 0}
                <span class="chip chip-muted">No permissions</span>
              {/if}
            </div>
          </div>

          <button
            type="button"
            class="btn btn-danger btn-sm revoke-btn"
            onclick={() => handleRevoke(grant)}
            disabled={revokingId !== null}
            aria-label={`Revoke ${grant.name || 'grant'}`}
          >
            {#if revokingId === grant.id}
              <span class="spinner"></span>
              <span>Revoking…</span>
            {:else}
              <Icon name="trash" size={14} />
              <span>Revoke</span>
            {/if}
          </button>
        </li>
      {/each}
    </ul>
  {/if}
</section>

<style>
  .grants-card {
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

  .head-title {
    display: flex;
    align-items: center;
    gap: 8px;
  }

  .card-head h3 {
    color: var(--text);
    font-size: 14.5px;
    font-weight: 650;
    letter-spacing: -0.015em;
  }

  .count-pill {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    min-width: 22px;
    height: 21px;
    padding: 0 6px;
    color: var(--text-soft);
    background: rgba(255, 255, 255, 0.06);
    border: 1px solid var(--border);
    border-radius: 7px;
    font-family: var(--font-mono);
    font-size: 10.5px;
    font-weight: 600;
  }

  .head-caption {
    color: var(--faint);
    font-size: 11.5px;
  }

  .list-alert {
    padding: 14px 18px 0;
  }

  .grant-list {
    display: flex;
    flex-direction: column;
  }

  .grant-row {
    display: grid;
    grid-template-columns: auto minmax(0, 1fr) auto;
    align-items: start;
    gap: 12px;
    padding: 16px 20px;
    transition: background-color 150ms ease;
  }

  .grant-row + .grant-row {
    border-top: 1px solid var(--border);
  }

  .grant-row:hover {
    background: rgba(255, 255, 255, 0.018);
  }

  .grant-icon {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    width: 38px;
    height: 38px;
    margin-top: 1px;
    color: #c3baff;
    background: linear-gradient(180deg, rgba(139, 123, 247, 0.17), rgba(139, 123, 247, 0.08));
    border: 1px solid rgba(139, 123, 247, 0.22);
    border-radius: 11px;
  }

  .grant-icon.oauth {
    color: #8de8c4;
    background: linear-gradient(180deg, rgba(52, 211, 153, 0.15), rgba(52, 211, 153, 0.06));
    border-color: rgba(52, 211, 153, 0.22);
  }

  .grant-info {
    display: flex;
    flex-direction: column;
    gap: 6px;
    min-width: 0;
  }

  .grant-title-line {
    display: flex;
    align-items: center;
    flex-wrap: wrap;
    gap: 7px;
    min-width: 0;
  }

  .grant-title-line h4 {
    margin: 0;
    overflow: hidden;
    color: var(--text);
    font-size: 13.5px;
    font-weight: 630;
    letter-spacing: -0.012em;
    line-height: 1.35;
    text-overflow: ellipsis;
    white-space: nowrap;
    max-width: 100%;
  }

  .kind-badge {
    display: inline-flex;
    align-items: center;
    height: 19px;
    padding: 0 6px;
    color: var(--muted);
    background: rgba(255, 255, 255, 0.04);
    border: 1px solid var(--border);
    border-radius: 6px;
    font-family: var(--font-mono);
    font-size: 9.5px;
    font-weight: 600;
    letter-spacing: 0.02em;
    line-height: 1;
    white-space: nowrap;
  }

  .grant-meta {
    display: flex;
    align-items: center;
    gap: 8px;
    min-width: 0;
    color: var(--muted);
  }

  .meta-item {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    flex: 0 1 auto;
    min-width: 0;
    color: var(--muted);
  }

  .meta-item code {
    overflow: hidden;
    color: var(--text-soft);
    font-size: 11.25px;
    line-height: 1.5;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .meta-id {
    flex: 1 1 auto;
  }

  .meta-id code {
    color: var(--faint);
    font-size: 10.75px;
  }

  .meta-dot {
    flex: 0 0 auto;
    width: 3px;
    height: 3px;
    border-radius: 50%;
    background: var(--faint);
    opacity: 0.6;
  }

  .chips {
    display: flex;
    flex-wrap: wrap;
    gap: 5px;
    margin-top: 2px;
  }

  .chip {
    display: inline-flex;
    align-items: center;
    height: 21px;
    padding: 0 7px;
    color: color-mix(in srgb, var(--chip) 72%, white);
    background: color-mix(in srgb, var(--chip) 10%, transparent);
    border: 1px solid color-mix(in srgb, var(--chip) 24%, transparent);
    border-radius: 6px;
    font-size: 10.5px;
    font-weight: 600;
    line-height: 1;
    white-space: nowrap;
  }

  .chip-muted {
    --chip: #94a3b8;
  }

  .revoke-btn {
    height: 32px;
    padding: 0 10px;
    font-size: 12px;
    margin-top: 1px;
  }

  .revoke-btn .spinner {
    width: 13px;
    height: 13px;
  }

  .empty-state {
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    padding: 46px 24px 52px;
    text-align: center;
  }

  .empty-icon {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    width: 54px;
    height: 54px;
    margin-bottom: 15px;
    color: var(--accent-bright);
    background: radial-gradient(circle at 35% 25%, rgba(139, 123, 247, 0.24), rgba(139, 123, 247, 0.06));
    border: 1px solid rgba(139, 123, 247, 0.24);
    border-radius: 17px;
    box-shadow: 0 16px 34px -20px rgba(124, 108, 240, 0.65);
  }

  .empty-title {
    color: var(--text-soft);
    font-size: 13.5px;
    font-weight: 630;
  }

  .empty-copy {
    max-width: 300px;
    margin-top: 5px;
    color: var(--faint);
    font-size: 12.25px;
    line-height: 1.55;
  }

  @media (max-width: 620px) {
    .card-head {
      padding: 16px;
    }

    .head-caption {
      display: none;
    }

    .grant-row {
      grid-template-columns: auto minmax(0, 1fr);
      padding: 15px 16px;
      column-gap: 10px;
      row-gap: 12px;
    }

    .revoke-btn {
      grid-column: 2;
      justify-self: start;
    }
  }

  @media (max-width: 380px) {
    .grant-row {
      grid-template-columns: minmax(0, 1fr);
    }

    .grant-icon {
      display: none;
    }

    .revoke-btn {
      grid-column: 1;
    }
  }
</style>
