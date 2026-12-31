import type { LoopStatus, LoopView } from '../loop';

const STYLES = `
:host { all: initial; }
.panel {
  position: fixed;
  right: 16px;
  bottom: 16px;
  z-index: 2147483647;
  width: 300px;
  box-sizing: border-box;
  padding: 12px;
  border-radius: 10px;
  border: 1px solid #d97706;
  background: #1c1917;
  color: #fafaf9;
  font: 13px/1.45 system-ui, -apple-system, "Segoe UI", sans-serif;
  box-shadow: 0 8px 24px rgba(0, 0, 0, 0.35);
}
.panel[hidden] { display: none; }
.header {
  display: flex;
  align-items: center;
  gap: 8px;
  margin-bottom: 6px;
}
.brand { font-weight: 700; letter-spacing: 0.02em; }
.phase {
  margin-left: auto;
  font-size: 11px;
  color: #fbbf24;
  text-transform: uppercase;
  letter-spacing: 0.04em;
}
.status { color: #e7e5e4; margin-bottom: 8px; word-break: break-word; }
.error {
  margin-bottom: 8px;
  padding: 8px;
  border-radius: 6px;
  background: #450a0a;
  border: 1px solid #b91c1c;
  color: #fecaca;
  word-break: break-word;
}
.error[hidden] { display: none; }
.actions { display: flex; gap: 8px; align-items: center; }
button {
  font: inherit;
  border-radius: 6px;
  cursor: pointer;
  padding: 5px 10px;
  border: 1px solid #78716c;
  background: #292524;
  color: #fafaf9;
}
button:hover { background: #44403c; }
button.stop {
  margin-left: auto;
  border-color: #ef4444;
  background: #991b1b;
  font-weight: 600;
}
button.stop:hover { background: #b91c1c; }
button:disabled { opacity: 0.6; cursor: default; }
`;

const PHASE_LABEL: Record<LoopStatus['phase'], string> = {
  idle: 'siaga',
  active: 'aktif',
  executing: 'bekerja',
  stopped: 'berhenti',
};

export interface ContentView extends LoopView {
  show(phase?: LoopStatus['phase']): void;
  hide(): void;
  onStop(handler: () => void): void;
  destroy(): void;
}

/** Panel mengambang di halaman: status, error + salin, dan tombol Stop. */
export function createContentView(): ContentView {
  const host = document.createElement('div');
  host.id = 'cortex-vault-ui';
  const shadow = host.attachShadow({ mode: 'open' });
  const style = document.createElement('style');
  style.textContent = STYLES;

  const panel = document.createElement('div');
  panel.className = 'panel';
  panel.hidden = true;

  const header = document.createElement('div');
  header.className = 'header';
  const brand = document.createElement('span');
  brand.className = 'brand';
  brand.textContent = 'Cortex';
  const phase = document.createElement('span');
  phase.className = 'phase';
  phase.textContent = PHASE_LABEL.idle;
  header.append(brand, phase);

  const status = document.createElement('div');
  status.className = 'status';
  status.textContent = 'Vault belum aktif.';

  const error = document.createElement('div');
  error.className = 'error';
  error.hidden = true;
  const errorText = document.createElement('div');
  errorText.className = 'error-text';
  error.append(errorText);

  const actions = document.createElement('div');
  actions.className = 'actions';
  const copyButton = document.createElement('button');
  copyButton.type = 'button';
  copyButton.className = 'copy';
  copyButton.textContent = 'Salin ke clipboard';
  copyButton.hidden = true;
  const stopButton = document.createElement('button');
  stopButton.type = 'button';
  stopButton.className = 'stop';
  stopButton.textContent = 'Stop';
  actions.append(copyButton, stopButton);

  panel.append(header, status, error, actions);
  shadow.append(style, panel);
  document.documentElement.append(host);

  let copyText = '';
  let stopHandler: (() => void) | null = null;
  let copyResetTimer: ReturnType<typeof setTimeout> | null = null;

  async function copyToClipboard(text: string): Promise<boolean> {
    try {
      if (navigator.clipboard && navigator.clipboard.writeText) {
        await navigator.clipboard.writeText(text);
        return true;
      }
    } catch {
      // lanjut ke fallback
    }
    try {
      const textarea = document.createElement('textarea');
      textarea.value = text;
      textarea.style.position = 'fixed';
      textarea.style.opacity = '0';
      shadow.append(textarea);
      textarea.select();
      const ok = document.execCommand('copy');
      textarea.remove();
      return ok;
    } catch {
      return false;
    }
  }

  copyButton.addEventListener('click', () => {
    void copyToClipboard(copyText).then((ok) => {
      copyButton.textContent = ok ? 'Tersalin' : 'Gagal menyalin';
      if (copyResetTimer) clearTimeout(copyResetTimer);
      copyResetTimer = setTimeout(() => {
        copyButton.textContent = 'Salin ke clipboard';
      }, 1500);
    });
  });

  stopButton.addEventListener('click', () => {
    stopHandler?.();
  });

  return {
    show(initialPhase = 'active') {
      panel.hidden = false;
      phase.textContent = PHASE_LABEL[initialPhase];
    },
    hide() {
      panel.hidden = true;
    },
    onStop(handler) {
      stopHandler = handler;
    },
    setStatus(next: LoopStatus) {
      phase.textContent = PHASE_LABEL[next.phase];
      status.textContent = next.detail;
      panel.hidden = false;
    },
    showError(message: string, text: string) {
      copyText = text;
      errorText.textContent = message;
      error.hidden = false;
      copyButton.hidden = false;
      copyButton.textContent = 'Salin ke clipboard';
      panel.hidden = false;
    },
    clearError() {
      error.hidden = true;
      errorText.textContent = '';
      copyButton.hidden = true;
      copyText = '';
    },
    destroy() {
      if (copyResetTimer) clearTimeout(copyResetTimer);
      host.remove();
    },
  };
}
