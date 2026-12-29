import React, { useEffect, useState } from 'react';
import { invoke } from '@tauri-apps/api/core';
import { open, save } from '@tauri-apps/plugin-dialog';
import {
  Activity, Archive, ArrowDownToLine, ArrowRight, ArrowUpRight, BarChart3, CalendarClock, CheckCircle2,
  ChevronRight, Cloud, CloudDownload, CloudUpload, Database, File, FileCheck2, FileText, Folder,
  FolderOpen, HardDrive, History, KeyRound, LockKeyhole, Pause, Play,
  Plus, RefreshCw, Search, Settings2, Shield, ShieldCheck, Trash2, Unplug, X
} from 'lucide-react';
import { type Analysis, type Bootstrap, type Candidate, type Job, type Progress, type RemoteItem, type Snapshot, bytes, date, frequency, providers } from './types';
import { Empty, HeroArt, Metric, Notice, PanelTitle, Pill, SetupStep, ShieldNote } from './ui';

export type Page = 'overview' | 'accounts' | 'jobs' | 'schedules' | 'analyzer' | 'cleanup' | 'explorer' | 'queue' | 'recovery' | 'history' | 'analytics' | 'settings';
export type Confirm = (title: string, description: string, action: () => Promise<void>) => void;
export interface PageProps {
  data: Bootstrap; navigate: (page: Page) => void; connect: () => void; createJob: (job?: Job) => void;
  snapshot: (s: Snapshot, restore?: boolean) => void; refresh: () => Promise<void>;
  run: (fn: () => Promise<void>) => void; confirm: Confirm; notify: (message: string) => void;
  progress: Record<string, Progress>; importKey: () => void; exportKey: (key: string) => void; guide: () => void;
}
export function Overview({ data, navigate, connect, createJob, snapshot, guide }: PageProps) {
  const disk = data.disks[0];
  const ready = data.accounts.length > 0;
  const total = data.snapshots.reduce((n, s) => n + s.bytes, 0);
  return <>
    <section className="hero">
      <div className="hero-copy"><div className="eyebrow"><span className="eyebrow-dot"/> BACKUP WORKSPACE</div>
        <h2>{ready ? 'Your backup workspace' : 'Protect your files with CloudVault'}</h2>
        <p>{ready ? 'Manage verified backups, cloud destinations, and recovery from one local workspace.' : 'Connect your cloud storage and create verified backups with a clear path to recovery.'}</p>
        <div className="inline-actions"><button className="button primary" onClick={ready ? () => createJob() : connect}>
          {ready ? <Plus size={17}/> : <Cloud size={17}/>} {ready ? 'Create backup job' : 'Connect cloud account'}</button>
          <button className="button ghost" onClick={guide}>How it works <ArrowUpRight size={15}/></button></div>
      </div><HeroArt/>
    </section>
    <div className="section-heading"><div><div className="overline">WORKSPACE STATUS</div><h2>At a glance</h2></div><ShieldNote/></div>
    <div className="metrics-grid">
      <Metric icon={Cloud} label="Cloud accounts" value={String(data.accounts.length)} detail={ready ? 'Connected destinations' : 'No accounts connected'} tone="cyan"/>
      <Metric icon={Archive} label="Backup snapshots" value={String(data.snapshots.length)} detail="Verified snapshots" tone="violet"/>
      <Metric icon={FileCheck2} label="Snapshot data" value={bytes(total)} detail="Across completed snapshots" tone="blue"/>
      <Metric icon={HardDrive} label="Local free space" value={disk ? bytes(disk.available) : 'Unknown'} detail={disk ? `Available on ${disk.name}` : 'No fixed drive detected'} tone="teal"/>
    </div>
    <div className="overview-bottom">
      <section className="card recent-card"><PanelTitle title="Recent snapshots" description="Your latest verified backup history."
        action={<button className="text-button" onClick={() => navigate('history')}>View history <ArrowRight size={15}/></button>}/>
        {data.snapshots.length ? <div className="snapshot-list">{data.snapshots.slice(0, 4).map(s => <button className="snapshot-row" key={s.id} onClick={() => snapshot(s)}>
          <span className="row-icon"><Archive size={18}/></span><span><strong>{s.jobName}</strong><small>{date(s.created)} · {s.fileCount} files</small></span><ChevronRight size={17}/>
        </button>)}</div> : <Empty icon={CloudUpload} title="No snapshots yet" description="Your verified backups will appear here after your first job completes."
          action={<button className="button secondary compact" onClick={ready ? () => createJob() : connect}>{ready ? 'Create a job' : 'Get started'} <ArrowRight size={15}/></button>}/>}
      </section>
      <section className="card checklist-card"><PanelTitle title="Setup checklist" description="Get your workspace ready."/>
        <div className="setup-list">
          <SetupStep number={1} title="Connect cloud storage" detail={ready ? 'Account connected' : 'Choose a destination'} done={ready} onClick={ready ? () => navigate('accounts') : connect}/>
          <SetupStep number={2} title="Create a backup job" detail={data.jobs.length ? 'Job configured' : 'Select files and folders'} done={!!data.jobs.length} onClick={data.jobs.length ? () => navigate('jobs') : () => createJob()}/>
          <SetupStep number={3} title="Verify a snapshot" detail={data.snapshots.length ? 'Snapshot available' : 'Run your first backup'} done={!!data.snapshots.length} onClick={() => navigate(data.snapshots.length ? 'recovery' : 'jobs')}/>
        </div>
      </section>
    </div>
  </>;
}
export function Accounts({ data, connect, refresh, run, confirm, notify }: PageProps) {
  return <><div className="page-actions"><button className="button primary" onClick={connect}><Plus size={17}/> Connect account</button></div>
    {data.accounts.length ? <div className="two-grid">{data.accounts.map(a => {
      const ratio = a.total && a.used != null ? Math.min(100, 100 * a.used / a.total) : null;
      return <section className="card account-card" key={a.id}><div className="card-top"><span className="metric-icon cyan"><Cloud size={21}/></span><Pill tone="green"><CheckCircle2 size={13}/> Connected</Pill></div>
        <h2>{a.label}</h2><p className="muted">{providers[a.provider]} · {a.identity}</p>
        <div className="quota"><div><span>Storage usage</span><strong>{ratio == null ? 'Unavailable' : `${bytes(a.used)} / ${bytes(a.total)}`}</strong></div>
          {ratio != null && <div className="track"><i style={{ width: `${ratio}%` }}/></div>}</div>
        <div className="inline-actions"><button className="button secondary compact" onClick={() => run(async () => { await invoke('refresh_account', { id: a.id }); await refresh(); notify('Account refreshed'); })}><RefreshCw size={15}/> Refresh</button>
          <button className="button ghost compact" onClick={() => confirm('Disconnect account?', 'Cloud backups will remain in the provider account. Remove jobs using this account first.', async () => { await invoke('disconnect_account', { id: a.id }); await refresh(); notify('Account disconnected'); })}><Unplug size={15}/> Disconnect</button></div>
      </section>;
    })}</div> : <section className="card"><Empty icon={Cloud} title="Connect your first account" description="Add Google Drive, OneDrive, Dropbox, S3-compatible storage, or WebDAV." action={<button className="button primary" onClick={connect}><Plus size={16}/> Connect account</button>}/></section>}
    <Notice>Each destination keeps its own quota and files. Available capacity is shown when the provider supplies it.</Notice>
  </>;
}
export function Jobs({ data, createJob, run, refresh, confirm, notify, progress }: PageProps) {
  return <><div className="page-actions"><button className="button primary" onClick={() => createJob()}><Plus size={17}/> Create backup job</button></div>
    {data.jobs.length ? <div className="stack">{data.jobs.map(j => <section className="card job-card" key={j.id}>
      <div className="job-main"><span className="row-icon"><Archive size={20}/></span><div><h2>{j.name}</h2><p className="muted">{j.roots.length} source{j.roots.length !== 1 && 's'} · {data.accounts.find(a => a.id === j.accountId)?.label || 'Disconnected account'}</p>
        <div className="pill-row"><Pill tone="blue"><CalendarClock size={13}/> {frequency(j.interval)}</Pill>{j.encrypted && <Pill tone="green"><LockKeyhole size={13}/> Encrypted</Pill>}</div></div></div>
      <div className="job-actions"><button className="button primary compact" disabled={!!progress[j.id]} onClick={() => run(async () => { await invoke('start_backup', { id: j.id }); notify('Backup started'); })}><Play size={15}/> Run backup</button>
        <button className="button secondary compact" onClick={() => createJob(j)}><Settings2 size={15}/> Edit</button>
        <button className="icon-button" aria-label={`Delete ${j.name}`} onClick={() => confirm('Delete backup job?', 'The job and its schedule will be removed. Existing cloud snapshots will remain.', async () => { await invoke('delete_job', { id: j.id }); await refresh(); notify('Job removed'); })}><Trash2 size={17}/></button></div>
    </section>)}</div> : <section className="card"><Empty icon={Archive} title="No backup jobs" description="Choose local sources and a connected cloud destination to create a job." action={<button className="button primary" onClick={() => createJob()}><Plus size={16}/> Create job</button>}/></section>}
  </>;
}
export function Schedules({ data, createJob }: PageProps) {
  const jobs = data.jobs.filter(j => j.interval && j.interval !== 'manual');
  return <><div className="page-actions"><button className="button primary" onClick={() => createJob()}><Plus size={17}/> Create scheduled job</button></div>
    <section className="card"><PanelTitle title="Scheduled jobs" description="Windows Task Scheduler runs jobs while your account is signed in."/>
      {jobs.length ? jobs.map(j => <div className="snapshot-row" key={j.id}><span className="row-icon"><CalendarClock size={19}/></span><span><strong>{j.name}</strong><small>{frequency(j.interval)} · Last backup {date(j.lastRun)}</small></span><button className="button secondary compact" onClick={() => createJob(j)}>Edit</button></div>) :
        <Empty icon={CalendarClock} title="No schedules configured" description="Set a frequency when creating or editing a backup job."/>}</section>
    <Notice>Scheduled backups can catch up after a missed start while Windows is available. AC-only jobs pause when power is disconnected.</Notice>
  </>;
}
export function SnapshotTable({ data, snapshot, restore = false }: PageProps & { restore?: boolean }) {
  return <section className="card"><PanelTitle title={restore ? 'Available snapshots' : 'Backup history'} description="Completed and verified cloud snapshots."/>
    {data.snapshots.length ? <div className="table-wrap"><table><thead><tr><th>Backup job</th><th>Created</th><th>Files</th><th>Size</th><th></th></tr></thead><tbody>
      {data.snapshots.map(s => <tr key={s.id}><td><strong>{s.jobName}</strong>{s.keyId && <LockKeyhole className="inline-lock" size={13}/>}</td><td>{date(s.created)}</td><td>{s.fileCount}</td><td>{bytes(s.bytes)}</td>
        <td><button className="button secondary compact" onClick={() => snapshot(s, restore)}>{restore ? <><CloudDownload size={15}/> Restore</> : <>Details <ChevronRight size={15}/></>}</button></td></tr>)}
    </tbody></table></div> : <Empty icon={restore ? CloudDownload : History} title="No snapshots available" description={restore ? 'Discover backups from a connected account or complete a backup first.' : 'Completed backup snapshots will appear here.'}/>}
  </section>;
}
export function Analyzer() {
  const [roots, setRoots] = useState<string[]>([]);
  const [result, setResult] = useState<Analysis | null>(null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState('');
  async function analyze() {
    setError('');
    try {
      const chosen = await open({ directory: true, multiple: true, title: 'Select folders to analyze' });
      if (!chosen) return;
      const paths = typeof chosen === 'string' ? [chosen] : chosen;
      setRoots(paths); setBusy(true);
      setResult(await invoke<Analysis>('analyze_storage', { roots: paths }));
    } catch (e) { setError(String(e)); } finally { setBusy(false); }
  }
  return <><div className="page-actions"><button className="button primary" disabled={busy} onClick={analyze}><FolderOpen size={17}/> {busy ? 'Analyzing…' : 'Choose folders to analyze'}</button></div>
    {error && <div className="form-error">{error}</div>}
    {!result ? <section className="card"><Empty icon={HardDrive} title="Analyze local storage" description="Select folders to measure file sizes and types. Links and junctions are skipped."/></section> : <>
      <div className="metrics-grid three"><Metric icon={Folder} label="Selected folders" value={String(roots.length)} detail="Current analysis" tone="cyan"/>
        <Metric icon={File} label="Files scanned" value={String(result.files)} detail="Measured locally" tone="violet"/>
        <Metric icon={HardDrive} label="Total size" value={bytes(result.bytes)} detail="Logical file size" tone="teal"/></div>
      <section className="card spaced"><PanelTitle title="File types" description="Size by file extension."/>
        {result.groups.slice(0, 10).map(g => <div className="bar-row" key={g.name}><span>{g.name}</span><div className="track"><i style={{ width: `${result.bytes ? g.bytes / result.bytes * 100 : 0}%` }}/></div><strong>{bytes(g.bytes)}</strong></div>)}</section>
      <section className="card spaced"><PanelTitle title="Largest files" description="Up to 200 files from the current scan."/>
        <div className="table-wrap"><table><thead><tr><th>Path</th><th>Size</th></tr></thead><tbody>{result.largest.map(f => <tr key={f.source}><td className="break">{f.source}</td><td>{bytes(f.size)}</td></tr>)}</tbody></table></div></section>
      {!!result.warnings.length && <Notice kind="warning">{result.warnings.length} paths could not be scanned. {result.warnings[0]}</Notice>}
    </>}
  </>;
}
export function Cleanup({ data, confirm, refresh, notify }: PageProps) {
  const [id, setId] = useState('');
  const [candidates, setCandidates] = useState<Candidate[]>([]);
  const [selected, setSelected] = useState<Set<string>>(new Set());
  const [error, setError] = useState('');
  const [loaded, setLoaded] = useState(false);
  const [busy, setBusy] = useState(false);
  async function load(value: string) {
    setId(value); setSelected(new Set()); setCandidates([]); setLoaded(false); setError('');
    if (!value) return;
    setBusy(true);
    try { setCandidates(await invoke<Candidate[]>('cleanup_candidates', { id: value })); setLoaded(true); }
    catch (e) { setError(String(e)); } finally { setBusy(false); }
  }
  function toggle(path: string) { setSelected(s => { const n = new Set(s); if (n.has(path)) n.delete(path); else n.add(path); return n; }); }
  return <><Notice kind="warning">Cleanup moves approved files to the Recycle Bin after rechecking the local file, cloud object, and manifest. Protected paths are excluded.</Notice>
    <section className="card spaced"><PanelTitle title="Review verified files" description="Choose a snapshot created on this computer."/>
      <label className="field"><span>Backup snapshot</span><select value={id} onChange={e => load(e.target.value)}><option value="">Select a snapshot</option>
        {data.snapshots.map(s => <option value={s.id} key={s.id}>{s.jobName} · {date(s.created)}</option>)}</select></label>
      {error && <div className="form-error">{error}</div>}
      {busy ? <p className="muted">Loading candidates…</p> : loaded && !candidates.length ? <Empty icon={ShieldCheck} title="No eligible candidates" description="Files may have changed, moved, or fall within protected paths."/> :
        loaded && <><div className="selection-list">{candidates.map(c => <label className="select-row" key={c.path}><input type="checkbox" checked={selected.has(c.path)} onChange={() => toggle(c.path)}/>
          <span><strong>{c.source}</strong><small>{c.path}</small></span><b>{bytes(c.size)}</b></label>)}</div>
          <div className="modal-actions"><button className="button primary" disabled={!selected.size} onClick={() => confirm('Recycle selected files?', `CloudVault will reverify ${selected.size} selected file(s) and move them to the Windows Recycle Bin.`, async () => {
            const count = await invoke<number>('recycle_files', { id, paths: [...selected], approved: true });
            await load(id); await refresh(); notify(`${count} file(s) moved to the Recycle Bin`);
          })}><Trash2 size={16}/> Review cleanup</button></div></>}
    </section>
  </>;
}
export function Explorer({ data, confirm, notify }: PageProps) {
  const [account, setAccount] = useState('');
  const [crumbs, setCrumbs] = useState<{ id: string; name: string }[]>([{ id: 'root', name: 'Provider root' }]);
  const [items, setItems] = useState<RemoteItem[]>([]);
  const [search, setSearch] = useState('');
  const [sort, setSort] = useState('name');
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState('');
  const parent = crumbs[crumbs.length - 1].id;
  useEffect(() => {
    let valid = true;
    if (!account) { setItems([]); return; }
    setBusy(true); setError('');
    invoke<RemoteItem[]>('remote_list', { id: account, parent }).then(r => { if (valid) setItems(r); })
      .catch(e => { if (valid) setError(String(e)); }).finally(() => { if (valid) setBusy(false); });
    return () => { valid = false; };
  }, [account, parent]);
  async function download(item: RemoteItem) {
    try {
      const path = await save({ title: 'Download cloud file', defaultPath: item.name });
      if (!path) return;
      confirm('Download cloud file?', 'This downloads the provider file to the selected location. Its contents have no CloudVault verification unless restored from a snapshot.', async () => {
        await invoke('download_remote', { id: account, itemId: item.id, path, approved: true }); notify('Download complete');
      });
    } catch (e) { notify(String(e)); }
  }
  const filtered = items.filter(i => i.name.toLowerCase().includes(search.toLowerCase())).sort((a, b) =>
    Number(b.folder) - Number(a.folder) || (sort === 'size' ? (b.size || 0) - (a.size || 0) : a.name.localeCompare(b.name)));
  return <section className="card"><PanelTitle title="Cloud browser" description="Browse files available to the selected provider account."/>
    <div className="toolbar"><label className="field"><span>Account</span><select value={account} onChange={e => { setAccount(e.target.value); setCrumbs([{ id: 'root', name: 'Provider root' }]); }}>
      <option value="">Select account</option>{data.accounts.map(a => <option key={a.id} value={a.id}>{a.label}</option>)}</select></label>
      <label className="field search-field"><span>Search this folder</span><div><Search size={16}/><input value={search} onChange={e => setSearch(e.target.value)} placeholder="Search files"/></div></label>
      <label className="field"><span>Sort</span><select value={sort} onChange={e => setSort(e.target.value)}><option value="name">Name</option><option value="size">Size</option></select></label></div>
    {account && <div className="breadcrumbs">{crumbs.map((c, i) => <React.Fragment key={i}>{i > 0 && <ChevronRight size={14}/>}<button onClick={() => setCrumbs(crumbs.slice(0, i + 1))}>{c.name}</button></React.Fragment>)}</div>}
    {error && <div className="form-error">{error}</div>}
    {!account ? <Empty icon={Cloud} title="Select a cloud account" description="Browse metadata without downloading file contents."/> :
      busy ? <p className="muted">Loading cloud items…</p> : filtered.length ? <div className="table-wrap"><table><thead><tr><th>Name</th><th>Type</th><th>Size</th><th></th></tr></thead><tbody>
        {filtered.map(i => <tr key={i.id}><td><button className="file-link" onClick={() => i.folder ? setCrumbs([...crumbs, { id: i.id, name: i.name }]) : download(i)}>
          {i.folder ? <Folder size={17}/> : <FileText size={17}/>} {i.name}</button></td><td>{i.folder ? 'Folder' : 'File'}</td><td>{i.size == null ? '—' : bytes(i.size)}</td>
          <td>{!i.folder && <button className="icon-button" aria-label={`Download ${i.name}`} onClick={() => download(i)}><ArrowDownToLine size={17}/></button>}</td></tr>)}
      </tbody></table></div> : <Empty icon={Folder} title="No items to display" description="This folder is empty or no items match the search."/>}
  </section>;
}
export function Queue({ data, progress, run, notify }: PageProps) {
  const [paused, setPaused] = useState<Set<string>>(new Set());
  async function control(id: string, action: string) {
    await invoke('control_backup', { id, action });
    setPaused(s => {const n = new Set(s); if (action === 'pause') n.add(id); else n.delete(id); return n;});
    if (action === 'cancel') notify('Cancellation requested');
  }
  return <section className="card"><PanelTitle title="Active transfers" description="Progress is reported by the local backup worker."/>
    {Object.values(progress).length ? Object.values(progress).map(p => <div className="queue-row" key={p.jobId}>
      <div className="card-top"><div><strong>{data.jobs.find(j => j.id === p.jobId)?.name || 'Backup job'}</strong><p className="muted break">{p.current || p.phase}</p></div><Pill tone="blue">{paused.has(p.jobId) ? 'Paused' : p.phase}</Pill></div>
      <div className="track"><i style={{ width: `${p.total ? Math.min(100, p.completed / p.total * 100) : 0}%` }}/></div>
      <div className="queue-meta"><span>{p.completed} / {p.total} files · {bytes(p.bytes)}</span><div className="inline-actions">
        <button className="button secondary compact" onClick={() => run(() => control(p.jobId, paused.has(p.jobId) ? 'resume' : 'pause'))}>{paused.has(p.jobId) ? <Play size={14}/> : <Pause size={14}/>} {paused.has(p.jobId) ? 'Resume' : 'Pause'}</button>
        <button className="button ghost compact" onClick={() => run(() => control(p.jobId, 'cancel'))}><X size={14}/> Cancel</button></div></div>
    </div>) : <Empty icon={Activity} title="Transfer queue is clear" description="Start a backup job to see its current transfer progress."/>}
  </section>;
}
export function Recovery({ data, refresh, run, notify, importKey, ...rest }: PageProps) {
  const [account, setAccount] = useState(data.accounts[0]?.id || '');
  const [busy, setBusy] = useState(false);
  return <><section className="card"><PanelTitle title="Find cloud backups" description="Discover manifests in a connected account after reinstalling CloudVault."/>
    <div className="toolbar"><label className="field"><span>Cloud account</span><select value={account} onChange={e => setAccount(e.target.value)}><option value="">Select account</option>
      {data.accounts.map(a => <option value={a.id} key={a.id}>{a.label}</option>)}</select></label>
      <button className="button primary" disabled={!account || busy} onClick={() => run(async () => { setBusy(true); try {
        const found = await invoke<Snapshot[]>('discover_backups', { accountId: account }); await refresh(); notify(`Found ${found.length} snapshot(s)`);
      } finally {setBusy(false);} })}><RefreshCw size={16}/> {busy ? 'Discovering…' : 'Discover backups'}</button>
      <button className="button secondary" onClick={importKey}><KeyRound size={16}/> Import recovery key</button></div>
    <Notice>For encrypted backups, import the matching recovery key before discovering snapshots.</Notice>
  </section><div className="spaced"><SnapshotTable {...rest} data={data} refresh={refresh} run={run} notify={notify} importKey={importKey} restore/></div></>;
}
export function Analytics({ data, run, notify }: PageProps) {
  const snapshots = [...data.snapshots].reverse().slice(-12);
  const max = Math.max(1, ...snapshots.map(s => s.bytes));
  async function exportFile(format: 'csv' | 'json') {
    const path = await save({ title: 'Export snapshot report', defaultPath: `CloudVault-report.${format}` });
    if (path) {await invoke('export_report', { path, format }); notify('Report exported');}
  }
  return <><div className="page-actions"><button className="button secondary" onClick={() => run(() => exportFile('csv'))}><ArrowDownToLine size={16}/> Export CSV</button>
    <button className="button secondary" onClick={() => run(() => exportFile('json'))}><ArrowDownToLine size={16}/> Export JSON</button></div>
    <div className="metrics-grid three"><Metric icon={Archive} label="Snapshots" value={String(data.snapshots.length)} detail="Completed backups" tone="violet"/>
      <Metric icon={FileCheck2} label="Verified files" value={String(data.snapshots.reduce((n, s) => n + s.fileCount, 0))} detail="Across snapshots" tone="cyan"/>
      <Metric icon={BarChart3} label="Snapshot data" value={bytes(data.snapshots.reduce((n, s) => n + s.bytes, 0))} detail="Logical size across snapshots" tone="teal"/></div>
    <section className="card spaced"><PanelTitle title="Snapshot sizes" description="Logical size of the most recent 12 snapshots."/>
      {snapshots.length ? <div className="chart">{snapshots.map(s => <div className="chart-column" key={s.id} title={`${s.jobName} · ${bytes(s.bytes)}`}>
        <div className="chart-bar" style={{ height: `${Math.max(2, s.bytes / max * 100)}%` }}/><small>{new Date(s.created).toLocaleDateString(undefined, { month: 'short', day: 'numeric' })}</small></div>)}</div> :
        <Empty icon={BarChart3} title="No backup measurements yet" description="Complete a backup to populate this chart."/>}</section>
    <section className="card spaced"><PanelTitle title="Local drives" description="Current fixed-drive capacity reported by Windows."/>
      {data.disks.map(d => <div className="quota" key={d.name}><div><strong>{d.name}</strong><span>{bytes(d.available)} free of {bytes(d.total)}</span></div>
        <div className="track"><i style={{ width: `${d.total ? (1 - d.available / d.total) * 100 : 0}%` }}/></div></div>)}</section>
  </>;
}
export function Settings({ data, exportKey, importKey, run, notify, guide }: PageProps) {
  const keys = [...new Set([...data.jobs.map(j => j.keyId), ...data.snapshots.map(s => s.keyId)].filter((k): k is string => !!k))];
  async function config() {
    const path = await save({ title: 'Export job configuration', defaultPath: 'CloudVault-jobs.json' });
    if (path) {await invoke('export_config', { path }); notify('Job configuration exported');}
  }
  return <><section className="card"><PanelTitle title="Security and recovery" description="Manage encrypted backup recovery material."/>
    <Notice kind="warning">Recovery keys and passwords are required to restore encrypted backups on another computer. Store them securely.</Notice>
    <div className="settings-actions"><button className="button secondary" onClick={importKey}><KeyRound size={16}/> Import recovery key</button></div>
    {keys.map(k => <div className="snapshot-row" key={k}><span className="row-icon"><LockKeyhole size={18}/></span>
      <span><strong>{data.jobs.find(j => j.keyId === k)?.name || data.snapshots.find(s => s.keyId === k)?.jobName || 'Backup key'}</strong><small>Encrypted backup key · {k.slice(0, 8)}</small></span>
      <button className="button secondary compact" onClick={() => exportKey(k)}>Export key</button></div>)}
    {!keys.length && <p className="muted">No encrypted backup keys are available.</p>}
  </section><section className="card spaced"><PanelTitle title="Workspace tools" description="Export configuration and review the backup safety model."/>
    <div className="settings-actions"><button className="button secondary" onClick={() => run(config)}><Database size={16}/> Export job configuration</button>
      <button className="button secondary" onClick={guide}><Shield size={16}/> Backup safety guide</button></div>
  </section><section className="card spaced"><PanelTitle title="CloudVault 1.0.0" description="Chandan Labs · Windows desktop application"/>
    <p className="muted">Credentials and local database keys are stored in Windows Credential Manager. No telemetry is sent by CloudVault.</p></section>
  </>;
}
