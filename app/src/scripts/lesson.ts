import { getLesson } from '../content/lessons';
import { requireElement } from '../lib/dom';
import { loadProgress, recordLessonCompleted } from '../lib/persistence';

const root = document.querySelector<HTMLElement>('#lesson-root');
if (root) {
  const lessonId = root.dataset.lessonId || '';
  if (!getLesson(lessonId)) throw new Error(`unknown lesson: ${lessonId}`);

  const button = requireElement<HTMLButtonElement>('#lesson-complete', root);
  const note = root.querySelector<HTMLElement>('#lesson-complete-note');
  const badge = root.querySelector<HTMLElement>('#lesson-status-badge');

  function render(errorMessage?: string): void {
    const completed = loadProgress(localStorage).lessons?.[lessonId]?.completed === true;
    root!.dataset.lessonCompleted = completed ? 'true' : 'false';
    button.textContent = completed ? 'Completed — click to undo' : 'Mark lesson complete';
    button.classList.toggle('is-complete', completed);
    if (note) {
      note.textContent =
        errorMessage ??
        (completed
          ? 'Saved in this browser. Use Export on the Labs page to back it up.'
          : 'Progress is stored only in Local Storage.');
    }
    if (badge) {
      badge.textContent = completed ? 'Read' : 'Not read';
      badge.classList.toggle('success', completed);
    }
  }

  button.addEventListener('click', () => {
    const completed = loadProgress(localStorage).lessons?.[lessonId]?.completed === true;
    const saved = recordLessonCompleted(localStorage, lessonId, !completed);
    render(saved ? undefined : 'Could not save progress: Local Storage is unavailable or full.');
  });

  render();
}
