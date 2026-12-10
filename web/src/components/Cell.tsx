import { useEffect, useRef, useState, type ReactNode } from 'react'
import type { Column, Item, User } from '../api/client'
import {
  avatarColor, dropdownOptions, formatDuration, initials, statusLabels, textOn, valueOf, type FileRef,
} from '../lib/columns'

type Props = {
  item: Item
  column: Column
  users: Map<string, User>
  readOnly?: boolean
  onChange: (value: unknown) => void
  onButton: () => void
  /** Columnas del tablero (para calcular progreso) */
  allColumns?: Column[]
}

/** Contenedor flotante que se cierra al hacer clic fuera o con Escape. */
function Popover({ open, onClose, children }: { open: boolean; onClose: () => void; children: ReactNode }) {
  const ref = useRef<HTMLDivElement>(null)
  useEffect(() => {
    if (!open) return
    const onDown = (e: MouseEvent) => {
      if (ref.current && !ref.current.contains(e.target as Node)) onClose()
    }
    const onKey = (e: KeyboardEvent) => e.key === 'Escape' && onClose()
    document.addEventListener('mousedown', onDown)
    document.addEventListener('keydown', onKey)
    return () => {
      document.removeEventListener('mousedown', onDown)
      document.removeEventListener('keydown', onKey)
    }
  }, [open, onClose])
  if (!open) return null
  return (
    <div className="popover" ref={ref} onClick={(e) => e.stopPropagation()}>
      {children}
    </div>
  )
}

export function Avatar({ user, size = 24 }: { user?: User; size?: number }) {
  if (!user) return null
  return (
    <span
      className="avatar"
      title={`${user.name}${user.kind === 'guest' ? ' (invitado)' : ''}`}
      style={{ width: size, height: size, background: avatarColor(user.id), fontSize: size * 0.42 }}
    >
      {initials(user.name)}
    </span>
  )
}

function InlineText({ value, onSave, readOnly, placeholder }: {
  value: string; onSave: (v: string) => void; readOnly?: boolean; placeholder?: string
}) {
  const [editing, setEditing] = useState(false)
  const [draft, setDraft] = useState(value)
  if (editing && !readOnly) {
    return (
      <input
        autoFocus
        className="cell-input"
        value={draft}
        onChange={(e) => setDraft(e.target.value)}
        onBlur={() => {
          setEditing(false)
          if (draft !== value) onSave(draft)
        }}
        onKeyDown={(e) => {
          if (e.key === 'Enter') (e.target as HTMLInputElement).blur()
          if (e.key === 'Escape') {
            setDraft(value)
            setEditing(false)
          }
        }}
      />
    )
  }
  return (
    <div className="cell-text" onClick={() => { setDraft(value); setEditing(true) }} title={value}>
      {value || <span className="muted">{readOnly ? '' : placeholder ?? ''}</span>}
    </div>
  )
}

/** Cronómetro: muestra el tiempo acumulado y, si está corriendo, lo actualiza cada segundo. */
function Timer({ v }: { v: { running?: boolean; seconds?: number; started_at?: number | null } | undefined }) {
  const [now, setNow] = useState(() => Date.now() / 1000)
  useEffect(() => {
    if (!v?.running) return
    const t = setInterval(() => setNow(Date.now() / 1000), 1000)
    return () => clearInterval(t)
  }, [v?.running])
  if (!v) return <span className="muted">—</span>
  const total = (v.seconds ?? 0) + (v.running && v.started_at ? now - v.started_at : 0)
  return (
    <span className={`timer ${v.running ? 'running' : ''}`}>
      {v.running && <span className="dot" />}
      {formatDuration(total)}
    </span>
  )
}

