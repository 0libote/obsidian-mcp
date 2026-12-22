<script lang="ts">
  import { onDestroy } from 'svelte';
  import { copyToClipboard } from '../clipboard';
  import Icon from './Icon.svelte';

  interface Props {
    value: string;
    label?: string;
    copiedLabel?: string;
    class?: string;
    ariaLabel?: string;
  }

  let { value, label = '', copiedLabel = 'Copied', class: className = '', ariaLabel = '' }: Props = $props();
  let copied = $state(false);
  let failed = $state(false);
  let resetTimer: ReturnType<typeof setTimeout> | undefined;

  const accessibleName = $derived(ariaLabel || (label ? label : 'Copy'));

  async function handleCopy() {
    if (!value) return;
    const ok = await copyToClipboard(value);
    copied = ok;
    failed = !ok;
    if (resetTimer) clearTimeout(resetTimer);
    resetTimer = setTimeout(() => {
      copied = false;
      failed = false;
    }, 1800);
  }

  onDestroy(() => {
    if (resetTimer) clearTimeout(resetTimer);
  });
</script>

<button
  type="button"
  class="copy-btn {className} {copied ? 'copied' : ''} {!label ? 'icon-only' : ''}"
  onclick={handleCopy}
  aria-label={copied ? copiedLabel : failed ? 'Copy failed' : accessibleName}
  title={copied ? copiedLabel : failed ? 'Copy failed' : accessibleName}
>
  {#if copied}
    <Icon name="check" size={15} strokeWidth={2.2} />
    {#if label}<span>{copiedLabel}</span>{/if}
  {:else if failed}
    <Icon name="x" size={15} strokeWidth={2.2} />
    {#if label}<span>Copy failed</span>{/if}
  {:else}
    <Icon name="copy" size={15} />
    {#if label}<span>{label}</span>{/if}
  {/if}
</button>
