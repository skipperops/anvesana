import pipes from './lessons/pipes-redirection-and-exit-status.json';
import grep from './lessons/reading-logs-with-grep.json';
import cut from './lessons/cut-fields-and-delimiters.json';
import awk from './lessons/awk-records-and-totals.json';
import shell from './lessons/shell-loops-and-tests.json';
import { assertValidLesson, type Lesson } from './schema';
import { withBase } from '../lib/paths';

export type { Lesson, LessonExample, LessonSection } from './schema';

const lessonFiles: Array<[string, unknown]> = [
  ['pipes-redirection-and-exit-status', pipes],
  ['reading-logs-with-grep', grep],
  ['cut-fields-and-delimiters', cut],
  ['awk-records-and-totals', awk],
  ['shell-loops-and-tests', shell],
];

export const lessons: Lesson[] = lessonFiles
  .map(([label, value]) => assertValidLesson(value, `lesson ${label}`))
  .sort((a, b) => a.order - b.order);

export function getLesson(id: string): Lesson | undefined {
  return lessons.find((lesson) => lesson.id === id);
}

export function lessonPath(lesson: Pick<Lesson, 'id'>): string {
  return withBase(`/lessons/${lesson.id}/`);
}

export function lessonsForChallenge(challengeId: string): Lesson[] {
  return lessons.filter((lesson) => lesson.practiceChallenges.includes(challengeId));
}

export function lessonNeighbors(id: string): { previous?: Lesson; next?: Lesson } {
  const index = lessons.findIndex((lesson) => lesson.id === id);
  return {
    previous: index > 0 ? lessons[index - 1] : undefined,
    next: index >= 0 && index < lessons.length - 1 ? lessons[index + 1] : undefined,
  };
}
