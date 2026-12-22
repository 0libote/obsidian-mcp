<script lang="ts">
  import { PERMISSIONS, togglePermission, type Permission } from '../permissions';
  import Icon from './Icon.svelte';

  interface Props {
    value: Permission[];
    onChange: (next: Permission[]) => void;
    showDescriptions?: boolean;
    disabled?: boolean;
  }

  let { value, onChange, showDescriptions = true, disabled = false }: Props = $props();

  function handleToggle(id: Permission) {
    if (disabled) return;
    onChange(togglePermission(value, id));
  }
</script>

<div class="permission-grid {showDescriptions ? 'with-desc' : ''}" role="group" aria-label="Permissions">
  {#each PERMISSIONS as permission (permission.id)}
    <label
      class="perm {value.includes(permission.id) ? 'selected' : ''} {disabled ? 'disabled' : ''}"
      style={`--tone: ${permission.color}`}
      title={permission.description}
    >
      <input
        type="checkbox"
        class="sr-only"
        checked={value.includes(permission.id)}
        disabled={disabled}
        onchange={() => handleToggle(permission.id)}
      />
      <span class="perm-icon">
        <Icon name={permission.icon} size={16} />
      </span>
      <span class="perm-text">
        <span class="perm-label">{permission.label}</span>
        {#if showDescriptions}
          <span class="perm-desc">{permission.description}</span>
        {/if}
      </span>
      <span class="perm-check" aria-hidden="true">
        <Icon name="check" size={12} strokeWidth={2.6} />
      </span>
    </label>
  {/each}
</div>

<style>
  .permission-grid {
    display: grid;
    grid-template-columns: repeat(2, minmax(0, 1fr));
    gap: 8px;
  }

  .perm {
    position: relative;
    display: flex;
    align-items: center;
    gap: 10px;
    min-width: 0;
    min-height: 46px;
    padding: 8px 34px 8px 9px;
    background: rgba(255, 255, 255, 0.025);
    border: 1px solid var(--border);
    border-radius: 12px;
    cursor: pointer;
    user-select: none;
    transition:
      background-color 150ms ease,
      border-color 150ms ease,
      box-shadow 150ms ease;
  }

  .perm:hover:not(.disabled) {
    background: rgba(255, 255, 255, 0.045);
    border-color: var(--border-strong);
  }

  .perm.selected {
    background: color-mix(in srgb, var(--tone) 10%, rgba(10, 12, 20, 0.66));
    border-color: color-mix(in srgb, var(--tone) 48%, transparent);
    box-shadow: inset 0 0 0 1px color-mix(in srgb, var(--tone) 10%, transparent);
  }

  .perm.selected:hover:not(.disabled) {
    background: color-mix(in srgb, var(--tone) 14%, rgba(10, 12, 20, 0.66));
    border-color: color-mix(in srgb, var(--tone) 60%, transparent);
  }

  .perm:has(input:focus-visible) {
    outline: 2px solid var(--accent-bright);
    outline-offset: 2px;
  }

  .perm.disabled {
    cursor: not-allowed;
    opacity: 0.55;
  }

  .perm-icon {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    flex: 0 0 auto;
    width: 30px;
    height: 30px;
    border-radius: 9px;
    color: var(--muted);
    background: rgba(255, 255, 255, 0.055);
    transition:
      color 150ms ease,
      background-color 150ms ease;
  }

  .perm.selected .perm-icon {
    color: var(--tone);
    background: color-mix(in srgb, var(--tone) 16%, transparent);
  }

  .perm-text {
    display: flex;
    flex-direction: column;
    gap: 1px;
    min-width: 0;
  }

  .perm-label {
    color: var(--text-soft);
    font-size: 13px;
    font-weight: 600;
    line-height: 1.25;
    transition: color 150ms ease;
  }

  .perm.selected .perm-label {
    color: var(--text);
  }

  .perm-desc {
    color: var(--faint);
    font-size: 10.75px;
    font-weight: 450;
    line-height: 1.35;
    overflow-wrap: anywhere;
  }

  .perm-check {
    position: absolute;
    top: 50%;
    right: 10px;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    width: 17px;
    height: 17px;
    border: 1.5px solid var(--border-strong);
    border-radius: 5.5px;
    background: rgba(255, 255, 255, 0.025);
    color: #090c12;
    transform: translateY(-50%);
    transition:
      background-color 150ms ease,
      border-color 150ms ease;
  }

  .perm-check :global(svg) {
    opacity: 0;
    transform: scale(0.5);
    transition:
      opacity 130ms ease,
      transform 150ms cubic-bezier(0.2, 0.8, 0.2, 1);
  }

  .perm.selected .perm-check {
    background: var(--tone);
    border-color: var(--tone);
  }

  .perm.selected .perm-check :global(svg) {
    opacity: 1;
    transform: scale(1);
  }

  @media (max-width: 520px) {
    .permission-grid.with-desc {
      grid-template-columns: 1fr;
    }
  }
</style>
