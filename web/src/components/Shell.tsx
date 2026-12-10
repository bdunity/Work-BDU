import { useState } from 'react'
import { NavLink, Outlet, useNavigate } from 'react-router-dom'
import { setDevUser } from '../api/client'
import { authMode, signOut } from '../auth'
import { useMe, useNotifications, useWorkspaces } from '../api/hooks'
import { api } from '../api/client'
import { useQueryClient } from '@tanstack/react-query'
import { Avatar } from './Cell'

export function Shell() {
  const ws = useWorkspaces()
  const me = useMe()
  const [filter, setFilter] = useState('')
  const [open, setOpen] = useState<Record<string, boolean>>({})
  const qc = useQueryClient()

  return (
    <div className="shell">
      <nav className="sidebar">
        <div className="brand">
          <span className="logo">BDU</span>
          <span>Work</span>
        </div>
        <input className="side-search" placeholder="Buscar tablero…" value={filter} onChange={(e) => setFilter(e.target.value)} />
        <div className="side-scroll">
          {(ws.data ?? []).map((w) => {
            const match = (n: string) => n.toLowerCase().includes(filter.toLowerCase())
            const loose = w.boards.filter((b) => !b.folder_id && match(b.name))
            return (
              <div key={w.id} className="ws">
                <div className="ws-name">{w.name}</div>
                {w.folders.map((f) => {
                  const boards = w.boards.filter((b) => b.folder_id === f.id && match(b.name))
                  if (boards.length === 0) return null
                  const isOpen = open[f.id] ?? true
                  return (
                    <div key={f.id} className="folder">
                      <button className="folder-name" onClick={() => setOpen({ ...open, [f.id]: !isOpen })}>
                        {isOpen ? '▾' : '▸'} {f.name}
                      </button>
                      {isOpen && boards.map((b) => (
                        <NavLink key={b.id} to={`/b/${b.id}`} className="board-link">
                          <span>{b.name}</span>
                          <small>{b.item_count}</small>
                        </NavLink>
                      ))}
                    </div>
                  )
                })}
                {loose.map((b) => (
                  <NavLink key={b.id} to={`/b/${b.id}`} className="board-link">
                    <span>{b.name}</span>
                    <small>{b.item_count}</small>
                  </NavLink>
                ))}
              </div>
            )
          })}
        </div>
        <div className="me">
          <Avatar user={me.data} size={28} />
          <div>
            <div>{me.data?.name}</div>
            <small>{me.data?.kind === 'guest' ? 'Invitado' : 'Equipo BDU'}</small>
          </div>
          <button
            className="icon-btn"
            title="Cerrar sesión"
            onClick={() => {
              qc.clear()
              if (authMode() === 'cognito') signOut()
              else { setDevUser(null); location.reload() }
            }}
          >
            ⎋
          </button>
        </div>
      </nav>
      <main className="main">
        <TopBar />
        <Outlet />
      </main>
    </div>
  )
}

function TopBar() {
  const notes = useNotifications()
  const [open, setOpen] = useState(false)
  const qc = useQueryClient()
  const nav = useNavigate()
  const unread = (notes.data ?? []).filter((n) => !n.read).length
  return (
    <div className="topbar">
      <div className="bell-wrap">
        <button className="bell" onClick={() => setOpen(!open)}>
          🔔 {unread > 0 && <span className="badge">{unread}</span>}
        </button>
        {open && (
          <div className="notes">
            {(notes.data ?? []).length === 0 && <p className="muted">Sin avisos.</p>}
            {(notes.data ?? []).map((n) => (
              <button
                key={n.id}
                className={`note ${n.read ? '' : 'unread'}`}
                onClick={async () => {
                  await api(`/notifications/${n.id}/read`, { method: 'POST' })
                  qc.invalidateQueries({ queryKey: ['notifications'] })
                  if (n.item_id) {
                    const it = await api<{ board_id: string }>(`/items/${n.item_id}`)
                    nav(`/b/${it.board_id}?item=${n.item_id}`)
                  }
                  setOpen(false)
                }}
              >
                <span>{n.message}</span>
                <time>{new Date(n.created_at).toLocaleString('es-MX', { dateStyle: 'short', timeStyle: 'short' })}</time>
              </button>
            ))}
          </div>
        )}
      </div>
    </div>
  )
}
