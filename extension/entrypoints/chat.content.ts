import { findAdapter } from '../src/adapters';
import { createContentView } from '../src/content/ui';
import { VaultLoop, type Transport } from '../src/loop';
import {
  INSTRUCTION,
  type ActivationResponse,
  type CallResponse,
  type RuntimeMessage,
  type TabStateResponse,
} from '../src/protocol';
import { errorMessage, isValidDocumentId } from '../src/settings';

const TICK_MS = 400;
const HEARTBEAT_MS = 20_000;

export default defineContentScript({
  // Harus sama dengan host_permissions tahap ini (claude.ai).
  matches: ['https://claude.ai/*'],
  runAt: 'document_idle',
  main() {
    const adapter = findAdapter(window.location.href);
    if (!adapter) return;

    const view = createContentView();

    const transport: Transport = {
      async call(command, params, scope) {
        const message: RuntimeMessage = {
          type: 'cortex:call',
          command,
          params,
          scope,
        };
        const response = (await chrome.runtime.sendMessage(message)) as
          | CallResponse
          | undefined;
        if (
          !response ||
          typeof response.ok !== 'boolean' ||
          typeof response.text !== 'string'
        ) {
          throw new Error('balasan background tidak valid');
        }
        return { ok: response.ok, text: response.text };
      },
    };

    const loop = new VaultLoop({
      adapter,
      transport,
      view,
      instruction: INSTRUCTION,
    });

    view.onStop(() => {
      loop.deactivate();
    });

    async function activate(scope: unknown): Promise<ActivationResponse> {
      if (
        !Array.isArray(scope) ||
        scope.length === 0 ||
        !scope.every(
          (item): item is string => typeof item === 'string' && isValidDocumentId(item),
        )
      ) {
        return {
          ok: false,
          message: 'Scope tidak valid: tulis minimal satu id dokumen yang benar.',
        };
      }
      const uniqueScope = [...new Set(scope)];
      return loop.activate(uniqueScope);
    }

    function deactivate(): ActivationResponse {
      loop.deactivate();
      return { ok: true, message: 'Vault dinonaktifkan.' };
    }

    chrome.runtime.onMessage.addListener((raw: unknown, sender, sendResponse) => {
      if (sender.id !== chrome.runtime.id) return false;
      if (typeof raw !== 'object' || raw === null) return false;
      const message = raw as { type?: unknown; scope?: unknown };

      switch (message.type) {
        case 'cortex:activate':
          void activate(message.scope)
            .then((response) => sendResponse(response))
            .catch((error: unknown) =>
              sendResponse({ ok: false, message: errorMessage(error) } satisfies ActivationResponse),
            );
          return true;
        case 'cortex:deactivate':
          sendResponse(deactivate());
          return false;
        case 'cortex:get_state':
          sendResponse({
            active: loop.isActive(),
            scope: loop.getScope(),
          } satisfies TabStateResponse);
          return false;
        default:
          return false;
      }
    });

    setInterval(() => {
      loop.tick();
    }, TICK_MS);

    // Jaga service worker tetap hidup dan sambungkan ulang WebSocket saat Vault aktif.
    setInterval(() => {
      if (!loop.isActive()) return;
      try {
        void chrome.runtime
          .sendMessage({ type: 'cortex:ensure_connection' } satisfies RuntimeMessage)
          .catch(() => undefined);
      } catch {
        // extension dimuat ulang; biarkan halaman disegarkan oleh pengguna
      }
    }, HEARTBEAT_MS);
  },
});
