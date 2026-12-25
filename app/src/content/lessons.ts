import lesson1 from './lessons/pipes-redirection-and-exit-status.json';
import lesson2 from './lessons/finding-files-with-find.json';
import lesson3 from './lessons/reading-logs-with-grep.json';
import lesson4 from './lessons/triaging-http-access-logs.json';
import lesson5 from './lessons/latency-percentiles.json';
import lesson6 from './lessons/investigating-failed-ssh-logins.json';
import lesson7 from './lessons/cut-fields-and-delimiters.json';
import lesson8 from './lessons/sorting-and-counting-with-sort-and-uniq.json';
import lesson9 from './lessons/awk-records-and-totals.json';
import lesson10 from './lessons/editing-configs-with-sed.json';
import lesson11 from './lessons/disk-and-process-snapshots.json';
import lesson12 from './lessons/shell-loops-and-tests.json';
import lesson13 from './lessons/safer-deploy-scripts.json';
import lesson14 from './lessons/pre-deploy-config-checks.json';
import { assertValidLesson, type Lesson } from './schema';
import { withBase } from '../lib/paths';

export type { Lesson, LessonExample, LessonSection } from './schema';

const lessonFiles: Array<[string, unknown]> = [
  ['pipes-redirection-and-exit-status', lesson1],
  ['finding-files-with-find', lesson2],
  ['reading-logs-with-grep', lesson3],
  ['triaging-http-access-logs', lesson4],
  ['latency-percentiles', lesson5],
  ['investigating-failed-ssh-logins', lesson6],
  ['cut-fields-and-delimiters', lesson7],
  ['sorting-and-counting-with-sort-and-uniq', lesson8],
  ['awk-records-and-totals', lesson9],
  ['editing-configs-with-sed', lesson10],
  ['disk-and-process-snapshots', lesson11],
  ['shell-loops-and-tests', lesson12],
  ['safer-deploy-scripts', lesson13],
  ['pre-deploy-config-checks', lesson14],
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
