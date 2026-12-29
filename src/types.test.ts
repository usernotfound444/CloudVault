import { describe, expect, it } from 'vitest';
import { bytes, date, frequency } from './types';

describe('workspace formatting', () => {
  it('formats measured storage without inventing unknown values', () => {
    expect(bytes(null)).toBe('Unknown');
    expect(bytes(0)).toBe('0 B');
    expect(bytes(1024)).toBe('1 KB');
    expect(bytes(1024 ** 3)).toBe('1 GB');
  });
  it('labels schedules and missing dates', () => {
    expect(frequency(null)).toBe('Manual');
    expect(frequency('weekly')).toBe('Weekly');
    expect(frequency('minutes:45')).toBe('Every 45 minutes');
    expect(date(null)).toBe('Never');
    expect(date('invalid')).toBe('Unknown');
  });
});
