import pipes from './lessons/pipes-redirection-and-exit-status.json';
import grep from './lessons/reading-logs-with-grep.json';
import cut from './lessons/cut-fields-and-delimiters.json';
import awk from './lessons/awk-records-and-totals.json';
import shell from './lessons/shell-loops-and-tests.json';

export interface LessonExample {
  command: string;
  output?: string;
}

export interface LessonSection {
  heading: string;
  paragraphs?: string[];
  examples?: LessonExample[];
  note?: string;
}

export interface Lesson {
  id: string;
  title: string;
  track: string;
  order: number;
  minutes: number;
  summary: string;
  objectives: string[];
  sections: LessonSection[];
  keyPoints: string[];
  practiceChallenges: string[];
  practiceTerminal?: boolean;
}

export const lessons: Lesson[] = [pipes, grep, cut, awk, shell]
  .map((lesson) => lesson as unknown as Lesson)
  .sort((a, b) => a.order - b.order);

export function getLesson(id: string): Lesson | undefined {
  return lessons.find((lesson) => lesson.id === id);
}

export function lessonPath(lesson: Pick<Lesson, 'id'>): string {
  return `/lessons/${lesson.id}/`;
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
