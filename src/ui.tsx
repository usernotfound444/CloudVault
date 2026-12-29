import React from 'react';
import { Cloud, ShieldCheck, X, ArrowUpRight, Check, CircleHelp, type LucideIcon } from 'lucide-react';

export function BrandMark({ small = false }: { small?: boolean }) {
  return <svg className={small ? 'brand-mark small' : 'brand-mark'} viewBox="0 0 48 48" aria-hidden="true">
    <defs><linearGradient id="brand-gradient" x1="0" y1="0" x2="1" y2="1"><stop stopColor="#75e8f7"/><stop offset="1" stopColor="#4388ff"/></linearGradient></defs>
    <path d="M24 3 42 10v13c0 10-7 17-18 22C13 40 6 33 6 23V10L24 3Z" fill="#173d63" stroke="url(#brand-gradient)" strokeWidth="2.4" strokeLinejoin="round"/>
    <path d="M15 27a5 5 0 0 1 1-10 8 8 0 0 1 15 1 5 5 0 1 1 1 10H15Z" fill="#d9f8ff"/>
    <path d="m20 31 3 3 6-7" fill="none" stroke="#67e5f5" strokeWidth="2.5" strokeLinecap="round" strokeLinejoin="round"/>
  </svg>;
}
export function HeroArt() {
  return <svg className="hero-art" viewBox="0 0 460 240" fill="none" aria-hidden="true">
    <defs>
      <linearGradient id="art-edge" x1="140" y1="15" x2="315" y2="230" gradientUnits="userSpaceOnUse"><stop stopColor="#a5f5ff"/><stop offset=".48" stopColor="#52c9f5"/><stop offset="1" stopColor="#467cff"/></linearGradient>
      <linearGradient id="art-fill" x1="185" y1="40" x2="300" y2="205" gradientUnits="userSpaceOnUse"><stop stopColor="#22699a"/><stop offset="1" stopColor="#102c55"/></linearGradient>
      <radialGradient id="art-glow"><stop stopColor="#39a4e4" stopOpacity=".32"/><stop offset="1" stopColor="#39a4e4" stopOpacity="0"/></radialGradient>
    </defs>
    <ellipse cx="245" cy="124" rx="200" ry="118" fill="url(#art-glow)"/>
    <g stroke="#64c8fa" strokeOpacity=".18" strokeWidth="1">
      <ellipse cx="245" cy="127" rx="183" ry="62" transform="rotate(-15 245 127)"/>
      <ellipse cx="245" cy="127" rx="158" ry="51" transform="rotate(16 245 127)"/>
      <path d="m56 178 185 53 183-57M77 189l165 46 162-51M108 199l133 37 132-40"/>
      <path d="M95 55v20m-10-10h20M385 74v15m-7-8h14M115 143v10m-5-5h10"/>
    </g>
    <g opacity=".8" fill="#66dcff"><circle cx="88" cy="122" r="2.5"/><circle cx="364" cy="48" r="2.5"/><circle cx="383" cy="160" r="2"/><circle cx="149" cy="41" r="1.8"/></g>
    <path d="m159 173 87 28 87-28-87-28-87 28Z" fill="#143c63" stroke="#42b5ec" strokeOpacity=".5"/>
    <path d="m170 179 76 24 76-24" stroke="#56bbf2" strokeOpacity=".5"/>
    <path d="m176 61 70-28 70 28v57c0 43-27 70-70 88-43-18-70-45-70-88V61Z" fill="#0e284a" stroke="#387eb3" strokeWidth="2"/>
    <path d="m169 53 71-28 71 28v57c0 43-28 71-71 89-43-18-71-46-71-89V53Z" fill="url(#art-fill)" stroke="url(#art-edge)" strokeWidth="3" strokeLinejoin="round"/>
    <path d="m183 63 57-22 57 22v45c0 35-22 59-57 75-35-16-57-40-57-75V63Z" stroke="#86e8ff" strokeOpacity=".4"/>
    <path d="M207 120a17 17 0 0 1 2-34 25 25 0 0 1 47 4 15 15 0 1 1 8 30h-57Z" fill="#e1f9ff"/>
    <path d="m228 135 9 9 18-20" stroke="#77e8ff" strokeWidth="5" strokeLinecap="round" strokeLinejoin="round"/>
  </svg>;
}
export function Modal({ title, subtitle, onClose, children, wide = false }: { title: string; subtitle?: string; onClose: () => void; children: React.ReactNode; wide?: boolean }) {
  React.useEffect(() => {
    const handler = (e: KeyboardEvent) => { if (e.key === 'Escape') onClose(); };
    window.addEventListener('keydown', handler); return () => window.removeEventListener('keydown', handler);
  }, [onClose]);
  return <div className="overlay" onMouseDown={onClose}><section role="dialog" aria-modal="true" aria-label={title} className={`modal ${wide ? 'wide' : ''}`} onMouseDown={e => e.stopPropagation()}>
    <div className="modal-head"><div><h2>{title}</h2>{subtitle && <p>{subtitle}</p>}</div><button className="icon-button" aria-label="Close dialog" onClick={onClose}><X size={19}/></button></div>
    {children}
  </section></div>;
}
export function Empty({ icon: Icon = Cloud, title, description, action }: { icon?: LucideIcon; title: string; description: string; action?: React.ReactNode }) {
  return <div className="empty"><span className="empty-icon"><Icon size={24} strokeWidth={1.6}/></span><h3>{title}</h3><p>{description}</p>{action}</div>;
}
export function PanelTitle({ title, description, action }: { title: string; description?: string; action?: React.ReactNode }) {
  return <div className="panel-title"><div><h2>{title}</h2>{description && <p>{description}</p>}</div>{action}</div>;
}
export function Pill({ children, tone = 'neutral' }: { children: React.ReactNode; tone?: 'neutral' | 'green' | 'blue' | 'amber' }) {
  return <span className={`pill ${tone}`}>{children}</span>;
}
export function Notice({ children, kind = 'info' }: { children: React.ReactNode; kind?: 'info' | 'warning' }) {
  return <div className={`notice ${kind}`}><CircleHelp size={17}/><span>{children}</span></div>;
}
export function Metric({ icon: Icon, label, value, detail, tone }: { icon: LucideIcon; label: string; value: string; detail: string; tone: string }) {
  return <div className="metric card"><div className={`metric-icon ${tone}`}><Icon size={20} strokeWidth={1.8}/></div>
    <div className="metric-label">{label}</div><div className="metric-value">{value}</div><div className="metric-detail">{detail}</div></div>;
}
export function SetupStep({ number, title, detail, done, onClick }: { number: number; title: string; detail: string; done: boolean; onClick: () => void }) {
  return <button className="setup-step" onClick={onClick}><span className={`step-number ${done ? 'done' : ''}`}>{done ? <Check size={15}/> : number}</span>
    <span className="step-copy"><strong>{title}</strong><small>{detail}</small></span><ArrowUpRight className="step-arrow" size={16}/></button>;
}
export function ShieldNote() { return <span className="shield-note"><ShieldCheck size={15}/> Backup-first safety</span>; }
