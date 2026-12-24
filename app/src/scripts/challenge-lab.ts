import { loadChallenge } from '../content/challenge-loader';
import type { Challenge } from '../content/schema';
import { requireElement } from '../lib/dom';
import { LabRuntime } from '../lib/lab-runtime';
import { loadProgress, recordValidatedPass } from '../lib/persistence/progress';

const root = document.querySelector<HTMLElement>('#challenge-root');
if (root) {
  void (async () => {
    const challengeId = root.dataset.challengeId || '';
    const loadedChallenge = await loadChallenge(challengeId);
    if (!loadedChallenge) {
      throw new Error(`unknown challenge: ${challengeId}`);
    }
    const challenge: Challenge = loadedChallenge;

    const statusEl = requireElement<HTMLElement>('#engine-status', root);
    const termHost = requireElement<HTMLElement>('#challenge-terminal', root);
    const form = requireElement<HTMLFormElement>('#challenge-form', root);
    const input = requireElement<HTMLInputElement>('#challenge-input', root);
    const checkButton = requireElement<HTMLButtonElement>('#check-command', root);
    const stopButton = requireElement<HTMLButtonElement>('#stop-command', root);
    const resetButton = requireElement<HTMLButtonElement>('#reset-session', root);
    const resultEl = requireElement<HTMLElement>('#validation-result', root);
    const progressEl = requireElement<HTMLElement>('#challenge-progress', root);
    const workspace = root.querySelector<HTMLElement>('#lab-workspace');
    const divider = root.querySelector<HTMLElement>('#lab-divider');

    if (workspace && divider) {
      const MIN_BRIEF = 280;
      const MAX_BRIEF = 620;
      let dragging = false;
      const currentWidth = () =>
        Number(divider.getAttribute('aria-valuenow')) || workspace.getBoundingClientRect().left + 400;
      const setBriefWidth = (width: number) => {
        const clamped = Math.min(MAX_BRIEF, Math.max(MIN_BRIEF, width));
        workspace.style.setProperty('--brief-width', `${Math.round(clamped)}px`);
        divider.setAttribute('aria-valuenow', String(Math.round(clamped)));
      };
      divider.addEventListener('pointerdown', (event) => {
        dragging = true;
        divider.classList.add('dragging');
        divider.setPointerCapture?.(event.pointerId);
        document.body.style.userSelect = 'none';
        event.preventDefault();
      });
      window.addEventListener('pointermove', (event) => {
        if (!dragging) return;
        setBriefWidth(event.clientX - workspace.getBoundingClientRect().left);
      });
      const endDrag = () => {
        if (!dragging) return;
        dragging = false;
        divider.classList.remove('dragging');
        document.body.style.userSelect = '';
      };
      window.addEventListener('pointerup', endDrag);
      window.addEventListener('pointercancel', endDrag);
      divider.addEventListener('keydown', (event) => {
        if (event.key === 'ArrowLeft') {
          event.preventDefault();
          setBriefWidth(currentWidth() - 24);
        } else if (event.key === 'ArrowRight') {
          event.preventDefault();
          setBriefWidth(currentWidth() + 24);
        }
      });
    }

    function renderProgress(): void {
      const progress = loadProgress(localStorage);
      const done = progress.challenges[challengeId]?.passed === true;
      progressEl.textContent = done ? 'Completed' : 'Not started';
      progressEl.classList.toggle('success', done);
    }

    function showResult(
      kind: 'success' | 'fail' | 'warning',
      message: string,
      status?: 'pass' | 'fail' | 'warning',
    ): void {
      resultEl.hidden = false;
      resultEl.className = `notice ${kind}`;
      resultEl.textContent = message;
      resultEl.dataset.status = status ?? (kind === 'success' ? 'pass' : kind === 'fail' ? 'fail' : 'warning');
    }

    let runtime!: LabRuntime;

    function syncControls(): void {
      const busy = runtime.isBusy;
      const phase = runtime.phase;
      input.disabled = busy;
      checkButton.disabled = busy;
      resetButton.disabled = busy;
      stopButton.disabled = phase === 'booting' || phase === 'terminated';
    }

    runtime = new LabRuntime({
      root,
      statusEl,
      terminalHost: termHost,
      rows: 16,
      init: { mode: 'challenge', fixtures: challenge.fixtures.visible },
      prompt: '$ ',
      status: {
        booting: 'Booting engine…',
        failed: 'engine failed — reset to restart',
      },
      onPhaseChange: () => syncControls(),
      onEngineFailure: (error) => {
        showResult('fail', `Engine failed: ${error.message}. Use Reset session to restart.`);
      },
      onCommandStart: (command) => {
        input.value = command;
      },
    });
    syncControls();

    async function resetSession(): Promise<void> {
      const init = { mode: 'challenge' as const, fixtures: challenge.fixtures.visible };
      await runtime.runExclusive('resetting…', async (session) => {
        if (session.currentState === 'failed') {
          await session.restart(init);
        } else {
          await session.reinit(init);
        }
      });
      input.value = '';
      resultEl.hidden = true;
      runtime.shell.resetScreen([
        '\x1b[33m[session reset] — files remounted in /work.\x1b[0m',
        'Type a shell command in the terminal and press Enter.',
      ]);
    }

    async function checkAnswer(): Promise<void> {
      if (runtime.isBusy) return;
      const command = input.value.trim();
      if (!command) {
        showResult('warning', 'Run a command in the terminal, or enter an answer command to check.');
        input.focus();
        return;
      }
      try {
        await runtime.runExclusive('checking…', async (session) => {
          const res = await session.validate(
            challenge,
            command,
            challenge.fixtures.visible,
            challenge.fixtures.hidden,
          );
          if (res.status === 'pass') {
            const saved = recordValidatedPass(localStorage, challengeId, res);
            if (saved) {
              renderProgress();
              showResult('success', 'Passed! Your command matched both the visible and hidden fixtures.');
            } else {
              showResult(
                'warning',
                'Passed! Your command matched both fixtures, but progress could not be saved to Local Storage.',
                'pass',
              );
            }
          } else {
            const classification = res.classification || 'fail';
            const hints = Array.isArray(res.hints) ? res.hints.filter(Boolean).join(' ') : '';
            const detail = res.detail && typeof res.detail === 'object' ? res.detail : null;
            let message = `Not yet (${classification}). ${hints}`.trim();
            if (detail?.kind) message += ` Detail: ${detail.kind}.`;
            showResult('fail', message);
          }
        });
      } catch (error) {
        showResult('fail', 'Validation failed: ' + (error instanceof Error ? error.message : String(error)));
      } finally {
        runtime.shell.focus();
      }
    }

    form.addEventListener('submit', (event) => {
      event.preventDefault();
      void checkAnswer();
    });

    stopButton.addEventListener('click', () => {
      void runtime.interrupt();
    });

    resetButton.addEventListener('click', async () => {
      if (runtime.isBusy) return;
      try {
        await resetSession();
      } catch (error) {
        runtime.term.writeln(
          '\x1b[31mERROR: ' + (error instanceof Error ? error.message : String(error)) + '\x1b[0m',
        );
        showResult('fail', 'Reset failed: ' + (error instanceof Error ? error.message : String(error)));
      } finally {
        runtime.shell.focus();
      }
    });

    input.addEventListener('keydown', (event) => {
      if (event.key === 'Escape') {
        input.value = '';
        resultEl.hidden = true;
      }
    });

    window.addEventListener('pagehide', () => {
      runtime.dispose();
    });

    renderProgress();
    runtime.term.writeln('Anvesana challenge session');
    runtime.term.writeln('Type a shell command in this terminal and press Enter.');
    runtime.term.writeln('Use the box below only to check your answer.');

    (async () => {
      try {
        await runtime.boot();
        runtime.term.writeln('\x1b[32mengine ready\x1b[0m');
        runtime.shell.focus();
      } catch (error) {
        runtime.term.writeln(
          '\x1b[31mFATAL: ' + (error instanceof Error ? error.message : String(error)) + '\x1b[0m',
        );
      }
    })();
  })();
}
