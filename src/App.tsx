import React, { useCallback, useEffect, useState } from 'react';
import { invoke } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';
import { open } from '@tauri-apps/plugin-dialog';
import {
  Activity, Archive, BarChart3, CalendarClock, CheckCircle2, ChevronRight, Cloud, CloudDownload,
  FolderSearch, HardDrive, History, LayoutDashboard, Menu, Settings2, ShieldEllipsis,
  X, FolderOpen, Download, type LucideIcon
} from 'lucide-react';
import { AccountForm, JobForm, RecoveryKeyForm } from './forms';
import { Accounts, Analytics, Analyzer, Cleanup, Explorer, Jobs, Overview, Queue, Recovery, Schedules, Settings, SnapshotTable,
  type Page, type PageProps } from './pages';
import { BrandMark, Modal, Notice, Pill } from './ui';
import { type Bootstrap, type Job, type Manifest, type Progress, type Snapshot, bytes, date, emptyWorkspace } from './types';

const navigation: { group: string; items: { id: Page; label: string; icon: LucideIcon; description: string }[] }[] = [
  { group: 'WORKSPACE', items: [
    { id: 'overview', label: 'Overview', icon: LayoutDashboard, description: 'Your local backup workspace at a glance.' },
    { id: 'accounts', label: 'Cloud Accounts', icon: Cloud, description: 'Connect and manage your cloud destinations.' },
    { id: 'jobs', label: 'Backup Manager', icon: Archive, description: 'Configure and run your backup jobs.' },
    { id: 'schedules', label: 'Scheduled Backups', icon: CalendarClock, description: 'Review recurring backups and Windows schedules.' }
  ] },
  { group: 'STORAGE', items: [
    { id: 'analyzer', label: 'Storage Analyzer', icon: HardDrive, description: 'Measure local file sizes and storage distribution.' },
    { id: 'cleanup', label: 'Smart Cleanup', icon: ShieldEllipsis, description: 'Review verified files for safe local cleanup.' },
    { id: 'explorer', label: 'Cloud Explorer', icon: FolderSearch, description: 'Browse metadata from connected cloud accounts.' },
    { id: 'queue', label: 'Transfer Queue', icon: Activity, description: 'Monitor and control active backup transfers.' }
  ] },
  { group: 'RECOVERY', items: [
    { id: 'recovery', label: 'Recovery Center', icon: CloudDownload, description: 'Discover and restore verified cloud backups.' },
    { id: 'history', label: 'Backup History', icon: History, description: 'Review completed backup snapshots.' },
    { id: 'analytics', label: 'Analytics', icon: BarChart3, description: 'Explore measured backup and storage activity.' }
  ] }
];
const allPages = navigation.flatMap(g => g.items);
const settingsPage = { id: 'settings' as Page, label: 'Security & Settings', icon: Settings2, description: 'Manage recovery material and workspace settings.' };