export function Cell({ item, column: c, users, readOnly, onChange, onButton, allColumns }: Props) {
  const v = valueOf(item, c)
  const [open, setOpen] = useState(false)
  const close = () => setOpen(false)

  switch (c.type) {
    case 'text':
    case 'long_text':
    case 'unsupported':
      return (
        <InlineText
          value={v?.text ?? ''}
          readOnly={readOnly || c.type === 'unsupported'}
          onSave={(t) => onChange(t ? { text: t } : null)}
        />
      )

    case 'numbers': {
      const unit = (c.settings as { unit?: string }).unit ?? ''
      const n = v?.number
      return (
        <InlineText
          value={n === undefined ? '' : String(n)}
          readOnly={readOnly}
          onSave={(t) => {
            const num = Number(t.replace(/[$,\s]/g, ''))
            onChange(t.trim() === '' ? null : Number.isFinite(num) ? { number: num } : v)
          }}
          placeholder={unit}
        />
      )
    }

    case 'status': {
      const labels = statusLabels(c)
      const cur = labels.find((l) => l.id === v?.label)
      return (
        <div className="cell-status-wrap">
          <button
            className="status-pill"
            style={cur ? { background: cur.color, color: textOn(cur.color) } : undefined}
            onClick={() => !readOnly && setOpen(!open)}
            disabled={readOnly}
          >
            {cur?.name ?? ''}
          </button>
          <Popover open={open} onClose={close}>
            <div className="status-menu">
              {labels.map((l) => (
                <button
                  key={l.id}
                  className="status-pill"
                  style={{ background: l.color, color: textOn(l.color) }}
                  onClick={() => { onChange({ label: l.id }); close() }}
                >
                  {l.name}
                </button>
              ))}
              <button className="status-pill empty" onClick={() => { onChange(null); close() }}>
                Vaciar
              </button>
            </div>
          </Popover>
        </div>
      )
    }

    case 'dropdown': {
      const opts = dropdownOptions(c)
      const selected: string[] = v?.options ?? []
      return (
        <div className="cell-click" onClick={() => !readOnly && setOpen(true)}>
          <div className="chips">
            {selected.map((id) => (
              <span className="chip" key={id}>{opts.find((o) => o.id === id)?.name ?? '?'}</span>
            ))}
          </div>
          <Popover open={open} onClose={close}>
            <div className="list-menu">
              {opts.map((o) => {
                const on = selected.includes(o.id)
                return (
                  <label key={o.id} className="list-option">
                    <input
                      type="checkbox"
                      checked={on}
                      onChange={() => {
                        const next = on ? selected.filter((x) => x !== o.id) : [...selected, o.id]
                        onChange(next.length ? { options: next } : null)
                      }}
                    />
                    {o.name}
                  </label>
                )
              })}
            </div>
          </Popover>
        </div>
      )
    }

    case 'people': {
      const ids: string[] = v?.users ?? []
      return (
        <div className="cell-click center" onClick={() => !readOnly && setOpen(true)}>
          <div className="avatars">
            {ids.slice(0, 3).map((id) => <Avatar key={id} user={users.get(id)} />)}
            {ids.length > 3 && <span className="more">+{ids.length - 3}</span>}
            {ids.length === 0 && <span className="avatar empty" />}
          </div>
          <Popover open={open} onClose={close}>
            <PeoplePicker
              users={users}
              selected={ids}
              onChange={(next) => onChange(next.length ? { users: next } : null)}
            />
          </Popover>
        </div>
      )
    }

    case 'date':
      return (
        <input
          type="date"
          className="cell-date"
          value={v?.date ?? ''}
          disabled={readOnly}
          onChange={(e) => onChange(e.target.value ? { date: e.target.value } : null)}
        />
      )

    case 'timeline': {
      const from = v?.from ?? ''
      const to = v?.to ?? ''
      return (
        <div className="cell-click center" onClick={() => !readOnly && setOpen(true)}>
          {v ? <span className="timeline-pill">{shortDate(from)} – {shortDate(to)}</span> : <span className="muted">—</span>}
          <Popover open={open} onClose={close}>
            <TimelineEditor from={from} to={to} onSave={(f, t) => { onChange(f && t ? { from: f, to: t } : null); close() }} />
          </Popover>
        </div>
      )
    }

    case 'checkbox':
      return (
        <div className="center">
          <input
            type="checkbox"
            checked={!!v?.checked}
            disabled={readOnly}
            onChange={(e) => onChange({ checked: e.target.checked })}
          />
        </div>
      )

    case 'file': {
      const files: FileRef[] = v?.files ?? []
      return (
        <div className="files">
          {files.map((f, i) =>
            f.url ? (
              <a key={i} href={f.url} target="_blank" rel="noreferrer" className="file-chip" title={f.name}>📎 {f.name}</a>
            ) : (
              <span key={i} className="file-chip" title="Archivo pendiente de copiar desde monday">📎 {f.name}</span>
            ),
          )}
        </div>
      )
    }

    case 'link':
      return v?.url ? (
        <a className="cell-text link" href={v.url} target="_blank" rel="noreferrer">{v.text || v.url}</a>
      ) : (
        <InlineText value="" readOnly={readOnly} placeholder="https://" onSave={(t) => onChange(t ? { url: t } : null)} />
      )

    case 'email':
      return (
        <InlineText value={v?.email ?? ''} readOnly={readOnly} onSave={(t) => onChange(t ? { email: t } : null)} />
      )

    case 'phone':
      return (
        <InlineText value={v?.phone ?? ''} readOnly={readOnly} onSave={(t) => onChange(t ? { phone: t } : null)} />
      )

    case 'time_tracking':
      return <div className="center"><Timer v={v as never} /></div>

    case 'button': {
      const s = c.settings as { label?: string; color?: string }
      const color = s.color || '#4f7cff'
      return (
        <div className="center">
          <button
            className="cell-button"
            style={{ borderColor: color, color }}
            disabled={readOnly}
            onClick={onButton}
          >
            {s.label ?? c.title}
          </button>
        </div>
      )
    }

    case 'creation_log': {
      const u = item.created_by ? users.get(item.created_by) : undefined
      return (
        <div className="cell-meta">
          <Avatar user={u} size={20} />
          <span>{new Date(item.created_at).toLocaleDateString('es-MX', { day: '2-digit', month: 'short', year: '2-digit' })}</span>
        </div>
      )
    }

    case 'last_updated':
      return (
        <div className="cell-meta">
          {new Date(item.updated_at).toLocaleDateString('es-MX', { day: '2-digit', month: 'short' })}
        </div>
      )

    case 'item_id':
      return <div className="cell-meta mono">#{item.seq}</div>

    case 'progress': {
      const ids: string[] = (c.settings as { status_columns?: string[] }).status_columns ?? []
      const cols = (allColumns ?? []).filter((x) => ids.includes(x.id))
      const done = cols.filter((sc) => statusLabels(sc).find((l) => l.id === valueOf(item, sc)?.label)?.done).length
      const pct = cols.length ? Math.round((done / cols.length) * 100) : 0
      return (
        <div className="progress" title={`${pct}%`}>
          <div className="progress-bar" style={{ width: `${pct}%` }} />
          <span>{pct}%</span>
        </div>
      )
    }

    default:
      return null
  }
}

