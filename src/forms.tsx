import React, { useState } from 'react';
import { invoke } from '@tauri-apps/api/core';
import { open, save } from '@tauri-apps/plugin-dialog';
import { Cloud, FolderPlus, FilePlus2, X, ArrowRight, ArrowLeft, ShieldCheck, KeyRound, LoaderCircle } from 'lucide-react';
import { Modal, Notice, Pill } from './ui';
import { type Account, type Job, providers, frequency } from './types';

export function AccountForm({ onClose, onSaved }: { onClose: () => void; onSaved: () => void }) {
  const [provider, setProvider] = useState('google');
  const [fields, setFields] = useState<Record<string, string>>({ region: 'us-east-1' });
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState('');
  const field = (key: string, value: string) => setFields(f => ({ ...f, [key]: value }));
  const input = (key: string, label: string, placeholder: string, type = 'text', required = true) => <label className="field" key={key}><span>{label}</span>
    <input type={type} value={fields[key] || ''} placeholder={placeholder} required={required} autoComplete="off" onChange={e => field(key, e.target.value)}/></label>;
  const oauth = ['google', 'onedrive', 'dropbox'].includes(provider);
  async function submit(e: React.FormEvent) {
    e.preventDefault(); setBusy(true); setError('');
    try { await invoke<Account>('connect_account', { input: { provider, label: fields.label || '', ...fields } }); onSaved(); onClose(); }
    catch (err) { setError(String(err)); } finally { setBusy(false); }
  }
  return <Modal title="Connect a cloud account" subtitle="Choose a provider and authorize access securely." onClose={() => !busy && onClose()}>
    <form onSubmit={submit}>
      <label className="field"><span>Cloud provider</span><select value={provider} onChange={e => { setProvider(e.target.value); setFields({ region: 'us-east-1' }); setError(''); }}>
        {Object.entries(providers).map(([id, name]) => <option key={id} value={id}>{name}</option>)}
      </select></label>
      {input('label', 'Account label', 'Optional display name', 'text', false)}
      {oauth ? <>
        <Notice>Register a desktop OAuth application with this provider. CloudVault opens your browser for consent and stores tokens in Windows Credential Manager.</Notice>
        {input('clientId', 'OAuth client ID', 'Desktop application client ID')}
        {provider === 'google' && input('clientSecret', 'OAuth client secret', 'Desktop client secret, if required', 'password', false)}
      </> : <>
        {input('endpoint', 'HTTPS endpoint', provider === 's3' ? 'https://s3.example.com' : 'https://storage.example.com/dav')}
        {provider === 's3' && <div className="field-grid">{input('bucket', 'Bucket', 'Bucket name')}{input('region', 'Region', 'us-east-1')}</div>}
        {input('username', provider === 's3' ? 'Access key ID' : 'Username', 'Enter identifier')}
        {input('password', provider === 's3' ? 'Secret access key' : 'Password', 'Enter credential', 'password')}
      </>}
      {error && <div className="form-error" role="alert">{error}</div>}
      <div className="modal-actions"><button type="button" className="button secondary" disabled={busy} onClick={onClose}>Cancel</button>
        <button className="button primary" disabled={busy}>{busy ? <LoaderCircle className="spin" size={17}/> : <Cloud size={17}/>} {busy ? 'Connecting…' : oauth ? 'Authorize in browser' : 'Connect account'}</button></div>
    </form>
  </Modal>;
}

