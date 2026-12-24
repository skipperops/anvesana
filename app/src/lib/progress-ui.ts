import { loadProgress } from './persistence/progress';
import type { ProgressData } from './persistence/validation';

export interface ProgressItem {
  id: string;
}

export interface ProgressRenderOptions {
  root?: ParentNode;
  progress?: ProgressData;
  lessons?: readonly ProgressItem[];
  challenges?: readonly ProgressItem[];
  summary?: 'combined' | 'lessons' | 'labs';
}

export interface ProgressRenderResult {
  lessonsDone: number;
  labsDone: number;
  lessonsTotal: number;
  labsTotal: number;
}

function setBadge(element: HTMLElement, done: boolean, doneLabel: string, todoLabel: string): void {
  element.textContent = done ? doneLabel : todoLabel;
  element.classList.toggle('success', done);
}

/**
 * Render local progress against the items present in the page DOM. Pages no
 * longer import the full content catalog into client scripts; when explicit
 * item lists are omitted, totals are derived from the unique progress badges.
 */
export function renderProgressPage(options: ProgressRenderOptions): ProgressRenderResult {
  const root = options.root ?? document;
  const progress = options.progress ?? loadProgress(localStorage);

  const lessonBadges = Array.from(root.querySelectorAll<HTMLElement>('[data-lesson-progress]'));
  const challengeBadges = Array.from(root.querySelectorAll<HTMLElement>('[data-challenge-progress]'));
  const lessons =
    options.lessons ??
    Array.from(new Set(lessonBadges.map((element) => element.dataset.lessonProgress || '')))
      .filter(Boolean)
      .map((id) => ({ id }));
  const challenges =
    options.challenges ??
    Array.from(new Set(challengeBadges.map((element) => element.dataset.challengeProgress || '')))
      .filter(Boolean)
      .map((id) => ({ id }));

  const lessonById = new Map(lessons.map((lesson) => [lesson.id, lesson]));
  const challengeById = new Map(challenges.map((challenge) => [challenge.id, challenge]));
  let lessonsDone = 0;
  let labsDone = 0;

  if (lessons.length > 0) {
    for (const lesson of lessons) {
      if (progress.lessons?.[lesson.id]?.completed === true) lessonsDone += 1;
    }
    for (const element of lessonBadges) {
      const id = element.dataset.lessonProgress || '';
      if (!lessonById.has(id)) continue;
      const done = progress.lessons?.[id]?.completed === true;
      setBadge(element, done, 'Read', 'Not read');
    }
  }

  if (challenges.length > 0) {
    for (const challenge of challenges) {
      if (progress.challenges[challenge.id]?.passed === true) labsDone += 1;
    }
    for (const element of challengeBadges) {
      const id = element.dataset.challengeProgress || '';
      if (!challengeById.has(id)) continue;
      const done = progress.challenges[id]?.passed === true;
      setBadge(element, done, 'Completed', 'Not started');
    }
  }

  const mode = options.summary;
  const summary = root.querySelector<HTMLElement>('[data-progress-summary]');
  const bar = root.querySelector<HTMLElement>('[data-progress-bar]');
  if (mode === 'combined' && summary && lessons.length > 0 && challenges.length > 0) {
    summary.textContent = `${lessonsDone} / ${lessons.length} lessons · ${labsDone} / ${challenges.length} labs`;
    const total = lessons.length + challenges.length;
    if (bar) bar.style.width = `${total ? ((lessonsDone + labsDone) / total) * 100 : 0}%`;
  } else if (mode === 'lessons' && summary && lessons.length > 0) {
    summary.textContent = `${lessonsDone} / ${lessons.length} lessons completed`;
    if (bar) bar.style.width = `${(lessonsDone / lessons.length) * 100}%`;
  } else if (mode === 'labs' && summary && challenges.length > 0) {
    summary.textContent = `${labsDone} / ${challenges.length} labs completed`;
    if (bar) bar.style.width = `${(labsDone / challenges.length) * 100}%`;
  }

  return {
    lessonsDone,
    labsDone,
    lessonsTotal: lessons.length,
    labsTotal: challenges.length,
  };
}
