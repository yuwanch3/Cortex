import type {
  ActivationResponse,
  ConfigState,
  RuntimeMessage,
  SetConfigResponse,
  TabStateResponse,
  TestConnectionResult,
} from '../../src/protocol';
import { parsePortInput, parseScopeInput } from '../../src/settings';

function byId<T extends HTMLElement>(id: string): T {
  const element = document.getElementById(id);
  if (!element) throw new Error(`Elemen #${id} tidak ditemukan`);
  return element as T;
}

const extensionIdEl = byId<HTMLElement>('extension-id');
const pairCommandEl = byId<HTMLElement>('pair-command');
const copyPairButton = byId<HTMLButtonElement>('copy-pair');
const tokenInput = byId<HTMLInputElement>('token');
const tokenState = byId<HTMLElement>('token-state');
const portInput = byId<HTMLInputElement>('port');
const saveButton = byId<HTMLButtonElement>('save-settings');
const testButton = byId<HTMLButtonElement>('test-connection');
const settingsStatus = byId<HTMLElement>('settings-status');
const scopeInput = byId<HTMLTextAreaElement>('scope');
const tabState = byId<HTMLElement>('tab-state');
const scopeStatus = byId<HTMLElement>('scope-status');
const activateButton = byId<HTMLButtonElement>('activate');
const deactivateButton = byId<HTMLButtonElement>('deactivate');

function setStatus(element: HTMLElement, text: string, kind: 'ok' | 'error' | 'plain' = 'plain'): void {
  element.textContent = text;
  element.classList.toggle('ok', kind === 'ok');
  element.classList.toggle('error', kind === 'error');
}

async function sendToBackground<T>(message: RuntimeMessage): Promise<T> {
  return (await chrome.runtime.sendMessage(message)) as T;
}

async function activeTabId(): Promise<number> {
  const [tab] = await chrome.tabs.query({ active: true, currentWindow: true });
  if (!tab?.id) throw new Error('Tidak ada tab aktif.');
  return tab.id;
}

async function sendToTab<T>(message: RuntimeMessage): Promise<T> {
  const tabId = await activeTabId();
  return (await chrome.tabs.sendMessage(tabId, message)) as T;
}

function refreshTokenState(config: ConfigState): void {
  tokenState.textContent = config.hasToken
    ? 'Token sudah tersimpan. Biarkan kosong untuk mempertahankan token lama.'
    : 'Token belum tersimpan.';
}

async function loadConfig(): Promise<void> {
  try {
    const config = await sendToBackground<ConfigState>({ type: 'cortex:get_config' });
    portInput.value = String(config.port);
    refreshTokenState(config);
  } catch (error) {
    setStatus(settingsStatus, `Gagal memuat pengaturan: ${String(error)}`, 'error');
  }
}

async function refreshTabState(): Promise<void> {
  try {
    const state = await sendToTab<TabStateResponse>({ type: 'cortex:get_state' });
    if (state.active) {
      setStatus(tabState, 'Vault sedang aktif di tab ini.', 'ok');
      if (state.scope.length > 0) scopeInput.value = state.scope.join(', ');
      activateButton.textContent = 'Aktifkan Ulang';
    } else {
      setStatus(tabState, 'Vault belum aktif di tab ini.');
      activateButton.textContent = 'Aktifkan Vault';
    }
  } catch {
    setStatus(
      tabState,
      'Tab ini bukan halaman Claude, atau halaman belum dimuat ulang setelah extension dipasang.',
      'error',
    );
  }
}

copyPairButton.addEventListener('click', () => {
  const text = pairCommandEl.textContent ?? '';
  void navigator.clipboard
    .writeText(text)
    .then(() => {
      copyPairButton.textContent = 'Tersalin';
      setTimeout(() => {
        copyPairButton.textContent = 'Salin';
      }, 1200);
    })
    .catch(() => {
      copyPairButton.textContent = 'Gagal';
    });
});

saveButton.addEventListener('click', async () => {
  settingsStatus.textContent = '';
  const port = parsePortInput(portInput.value);
  if (port === null) {
    setStatus(settingsStatus, 'Port harus berupa angka 1-65535.', 'error');
    return;
  }
  const token = tokenInput.value.trim();
  const message: RuntimeMessage = token
    ? { type: 'cortex:set_config', token, port }
    : { type: 'cortex:set_config', port };

  saveButton.disabled = true;
  try {
    const response = await sendToBackground<SetConfigResponse>(message);
    if (!response.ok) {
      setStatus(settingsStatus, response.error, 'error');
      return;
    }
    tokenInput.value = '';
    portInput.value = String(response.state.port);
    refreshTokenState(response.state);
    setStatus(settingsStatus, 'Pengaturan tersimpan.', 'ok');
  } catch (error) {
    setStatus(settingsStatus, `Gagal menyimpan: ${String(error)}`, 'error');
  } finally {
    saveButton.disabled = false;
  }
});

testButton.addEventListener('click', async () => {
  testButton.disabled = true;
  setStatus(settingsStatus, 'Menghubungi daemon…');
  try {
    const result = await sendToBackground<TestConnectionResult>({
      type: 'cortex:test_connection',
    });
    if (result.ok) {
      setStatus(settingsStatus, 'Terhubung ke daemon Cortex.', 'ok');
    } else {
      setStatus(settingsStatus, result.error ?? 'Tidak bisa terhubung ke daemon.', 'error');
    }
  } catch (error) {
    setStatus(settingsStatus, `Tes koneksi gagal: ${String(error)}`, 'error');
  } finally {
    testButton.disabled = false;
  }
});

activateButton.addEventListener('click', async () => {
  scopeStatus.textContent = '';
  const parsed = parseScopeInput(scopeInput.value);
  if (parsed.invalid.length > 0) {
    setStatus(
      scopeStatus,
      `Id tidak valid: ${parsed.invalid.join(', ')} (hanya huruf kecil, angka, dan -, maksimal 64 karakter).`,
      'error',
    );
    return;
  }
  if (parsed.ids.length === 0) {
    setStatus(scopeStatus, 'Tulis minimal satu id dokumen untuk scope.', 'error');
    return;
  }

  activateButton.disabled = true;
  try {
    const response = await sendToTab<ActivationResponse>({
      type: 'cortex:activate',
      scope: parsed.ids,
    });
    if (response.ok) {
      setStatus(scopeStatus, response.message, 'ok');
      setStatus(tabState, 'Vault sedang aktif di tab ini.', 'ok');
      activateButton.textContent = 'Aktifkan Ulang';
    } else {
      setStatus(scopeStatus, response.message, 'error');
    }
  } catch {
    setStatus(
      scopeStatus,
      'Tidak bisa mengaktifkan Vault di tab ini. Buka claude.ai lalu muat ulang halamannya.',
      'error',
    );
  } finally {
    activateButton.disabled = false;
  }
});

deactivateButton.addEventListener('click', async () => {
  try {
    await sendToTab<ActivationResponse>({ type: 'cortex:deactivate' });
    setStatus(scopeStatus, 'Vault dinonaktifkan di tab ini.', 'ok');
    setStatus(tabState, 'Vault belum aktif di tab ini.');
    activateButton.textContent = 'Aktifkan Vault';
  } catch {
    setStatus(scopeStatus, 'Tab ini bukan halaman Claude yang aktif.', 'error');
  }
});

async function init(): Promise<void> {
  const id = chrome.runtime.id;
  extensionIdEl.textContent = id;
  pairCommandEl.textContent = `cortex pair ${id}`;
  await loadConfig();
  await refreshTabState();
}

void init();