export function JobForm({ accounts, job, onClose, onSaved, onConnect }: { accounts: Account[]; job?: Job; onClose: () => void; onSaved: () => void; onConnect: () => void }) {
  const [step, setStep] = useState(0);
  const [name, setName] = useState(job?.name || '');
  const [accountId, setAccountId] = useState(job?.accountId || accounts[0]?.id || '');
  const [roots, setRoots] = useState<string[]>(job?.roots || []);
  const [interval, setInterval] = useState(job?.interval || 'manual');
  const [minutes, setMinutes] = useState(job?.interval?.startsWith('minutes:') ? job.interval.slice(8) : '60');
  const [encrypted, setEncrypted] = useState(job?.encrypted || false);
  const [acOnly, setAcOnly] = useState(job?.acOnly || false);
  const [error, setError] = useState('');
  const [busy, setBusy] = useState(false);
  async function pick(directory: boolean) {
    try {
      const result = await open({ directory, multiple: true, title: directory ? 'Select backup folders' : 'Select backup files' });
      const paths = typeof result === 'string' ? [result] : result || [];
      setRoots(r => [...new Set([...r, ...paths])]);
    } catch (e) { setError(String(e)); }
  }
  function next(e: React.FormEvent) {
    e.preventDefault(); setError('');
    if (step === 0 && (!name.trim() || !accountId || !roots.length)) { setError('Enter a name, select an account, and add a source.'); return; }
    if (step === 1 && interval === 'custom' && (+minutes < 15 || +minutes > 10080)) { setError('Choose 15 to 10,080 minutes.'); return; }
    setStep(s => s + 1);
  }
  async function submit() {
    setBusy(true); setError('');
    try {
      await invoke<Job>('save_job', { input: { id: job?.id || null, name, accountId, roots, encrypted, acOnly, interval: interval === 'custom' ? `minutes:${minutes}` : interval } });
      onSaved(); onClose();
    } catch (e) { setError(String(e)); } finally { setBusy(false); }
  }
  return <Modal title={job ? 'Edit backup job' : 'Create backup job'} subtitle="Set up a backup destination and source files." onClose={() => !busy && onClose()} wide>
    <div className="wizard-steps">{['Sources', 'Schedule & security', 'Review'].map((s, i) => <span key={s} className={i <= step ? 'current' : ''}><b>{i + 1}</b>{s}</span>)}</div>
    {step === 0 && <form onSubmit={next}>
      <label className="field"><span>Job name</span><input required value={name} placeholder="e.g. Documents backup" onChange={e => setName(e.target.value)}/></label>
      <label className="field"><span>Cloud destination</span><select value={accountId} onChange={e => setAccountId(e.target.value)} required>
        <option value="">Select a connected account</option>{accounts.map(a => <option value={a.id} key={a.id}>{a.label} · {providers[a.provider]}</option>)}</select></label>
      {!accounts.length && <button type="button" className="button secondary" onClick={onConnect}><Cloud size={16}/> Connect an account</button>}
      <div className="field"><span>Source files and folders</span><div className="inline-actions">
        <button type="button" className="button secondary" onClick={() => pick(true)}><FolderPlus size={16}/> Add folders</button>
        <button type="button" className="button secondary" onClick={() => pick(false)}><FilePlus2 size={16}/> Add files</button></div>
        {roots.map(r => <div className="path-row" key={r}><span>{r}</span><button type="button" className="icon-button" aria-label={`Remove ${r}`} onClick={() => setRoots(roots.filter(x => x !== r))}><X size={15}/></button></div>)}
      </div>
      {error && <div className="form-error">{error}</div>}
      <div className="modal-actions"><button type="button" className="button secondary" onClick={onClose}>Cancel</button><button className="button primary">Continue <ArrowRight size={16}/></button></div>
    </form>}
    {step === 1 && <form onSubmit={next}>
      <label className="field"><span>Backup frequency</span><select value={interval} onChange={e => setInterval(e.target.value)}>
        {['manual', 'hourly', 'daily', 'weekly', 'monthly', 'custom'].map(v => <option key={v} value={v}>{v === 'custom' ? 'Custom interval' : frequency(v)}</option>)}
      </select></label>
      {interval === 'custom' && <label className="field"><span>Interval in minutes</span><input type="number" min="15" max="10080" required value={minutes} onChange={e => setMinutes(e.target.value)}/></label>}
      <label className="check-line"><input type="checkbox" checked={acOnly} onChange={e => setAcOnly(e.target.checked)}/><span>Run scheduled backups only on AC power</span></label>
      <label className="check-line"><input type="checkbox" checked={encrypted} onChange={e => setEncrypted(e.target.checked)}/><span>Encrypt this job before upload</span></label>
      {encrypted && <Notice kind="warning">Export and verify the recovery key in Security & Settings after saving. Losing the key can make backups inaccessible.</Notice>}
      {interval !== 'manual' && <Notice>Scheduled jobs run through Windows Task Scheduler while your Windows account is signed in.</Notice>}
      {error && <div className="form-error">{error}</div>}
      <div className="modal-actions"><button type="button" className="button secondary" onClick={() => setStep(0)}><ArrowLeft size={16}/> Back</button><button className="button primary">Review <ArrowRight size={16}/></button></div>
    </form>}
    {step === 2 && <div>
      <div className="review-list"><div><span>Job</span><strong>{name}</strong></div><div><span>Destination</span><strong>{accounts.find(a => a.id === accountId)?.label}</strong></div>
        <div><span>Sources</span><strong>{roots.length} selected</strong></div><div><span>Schedule</span><strong>{frequency(interval === 'custom' ? `minutes:${minutes}` : interval)}</strong></div>
        <div><span>Encryption</span><Pill tone={encrypted ? 'green' : 'neutral'}>{encrypted ? <><KeyRound size={13}/> Enabled</> : 'Disabled'}</Pill></div></div>
      <Notice>Each backup is verified by reading its cloud copy back and comparing SHA-256. Local files remain in place.</Notice>
      {error && <div className="form-error">{error}</div>}
      <div className="modal-actions"><button className="button secondary" onClick={() => setStep(1)}><ArrowLeft size={16}/> Back</button>
        <button className="button primary" disabled={busy} onClick={submit}><ShieldCheck size={16}/> {busy ? 'Saving…' : 'Save backup job'}</button></div>
    </div>}
  </Modal>;
}