function shortDate(d: string) {
  if (!d) return ''
  const [, m, day] = d.split('-')
  const months = ['ene', 'feb', 'mar', 'abr', 'may', 'jun', 'jul', 'ago', 'sep', 'oct', 'nov', 'dic']
  return `${Number(day)} ${months[Number(m) - 1]}`
}

function TimelineEditor({ from, to, onSave }: { from: string; to: string; onSave: (f: string, t: string) => void }) {
  const [f, setF] = useState(from)
  const [t, setT] = useState(to)
  return (
    <div className="timeline-editor">
      <label>Desde <input type="date" value={f} onChange={(e) => setF(e.target.value)} /></label>
      <label>Hasta <input type="date" value={t} min={f} onChange={(e) => setT(e.target.value)} /></label>
      <div className="row">
        <button className="btn ghost" onClick={() => onSave('', '')}>Vaciar</button>
        <button className="btn primary" onClick={() => onSave(f, t)}>Guardar</button>
      </div>
    </div>
  )
}

export function PeoplePicker({ users, selected, onChange }: {
  users: Map<string, User>; selected: string[]; onChange: (ids: string[]) => void
}) {
  const [q, setQ] = useState('')
  const list = [...users.values()]
    .filter((u) => u.active && (u.name + u.email).toLowerCase().includes(q.toLowerCase()))
    .slice(0, 30)
  return (
    <div className="people-picker">
      <input autoFocus placeholder="Buscar persona…" value={q} onChange={(e) => setQ(e.target.value)} />
      {selected.length > 0 && (
        <div className="picked">
          {selected.map((id) => (
            <span key={id} className="chip removable" onClick={() => onChange(selected.filter((x) => x !== id))}>
              {users.get(id)?.name ?? 'Persona'} ✕
            </span>
          ))}
        </div>
      )}
      <div className="people-list">
        {list.map((u) => (
          <button
            key={u.id}
            className={`person-row ${selected.includes(u.id) ? 'on' : ''}`}
            onClick={() => onChange(selected.includes(u.id) ? selected.filter((x) => x !== u.id) : [...selected, u.id])}
          >
            <Avatar user={u} size={22} />
            <span>{u.name}</span>
            {u.kind === 'guest' && <span className="tag">invitado</span>}
          </button>
        ))}
      </div>
    </div>
  )
}
