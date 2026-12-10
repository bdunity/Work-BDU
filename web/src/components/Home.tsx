import { useState } from 'react'
import { Link } from 'react-router-dom'
import { useQueryClient } from '@tanstack/react-query'
import { api } from '../api/client'
import { useMe, useNotifications, useWorkspaces } from '../api/hooks'

type ImportResult = { summary: string; warnings: string[] }

export function Home() {
  const me = useMe()
  const ws = useWorkspaces()
  const notes = useNotifications()
  const all = (ws.data ?? []).flatMap((w) => w.boards)
  const totalItems = all.reduce((s, b) => s + b.item_count, 0)
  const unread = (notes.data ?? []).filter((n) => !n.read).length
  const top = [...all].sort((a, b) => b.item_count - a.item_count).slice(0, 7)
  const max = Math.max(1, ...top.map((b) => b.item_count))

  return (
    <div className="page">
      <header className="page-head">
        <div>
          <h1>Hola, {me.data?.name.split(' ')[0] ?? ''}</h1>
          <p className="muted">Este es el resumen de tus espacios de trabajo.</p>
        </div>
      </header>

      <section className="kpis">
        <div className="kpi">
          <div className="kpi-top"><span>Tableros</span><span className="kpi-icon">▦</span></div>
          <div className="kpi-num">{all.length}</div>
          <div className="kpi-sub muted">en {(ws.data ?? []).length} espacio{(ws.data ?? []).length === 1 ? '' : 's'} de trabajo</div>
        </div>
        <div className="kpi">
          <div className="kpi-top"><span>Elementos</span><span className="kpi-icon">≡</span></div>
          <div className="kpi-num">{totalItems.toLocaleString('es-MX')}</div>
          <div className="kpi-sub muted">en todos tus tableros</div>
        </div>
        <div className="kpi">
          <div className="kpi-top"><span>Avisos sin leer</span><span className="kpi-icon">●</span></div>
          <div className="kpi-num">{unread}</div>
          <div className="kpi-sub muted">{unread === 0 ? 'Estás al día' : 'Revisa la campana arriba'}</div>
        </div>
        <div className="kpi wide">
          <div className="kpi-top"><span>Tableros con más elementos</span></div>
          <div className="bars">
            {top.map((b, i) => (
              <Link key={b.id} to={`/b/${b.id}`} className="bar-col" title={`${b.name}: ${b.item_count}`}>
                <span className={`bar ${i === 0 ? 'hi' : ''}`} style={{ height: `${Math.max(8, (b.item_count / max) * 100)}%` }} />
                <small>{b.name.length > 10 ? b.name.slice(0, 9) + '…' : b.name}</small>
              </Link>
            ))}
            {top.length === 0 && <p className="muted">Sin datos todavía.</p>}
          </div>
        </div>
      </section>

      {(ws.data ?? []).map((w) => (
        <section key={w.id} className="block">
          <div className="block-head">
            <h2>{w.name}</h2>
            <span className="count-pill">{w.boards.length}</span>
          </div>
          <div className="board-cards">
            {w.boards.map((b) => (
              <Link key={b.id} to={`/b/${b.id}`} className="board-card">
                <span className="board-card-icon">{b.name.slice(0, 1).toUpperCase()}</span>
                <strong>{b.name}</strong>
                <span className="muted">{b.item_count} elementos</span>
                <span className="arrow">↗</span>
              </Link>
            ))}
          </div>
        </section>
      ))}

      <MondayImport />
    </div>
  )
}

/** Sólo para administradores: trae (o actualiza) un espacio de trabajo desde monday. Sólo lee de monday. */
function MondayImport() {
  const qc = useQueryClient()
  const [wsId, setWsId] = useState('310506')
  const [state, setState] = useState<'idle' | 'running' | 'done' | 'error'>('idle')
  const [msg, setMsg] = useState('')
  const run = async () => {
    setState('running')
    setMsg('Importando, puede tardar un par de minutos…')
    try {
      const r = await api<ImportResult>('/admin/import', { method: 'POST', json: { workspace_id: wsId.trim() } })
      setState('done')
      setMsg(['Listo. ' + r.summary, ...r.warnings].join('\n'))
      await qc.invalidateQueries()
    } catch (e) {
      setState('error')
      setMsg(e instanceof Error ? e.message : String(e))
    }
  }
  return (
    <details className="import-box">
      <summary>Importar desde monday (administradores)</summary>
      <p className="muted">Id del espacio de trabajo en monday. Se puede repetir: actualiza sin duplicar.</p>
      <div className="import-row">
        <input className="input" value={wsId} onChange={(e) => setWsId(e.target.value)} disabled={state === 'running'} />
        <button className="btn primary" onClick={() => void run()} disabled={state === 'running' || !wsId.trim()}>Importar</button>
      </div>
      {msg && <pre className={state === 'error' ? 'error' : 'muted'}>{msg}</pre>}
    </details>
  )
}
