import { loadProgress, type ProgressData } from './persistence';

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

export function renderProgressPage(options: ProgressRenderOptions): ProgressRenderResult {
  const root = options.root ?? document;
  const progress = options.progress ?? loadProgress(localStorage);
  const lessons = options.lessons ?? [];
  const challenges = options.challenges ?? [];
  const lessonById = new Map(lessons.map((lesson) => [lesson.id, lesson]));
  const challengeById = new Map(challenges.map((challenge) => [challenge.id, challenge]));
  let lessonsDone = 0;
  let labsDone = 0;

  if (lessons.length > 0) {
    for (const lesson of lessons) {
      if (progress.lessons?.[lesson.id]?.completed === true) lessonsDone += 1;
    }
    root.querySelectorAll<HTMLElement>('[data-lesson-progress]').forEach((element) => {
      const id = element.dataset.lessonProgress || '';
      if (!lessonById.has(id)) return;
      const done = progress.lessons?.[id]?.completed === true;
      setBadge(element, done, 'Read', 'Not read');
    });
  }

  if (challenges.length > 0) {
    for (const challenge of challenges) {
      if (progress.challenges[challenge.id]?.passed === true) labsDone += 1;
    }
    root.querySelectorAll<HTMLElement>('[data-challenge-progress]').forEach((element) => {
      const id = element.dataset.challengeProgress || '';
      if (!challengeById.has(id)) return;
      const done = progress.challenges[id]?.passed === true;
      setBadge(element, done, 'Completed', 'Not started');
    });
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
