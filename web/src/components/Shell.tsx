import { useEffect, useRef, useState } from 'react'
import { Link, NavLink, Outlet, useLocation, useNavigate } from 'react-router-dom'
import { useQueryClient } from '@tanstack/react-query'
import { api, setDevUser } from '../api/client'
import { authMode, signOut } from '../auth'
import { useMe, useNotifications, useWorkspaces } from '../api/hooks'
import { Avatar } from './Cell'

/** Cierra un menú al hacer clic fuera de él. */
function useOutside<T extends HTMLElement>(open: boolean, close: () => void) {
  const ref = useRef<T>(null)
  useEffect(() => {
    if (!open) return
    const h = (e: MouseEvent) => { if (ref.current && !ref.current.contains(e.target as Node)) close() }
    document.addEventListener('mousedown', h)
    return () => document.removeEventListener('mousedown', h)
  }, [open, close])
  return ref
}

export function Shell() {
  const ws = useWorkspaces()
  const loc = useLocation()
  const boardId = loc.pathname.startsWith('/b/') ? loc.pathname.slice(3) : null
  const current = boardId ? (ws.data ?? []).flatMap((w) => w.boards).find((b) => b.id === boardId) : undefined

  return (
    <div className="app">
      <header className="appbar">
        <Link to="/" className="brand">
          <span className="logo">BDU</span>
          <span className="brand-text">
            <strong>Work</strong>
            <small>Unidad de Desarrollo de Negocio</small>
          </span>
        </Link>

        <nav className="pillnav">
          <NavLink to="/" end className="pill">Inicio</NavLink>
          <BoardsMenu />
          {current && <span className="pill active current" title={current.name}>{current.name}</span>}
        </nav>

        <div className="appbar-right">
          <Bell />
          <UserMenu />
        </div>
      </header>
      <main className="main">
        <Outlet />
      </main>
    </div>
  )
}

function BoardsMenu() {
  const ws = useWorkspaces()
  const [open, setOpen] = useState(false)
  const [filter, setFilter] = useState('')
  const ref = useOutside<HTMLDivElement>(open, () => setOpen(false))
  const nav = useNavigate()
  const match = (n: string) => n.toLowerCase().includes(filter.toLowerCase())

  return (
    <div className="menu-wrap" ref={ref}>
      <button className={`pill ${open ? 'open' : ''}`} onClick={() => setOpen(!open)}>
        Tableros <span className="chev">▾</span>
      </button>
      {open && (
        <div className="dropdown boards-dd">
          <input autoFocus className="dd-search" placeholder="Buscar tablero…" value={filter} onChange={(e) => setFilter(e.target.value)} />
          <div className="dd-scroll">
            {(ws.data ?? []).map((w) => {
              const loose = w.boards.filter((b) => !b.folder_id && match(b.name))
              const go = (id: string) => { setOpen(false); setFilter(''); nav(`/b/${id}`) }
              return (
                <div key={w.id}>
                  <div className="dd-ws">{w.name}</div>
                  {w.folders.map((f) => {
                    const boards = w.boards.filter((b) => b.folder_id === f.id && match(b.name))
                    if (boards.length === 0) return null
                    return (
                      <div key={f.id}>
                        <div className="dd-folder">{f.name}</div>
                        {boards.map((b) => (
                          <button key={b.id} className="dd-item" onClick={() => go(b.id)}>
                            <span>{b.name}</span><small>{b.item_count}</small>
                          </button>
                        ))}
                      </div>
                    )
                  })}
                  {loose.map((b) => (
                    <button key={b.id} className="dd-item" onClick={() => go(b.id)}>
                      <span>{b.name}</span><small>{b.item_count}</small>
                    </button>
                  ))}
                </div>
              )
            })}
            {(ws.data ?? []).length === 0 && <p className="muted dd-empty">Todavía no hay tableros.</p>}
          </div>
        </div>
      )}
    </div>
  )
}

function Bell() {
  const notes = useNotifications()
  const [open, setOpen] = useState(false)
  const ref = useOutside<HTMLDivElement>(open, () => setOpen(false))
  const qc = useQueryClient()
  const nav = useNavigate()
  const unread = (notes.data ?? []).filter((n) => !n.read).length
  return (
    <div className="menu-wrap" ref={ref}>
      <button className="round-btn" title="Avisos" onClick={() => setOpen(!open)}>
        <svg width="18" height="18" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.8" strokeLinecap="round" strokeLinejoin="round">
          <path d="M6 8a6 6 0 1 1 12 0c0 7 3 9 3 9H3s3-2 3-9" /><path d="M10.3 21a1.94 1.94 0 0 0 3.4 0" />
        </svg>
        {unread > 0 && <span className="dot-badge">{unread > 9 ? '9+' : unread}</span>}
      </button>
      {open && (
        <div className="dropdown notes">
          <div className="dd-title">Avisos</div>
          {(notes.data ?? []).length === 0 && <p className="muted dd-empty">Sin avisos.</p>}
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
  )
}

function UserMenu() {
  const me = useMe()
  const qc = useQueryClient()
  const [open, setOpen] = useState(false)
  const ref = useOutside<HTMLDivElement>(open, () => setOpen(false))
  return (
    <div className="menu-wrap" ref={ref}>
      <button className="avatar-btn" onClick={() => setOpen(!open)} title={me.data?.name}>
        <Avatar user={me.data} size={38} />
      </button>
      {open && (
        <div className="dropdown user-dd">
          <div className="user-dd-head">
            <Avatar user={me.data} size={40} />
            <div>
              <strong>{me.data?.name}</strong>
              <small className="muted">{me.data?.email}</small>
              <span className="kind">{me.data?.kind === 'guest' ? 'Invitado' : 'Equipo BDU'}</span>
            </div>
          </div>
          <button
            className="dd-item danger"
            onClick={() => {
              qc.clear()
              if (authMode() === 'cognito') signOut()
              else { setDevUser(null); location.reload() }
            }}
          >
            Cerrar sesión
          </button>
        </div>
      )}
    </div>
  )
}