export function RecoveryKeyForm({ keyId, onClose, onDone }: { keyId?: string; onClose: () => void; onDone: () => void }) {
  const [password, setPassword] = useState('');
  const [repeat, setRepeat] = useState('');
  const [error, setError] = useState('');
  const [busy, setBusy] = useState(false);
  async function submit(e: React.FormEvent) {
    e.preventDefault(); setError('');
    if (password.length < 12 || (keyId && password !== repeat)) { setError('Use at least 12 characters and confirm the password.'); return; }
    try {
      const path = keyId ? await save({ title: 'Export encrypted recovery key', defaultPath: 'CloudVault-recovery.cvkey' }) :
        await open({ title: 'Import recovery key', multiple: false, filters: [{ name: 'CloudVault key', extensions: ['cvkey'] }] });
      if (!path || typeof path !== 'string') return;
      setBusy(true);
      if (keyId) await invoke('export_recovery', { keyId, password, path });
      else await invoke('import_recovery', { path, password });
      onDone(); onClose();
    } catch (e) { setError(String(e)); } finally { setBusy(false); }
  }
  return <Modal title={keyId ? 'Export recovery key' : 'Import recovery key'} subtitle="Recovery keys are protected with your password." onClose={onClose}>
    <form onSubmit={submit}><Notice kind="warning">Keep the recovery file and password in separate safe places. They are needed to restore encrypted backups on another computer.</Notice>
      <label className="field"><span>Recovery password</span><input type="password" autoComplete="new-password" minLength={12} required value={password} onChange={e => setPassword(e.target.value)}/></label>
      {keyId && <label className="field"><span>Confirm password</span><input type="password" autoComplete="new-password" required value={repeat} onChange={e => setRepeat(e.target.value)}/></label>}
      {error && <div className="form-error">{error}</div>}
      <div className="modal-actions"><button type="button" className="button secondary" onClick={onClose}>Cancel</button><button disabled={busy} className="button primary"><KeyRound size={16}/> {busy ? 'Working…' : keyId ? 'Choose export location' : 'Choose recovery file'}</button></div>
    </form>
  </Modal>;
}
