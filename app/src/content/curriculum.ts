import { challenges, type Challenge } from './challenges';
import { lessons, type Lesson } from './lessons';

export interface CurriculumTrack {
  name: string;
  description: string;
  lessons: Lesson[];
  challenges: Challenge[];
}

const trackDefinitions = [
  {
    name: 'Linux CLI Fundamentals',
    description: 'The stream model, redirection, and exit status that every later lab builds on.',
  },
  {
    name: 'Log Analysis',
    description: 'Search, filter, and count what happened in a service log.',
  },
  {
    name: 'Text Processing',
    description: 'Select fields, aggregate records, and build small text pipelines.',
  },
  {
    name: 'Shell Workflows',
    description: 'Use tests, branches, and loops to turn a command into a repeatable script.',
  },
];

export const curriculumTracks: CurriculumTrack[] = trackDefinitions.map((definition) => ({
  ...definition,
  lessons: lessons.filter((lesson) => lesson.track === definition.name),
  challenges: challenges.filter((challenge) => challenge.track === definition.name),
}));

export const totalLessons = lessons.length;
export const totalChallenges = challenges.length;