function SnapshotDialog({ snapshot, restoreInitially, onClose, confirm, notify }: {
  snapshot: Snapshot; restoreInitially: boolean; onClose: () => void; confirm: PageProps['confirm']; notify: (s: string) => void;
}) {
  const [manifest, setManifest] = useState<Manifest | null>(null);
  const [restoring, setRestoring] = useState(restoreInitially);
  const [selected, setSelected] = useState<Set<string>>(new Set());
  const [destination, setDestination] = useState('');
  const [original, setOriginal] = useState(false);
  const [conflict, setConflict] = useState('keep');
  const [error, setError] = useState('');
  const [search, setSearch] = useState('');
  useEffect(() => {
    let valid = true;
    invoke<Manifest>('manifest', { id: snapshot.id }).then(m => {if (valid) {setManifest(m); setSelected(new Set(m.entries.map(e => e.path)));}})
      .catch(e => {if (valid) setError(String(e));});
    return () => { valid = false; };
  }, [snapshot.id]);
  async function choose() {
    try {const p = await open({ directory: true, multiple: false, title: 'Choose restore destination' }); if (typeof p === 'string') setDestination(p);}
    catch (e) {setError(String(e));}
  }
  function toggle(path: string) {setSelected(s => {const n = new Set(s); if (n.has(path)) n.delete(path); else n.add(path); return n;});}
  function restore() {
    if ((!original && !destination) || !selected.size) return;
    confirm('Approve restore?', `Restore ${selected.size} file(s) to ${original ? 'their original locations' : 'the selected folder'}. Conflict policy: ${conflict === 'keep' ? 'keep both' : conflict}.`, async () => {
      const count = await invoke<number>('restore_backup', { id: snapshot.id, selected: [...selected], destination, conflict, approved: true, original });
      notify(`${count} file(s) restored and verified`); onClose();
    });
  }
  return <Modal wide title={restoring ? 'Restore snapshot' : 'Snapshot details'} subtitle={`${snapshot.jobName} · ${date(snapshot.created)}`} onClose={onClose}>
    <div className="review-list"><div><span>Files</span><strong>{snapshot.fileCount}</strong></div><div><span>Logical size</span><strong>{bytes(snapshot.bytes)}</strong></div>
      <div><span>Verification</span><Pill tone="green"><CheckCircle2 size={13}/> Verified</Pill></div></div>
    {restoring && <>
      {snapshot.originalAvailable && <label className="field"><span>Restore location</span><select value={original ? 'original' : 'folder'} onChange={e => setOriginal(e.target.value === 'original')}>
        <option value="folder">Choose a folder</option><option value="original">Original locations</option></select></label>}
      {!original && <label className="field"><span>Restore destination</span><div className="input-action"><input readOnly value={destination} placeholder="Choose a folder"/>
        <button className="button secondary" onClick={choose}><FolderOpen size={16}/> Browse</button></div></label>
      }
      <label className="field"><span>Existing files</span><select value={conflict} onChange={e => setConflict(e.target.value)}>
        <option value="keep">Keep both</option><option value="skip">Skip existing files</option><option value="replace">Replace after approval</option></select></label>
    </>}
    <div className="selection-head"><strong>{restoring ? `Selected files · ${selected.size}` : 'Files in snapshot'}</strong>
      {restoring && manifest && <button className="text-button" onClick={() => setSelected(selected.size ? new Set() : new Set(manifest.entries.map(e => e.path)))}>{selected.size ? 'Clear selection' : 'Select all'}</button>}</div>
    <input className="search-input" placeholder="Filter files" value={search} onChange={e => setSearch(e.target.value)}/>
    <div className="selection-list">{manifest?.entries.filter(e => e.path.toLowerCase().includes(search.toLowerCase())).slice(0, 500).map(e =>
      <label className="select-row" key={e.path}>{restoring && <input type="checkbox" checked={selected.has(e.path)} onChange={() => toggle(e.path)}/>}
        <span><strong>{e.path}</strong></span><b>{bytes(e.size)}</b></label>)}
      {!manifest && !error && <p className="muted">Loading snapshot…</p>}</div>
    {error && <div className="form-error">{error}</div>}
    <div className="modal-actions"><button className="button secondary" onClick={onClose}>Close</button>
      {restoring ? <button className="button primary" disabled={(!original && !destination) || !selected.size} onClick={restore}><Download size={16}/> Review restore</button> :
        <button className="button primary" disabled={!manifest} onClick={() => setRestoring(true)}><CloudDownload size={16}/> Restore files</button>}</div>
  </Modal>;
}
function Guide({ onClose }: { onClose: () => void }) {
  return <Modal title="CloudVault safety guide" subtitle="A quick guide to your backup workflow." onClose={onClose}>
    <div className="guide-steps">
      <div><b>1</b><span><strong>Connect a destination</strong><p>Authorize a cloud account or enter an HTTPS storage endpoint.</p></span></div>
      <div><b>2</b><span><strong>Choose your sources</strong><p>Create a job with files or folders and select a schedule.</p></span></div>
      <div><b>3</b><span><strong>Verify the backup</strong><p>CloudVault reads uploaded files back and compares their SHA-256 hashes.</p></span></div>
      <div><b>4</b><span><strong>Restore or review cleanup</strong><p>Restore into a chosen folder. Cleanup requires a separate review and rechecks each file.</p></span></div>
    </div><Notice>Cloud backups remain when local files are deleted. Export recovery keys before relying on encrypted backups.</Notice>
    <div className="modal-actions"><button className="button primary" onClick={onClose}>Got it</button></div>
  </Modal>;
}
export default function App() {
  const [page, setPage] = useState<Page>('overview');
  const [data, setData] = useState<Bootstrap>(emptyWorkspace);
  const [loadError, setLoadError] = useState('');
  const [modal, setModal] = useState<'account' | 'job' | 'key' | 'guide' | 'snapshot' | null>(null);
  const [editing, setEditing] = useState<Job | undefined>();
  const [keyId, setKeyId] = useState<string | undefined>();
  const [chosen, setChosen] = useState<{ snapshot: Snapshot; restore: boolean } | null>(null);
  const [confirmation, setConfirmation] = useState<{ title: string; description: string; action: () => Promise<void> } | null>(null);
  const [confirmBusy, setConfirmBusy] = useState(false);
  const [progress, setProgress] = useState<Record<string, Progress>>({});
  const [toast, setToast] = useState<{ message: string; error: boolean } | null>(null);
  const [sidebarOpen, setSidebarOpen] = useState(false);
  const notify = useCallback((message: string, error = false) => setToast({ message, error }), []);
  const refresh = useCallback(async () => {
    try {setData(await invoke<Bootstrap>('bootstrap')); setLoadError('');}
    catch (e) {setLoadError(String(e));}
  }, []);
  useEffect(() => {void refresh();}, [refresh]);
  useEffect(() => {
    if (!toast) return;
    const timer = window.setTimeout(() => setToast(null), toast.error ? 9000 : 4000);
    return () => window.clearTimeout(timer);
  }, [toast]);
  useEffect(() => {
    let disposed = false;
    const cleanups: (() => void)[] = [];
    function add(p: Promise<() => void>) {p.then(fn => {if (disposed) fn(); else cleanups.push(fn);}).catch(() => {});}
    add(listen<Progress>('vault-progress', e => setProgress(p => ({ ...p, [e.payload.jobId]: e.payload }))));
    add(listen<Snapshot>('vault-complete', e => {setProgress(p => {const n = { ...p }; delete n[e.payload.jobId]; return n;}); void refresh(); notify('Backup completed and verified');}));
    add(listen<{ jobId: string; message: string }>('vault-error', e => {
      setProgress(p => {const n = { ...p }; delete n[e.payload.jobId]; return n;});
      const { jobId, message } = e.payload;
      if (message.includes('Mass-change review required.')) {
        setConfirmation({ title: 'Review mass changes?', description: message, action: async () => {
          await invoke('start_backup', { id: jobId, allowMassChange: true });
          notify('Backup started');
        } });
      } else notify(message, true);
    }));
    return () => {disposed = true; cleanups.forEach(fn => fn());};
  }, [refresh, notify]);
  const navigate = (p: Page) => {setPage(p); setSidebarOpen(false);};
  const createJob = (job?: Job) => {setEditing(job); setModal('job');};
  const connect = () => setModal('account');
  const snapshot = (s: Snapshot, restore = false) => {setChosen({ snapshot: s, restore }); setModal('snapshot');};
  const confirm: PageProps['confirm'] = (title, description, action) => setConfirmation({ title, description, action });
  const run = (fn: () => Promise<void>) => {void fn().catch(e => notify(String(e), true));};
  const props: PageProps = { data, navigate, connect, createJob, snapshot, refresh, run, confirm, notify, progress,
    importKey: () => {setKeyId(undefined); setModal('key');}, exportKey: key => {setKeyId(key); setModal('key');}, guide: () => setModal('guide') };
  const active = allPages.find(p => p.id === page) || settingsPage;
  function saved() {void refresh(); notify('Workspace updated');}
  async function approved() {
    if (!confirmation) return;
    setConfirmBusy(true);
    try {await confirmation.action(); setConfirmation(null);}
    catch (e) {notify(String(e), true); setConfirmation(null);} finally {setConfirmBusy(false);}
  }
  function content() {
    switch (page) {
      case 'overview': return <Overview {...props}/>;
      case 'accounts': return <Accounts {...props}/>;
      case 'jobs': return <Jobs {...props}/>;
      case 'schedules': return <Schedules {...props}/>;
      case 'analyzer': return <Analyzer/>;
      case 'cleanup': return <Cleanup {...props}/>;
      case 'explorer': return <Explorer {...props}/>;
      case 'queue': return <Queue {...props}/>;
      case 'recovery': return <Recovery {...props}/>;
      case 'history': return <SnapshotTable {...props}/>;
      case 'analytics': return <Analytics {...props}/>;
      case 'settings': return <Settings {...props}/>;
    }
  }
  return <div className="app-shell">
    {sidebarOpen && <button className="sidebar-scrim" aria-label="Close navigation" onClick={() => setSidebarOpen(false)}/>}
    <aside className={`sidebar ${sidebarOpen ? 'open' : ''}`}>
      <div className="brand"><BrandMark/><div><strong>CloudVault</strong><span>CHANDAN LABS</span></div></div>
      <nav aria-label="Main navigation">
        {navigation.map(g => <div className="nav-group" key={g.group}><div className="nav-heading">{g.group}</div>
          {g.items.map(({ id, label, icon: Icon }) => <button key={id} className={`nav-item ${page === id ? 'active' : ''}`} onClick={() => navigate(id)} aria-current={page === id ? 'page' : undefined}>
            <Icon size={19} strokeWidth={1.8}/><span>{label}</span>{id === 'queue' && Object.keys(progress).length > 0 && <b className="nav-count">{Object.keys(progress).length}</b>}
          </button>)}</div>)}
      </nav>
      <div className="sidebar-bottom"><button className={`nav-item ${page === 'settings' ? 'active' : ''}`} onClick={() => navigate('settings')}>
        <Settings2 size={19} strokeWidth={1.8}/><span>Security & Settings</span></button>
        <div className="sidebar-brand"><span className="labs-mark">C</span><span><strong>Chandan Labs</strong><small>Desktop edition</small></span><b>v1.0</b></div></div>
    </aside>
    <div className="workspace">
      <header className="topbar"><div className="crumb"><button className="icon-button mobile-menu" aria-label="Open navigation" onClick={() => setSidebarOpen(true)}><Menu size={20}/></button>
        <span>Workspace</span><ChevronRight size={15}/><strong>{active.label}</strong></div>
        <div className="local-status"><span/> Local workspace</div></header>
      <main className="main-content" key={page}>
        <div className="page-heading"><div><h1>{active.label}</h1><p>{active.description}</p></div></div>
        {loadError && <div className="form-error">Could not load the local workspace. {loadError} <button className="text-button" onClick={() => void refresh()}>Retry</button></div>}
        {content()}
      </main>
    </div>
    {modal === 'account' && <AccountForm onClose={() => setModal(null)} onSaved={saved}/>}
    {modal === 'job' && <JobForm accounts={data.accounts} job={editing} onClose={() => setModal(null)} onSaved={saved} onConnect={connect}/>}
    {modal === 'key' && <RecoveryKeyForm keyId={keyId} onClose={() => setModal(null)} onDone={() => notify(keyId ? 'Recovery key exported and verified' : 'Recovery key imported')}/>}
    {modal === 'guide' && <Guide onClose={() => setModal(null)}/>}
    {modal === 'snapshot' && chosen && <SnapshotDialog snapshot={chosen.snapshot} restoreInitially={chosen.restore} onClose={() => setModal(null)} confirm={confirm} notify={notify}/>}
    {confirmation && <Modal title={confirmation.title} onClose={() => !confirmBusy && setConfirmation(null)}>
      <p className="confirm-copy">{confirmation.description}</p><div className="modal-actions">
        <button className="button secondary" disabled={confirmBusy} onClick={() => setConfirmation(null)}>Cancel</button>
        <button className="button primary" disabled={confirmBusy} onClick={() => void approved()}>{confirmBusy ? 'Working…' : 'Approve'}</button></div>
    </Modal>}
    {toast && <div className={`toast ${toast.error ? 'error' : ''}`} role="status"><span>{toast.message}</span><button className="icon-button" aria-label="Dismiss" onClick={() => setToast(null)}><X size={16}/></button></div>}
  </div>;
}
