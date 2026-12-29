export interface Account { id: string; provider: string; label: string; identity: string; total: number | null; used: number | null }
export interface Job { id: string; name: string; accountId: string; roots: string[]; encrypted: boolean; keyId: string | null; interval: string | null; acOnly: boolean; lastRun: string | null }
export interface Entry { path: string; size: number; modified: number; sha256: string; objectId: string }
export interface Manifest { id: string; jobId: string; jobName: string; accountId: string; created: string; keyId: string | null; entries: Entry[]; verified: boolean }
export interface Snapshot { id: string; jobId: string; jobName: string; accountId: string; created: string; fileCount: number; bytes: number; skipped: number; manifestId: string; keyId: string | null; originalAvailable: boolean }
export interface Disk { name: string; total: number; available: number }
export interface Bootstrap { accounts: Account[]; jobs: Job[]; snapshots: Snapshot[]; disks: Disk[] }
export interface Progress { jobId: string; phase: string; current: string; completed: number; total: number; bytes: number }
export interface Candidate { path: string; source: string; size: number }
export interface Analysis { files: number; bytes: number; groups: { name: string; bytes: number; count: number }[]; largest: Candidate[]; warnings: string[] }
export interface RemoteItem { id: string; name: string; folder: boolean; size: number | null }
export const emptyWorkspace: Bootstrap = { accounts: [], jobs: [], snapshots: [], disks: [] };
export const providers: Record<string, string> = { google: 'Google Drive', onedrive: 'OneDrive', dropbox: 'Dropbox', s3: 'S3 compatible', webdav: 'WebDAV' };
export function bytes(value: number | null | undefined): string {
  if (value == null) return 'Unknown';
  if (value === 0) return '0 B';
  const units = ['B', 'KB', 'MB', 'GB', 'TB', 'PB'];
  const i = Math.min(Math.floor(Math.log(value) / Math.log(1024)), units.length - 1);
  return `${(value / 1024 ** i).toLocaleString(undefined, { maximumFractionDigits: i === 0 ? 0 : 1 })} ${units[i]}`;
}
export function date(value: string | null | undefined): string {
  if (!value) return 'Never';
  const d = new Date(value);
  return Number.isNaN(d.getTime()) ? 'Unknown' : d.toLocaleString(undefined, { month: 'short', day: 'numeric', year: 'numeric', hour: 'numeric', minute: '2-digit' });
}
export function frequency(value: string | null): string {
  if (!value || value === 'manual') return 'Manual';
  if (value.startsWith('minutes:')) return `Every ${value.slice(8)} minutes`;
  return value[0].toUpperCase() + value.slice(1);
}
