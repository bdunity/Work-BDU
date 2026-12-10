import { useState } from 'react'
import { Link } from 'react-router-dom'
import { useQueryClient } from '@tanstack/react-query'
import { api } from '../api/client'

type ImportResult = { summary: string; warnings: string[] }
import { useMe, useWorkspaces } from '../api/hooks'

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
      <input value={wsId} onChange={(e) => setWsId(e.target.value)} disabled={state === 'running'} />
      <button onClick={() => void run()} disabled={state === 'running' || !wsId.trim()}>Importar</button>
      {msg && <pre className={state === 'error' ? 'error' : 'muted'}>{msg}</pre>}
    </details>
  )
}

export function Home() {
  const me = useMe()
  const ws = useWorkspaces()
  return (
    <div className="home">
      <h1>Hola, {me.data?.name.split(' ')[0]}</h1>
      <p className="muted">Elige un tablero para empezar.</p>
      {(ws.data ?? []).map((w) => (
        <section key={w.id}>
          <h2>{w.name}</h2>
          <div className="board-cards">
            {w.boards.map((b) => (
              <Link key={b.id} to={`/b/${b.id}`} className="board-card">
                <strong>{b.name}</strong>
                <span className="muted">{b.item_count} elementos</span>
              </Link>
            ))}
          </div>
        </section>
      ))}
      <MondayImport />
    </div>
  )
}
