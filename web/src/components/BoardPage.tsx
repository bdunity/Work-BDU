import { useMemo, useState } from 'react'
import { useParams, useSearchParams } from 'react-router-dom'
import type { BoardDetail, Column, ColumnType, Group, Item, User } from '../api/client'
import {
  useBoard, useBoardMutations, useCreateItem, useItems, useMe, usePatchItem, usePressButton, useSetValue, useUsers,
} from '../api/hooks'
import { COLUMN_TYPES, statusLabels, textOn, valueOf } from '../lib/columns'
import { Cell } from './Cell'
import { ItemPanel } from './ItemPanel'
import { AutomationsPanel } from './AutomationsPanel'

type View = 'table' | 'kanban'

export function BoardPage() {
  const { boardId = '' } = useParams()
  const [params, setParams] = useSearchParams()
  const openItem = params.get('item')
  const [q, setQ] = useState('')
  const [view, setView] = useState<View>('table')
  const [showAutos, setShowAutos] = useState(false)
  const board = useBoard(boardId)
  const items = useItems(boardId, q)
  const users = useUsers()
  const me = useMe()
  const userMap = useMemo(() => new Map((users.data ?? []).map((u) => [u.id, u])), [users.data])

  if (board.isLoading) return <div className="page-empty">Cargando tablero…</div>
  if (board.error) return <div className="page-empty">No se encontró el tablero o no tienes acceso.</div>
  const b = board.data!
  const isGuest = me.data?.kind === 'guest'

  const setItem = (id: string | null) => {
    const next = new URLSearchParams(params)
    if (id) next.set('item', id)
    else next.delete('item')
    setParams(next)
  }

  return (
    <div className="board-page">
      <header className="board-header">
        <div>
          <h1>{b.name}</h1>
          {b.description && <p className="muted">{b.description}</p>}
        </div>
        <div className="board-tools">
          <div className="seg">
            <button className={view === 'table' ? 'on' : ''} onClick={() => setView('table')}>Tabla</button>
            <button className={view === 'kanban' ? 'on' : ''} onClick={() => setView('kanban')}>Kanban</button>
          </div>
          <input className="search" placeholder="Buscar…" value={q} onChange={(e) => setQ(e.target.value)} />
          <button className="btn ghost" onClick={() => setShowAutos(true)}>
            ⚡ Automatizaciones ({b.automations.filter((a) => a.active).length})
          </button>
          <span className="members" title={b.members.map((m) => m.name).join(', ')}>
            👥 {b.members.length}
          </span>
        </div>
      </header>

      {view === 'table' ? (
        <TableView
          board={b}
          items={items.data?.items ?? []}
          subitems={items.data?.subitems ?? []}
          users={userMap}
          readOnly={isGuest}
          onOpen={setItem}
        />
      ) : (
        <KanbanView board={b} items={items.data?.items ?? []} users={userMap} onOpen={setItem} />
      )}

      {openItem && <ItemPanel itemId={openItem} board={b} users={userMap} onClose={() => setItem(null)} />}
      {showAutos && <AutomationsPanel board={b} onClose={() => setShowAutos(false)} />}
    </div>
  )
}

function TableView({ board, items, subitems, users, readOnly, onOpen }: {
  board: BoardDetail; items: Item[]; subitems: Item[]; users: Map<string, User>; readOnly: boolean
  onOpen: (id: string) => void
}) {
  const muts = useBoardMutations(board.id)
  const [collapsed, setCollapsed] = useState<Set<string>>(new Set())
  const subCount = useMemo(() => {
    const m = new Map<string, number>()
    for (const s of subitems) if (s.parent_item_id) m.set(s.parent_item_id, (m.get(s.parent_item_id) ?? 0) + 1)
    return m
  }, [subitems])

  const toggle = (id: string) =>
    setCollapsed((s) => {
      const n = new Set(s)
      if (n.has(id)) n.delete(id)
      else n.add(id)
      return n
    })

  return (
    <div className="table-scroll">
      {board.groups.map((g) => (
        <GroupBlock
          key={g.id}
          board={board}
          group={g}
          items={items.filter((i) => i.group_id === g.id)}
          subCount={subCount}
          users={users}
          readOnly={readOnly}
          collapsed={collapsed.has(g.id)}
          onToggle={() => toggle(g.id)}
          onOpen={onOpen}
        />
      ))}
      {!readOnly && (
        <button className="btn ghost add-group" onClick={() => muts.createGroup.mutate('Nuevo grupo')}>
          + Agregar grupo
        </button>
      )}
    </div>
  )
}

function GroupBlock({ board, group, items, subCount, users, readOnly, collapsed, onToggle, onOpen }: {
  board: BoardDetail; group: Group; items: Item[]; subCount: Map<string, number>; users: Map<string, User>
  readOnly: boolean; collapsed: boolean; onToggle: () => void; onOpen: (id: string) => void
}) {
  const setValue = useSetValue(board.id)
  const press = usePressButton(board.id)
  const create = useCreateItem(board.id)
  const patchItem = usePatchItem(board.id)
  const muts = useBoardMutations(board.id)
  const [newName, setNewName] = useState('')
  const [editingTitle, setEditingTitle] = useState(false)
  const cols = board.columns
  const gridTemplate = `minmax(260px, 2fr) ${cols.map((c) => `${c.width ?? defaultWidth(c)}px`).join(' ')} 44px`

  return (
    <section className="group" style={{ ['--group' as string]: group.color }}>
      <div className="group-title">
        <button className="caret" onClick={onToggle}>{collapsed ? '▸' : '▾'}</button>
        {editingTitle && !readOnly ? (
          <input
            autoFocus
            defaultValue={group.name}
            onBlur={(e) => {
              setEditingTitle(false)
              if (e.target.value.trim() && e.target.value !== group.name)
                muts.patchGroup.mutate({ id: group.id, name: e.target.value.trim() })
            }}
            onKeyDown={(e) => e.key === 'Enter' && (e.target as HTMLInputElement).blur()}
          />
        ) : (
          <h2 onDoubleClick={() => setEditingTitle(true)}>{group.name}</h2>
        )}
        <span className="count">{items.length} elementos</span>
        {!readOnly && (
          <button
            className="icon-btn"
            title="Archivar grupo"
            onClick={() => confirm(`¿Archivar el grupo «${group.name}» y sus elementos?`) && muts.deleteGroup.mutate(group.id)}
          >
            🗄
          </button>
        )}
      </div>

      {!collapsed && (
        <div className="grid" role="table">
          <div className="row head" style={{ gridTemplateColumns: gridTemplate }} role="row">
            <div className="cell name">Elemento</div>
            {cols.map((c) => (
              <ColumnHeader key={c.id} column={c} boardId={board.id} readOnly={readOnly} />
            ))}
            <div className="cell">{!readOnly && <AddColumn boardId={board.id} />}</div>
          </div>

          {items.map((it) => (
            <div key={it.id} className="row" style={{ gridTemplateColumns: gridTemplate }} role="row">
              <div className="cell name">
                <span className="item-name" onClick={() => onOpen(it.id)}>{it.name}</span>
                {(subCount.get(it.id) ?? 0) > 0 && <span className="sub-badge" title="Subelementos">↳ {subCount.get(it.id)}</span>}
                <button className="open-btn" onClick={() => onOpen(it.id)} title="Abrir">Abrir</button>
              </div>
              {cols.map((c) => (
                <div key={c.id} className={`cell t-${c.type}`}>
                  <Cell
                    item={it}
                    column={c}
                    users={users}
                    readOnly={readOnly}
                    allColumns={cols}
                    onChange={(value) => setValue.mutate({ item: it, columnId: c.id, value })}
                    onButton={() => press.mutate({ itemId: it.id, columnId: c.id })}
                  />
                </div>
              ))}
              <div className="cell">
                {!readOnly && (
                  <select
                    className="move"
                    value=""
                    title="Mover a otro grupo"
                    onChange={(e) => {
                      if (e.target.value === '__archive') patchItem.mutate({ id: it.id, archived: true })
                      else if (e.target.value) patchItem.mutate({ id: it.id, group_id: e.target.value })
                    }}
                  >
                    <option value="">⋯</option>
                    {board.groups.filter((g) => g.id !== group.id).map((g) => (
                      <option key={g.id} value={g.id}>Mover a {g.name}</option>
                    ))}
                    <option value="__archive">Archivar</option>
                  </select>
                )}
              </div>
            </div>
          ))}

          {!readOnly && (
            <div className="row add" style={{ gridTemplateColumns: gridTemplate }}>
              <div className="cell name">
                <input
                  placeholder="+ Agregar elemento"
                  value={newName}
                  onChange={(e) => setNewName(e.target.value)}
                  onKeyDown={(e) => {
                    if (e.key === 'Enter' && newName.trim()) {
                      create.mutate({ name: newName.trim(), group_id: group.id })
                      setNewName('')
                    }
                  }}
                />
              </div>
            </div>
          )}
          <Summary columns={cols} items={items} gridTemplate={gridTemplate} />
        </div>
      )}
    </section>
  )
}

/** Fila resumen: distribución de estados y suma de números. */
function Summary({ columns, items, gridTemplate }: { columns: Column[]; items: Item[]; gridTemplate: string }) {
  if (items.length === 0) return null
  return (
    <div className="row summary" style={{ gridTemplateColumns: gridTemplate }}>
      <div className="cell name" />
      {columns.map((c) => {
        if (c.type === 'status') {
          const labels = statusLabels(c)
          const counts = labels.map((l) => ({ l, n: items.filter((i) => valueOf(i, c)?.label === l.id).length }))
          return (
            <div key={c.id} className="cell">
              <div className="dist">
                {counts.filter((x) => x.n > 0).map(({ l, n }) => (
                  <span key={l.id} style={{ flex: n, background: l.color }} title={`${l.name}: ${n}`} />
                ))}
              </div>
            </div>
          )
        }
        if (c.type === 'numbers') {
          const sum = items.reduce((a, i) => a + (valueOf(i, c)?.number ?? 0), 0)
          return <div key={c.id} className="cell sum">{sum.toLocaleString('es-MX')}</div>
        }
        return <div key={c.id} className="cell" />
      })}
      <div className="cell" />
    </div>
  )
}

function defaultWidth(c: Column): number {
  switch (c.type) {
    case 'long_text': return 240
    case 'people': return 110
    case 'status': return 140
    case 'button': return 130
    case 'item_id': return 80
    case 'checkbox': return 80
    case 'time_tracking': return 140
    case 'file': return 180
    case 'dropdown': return 180
    default: return 150
  }
}

function ColumnHeader({ column, boardId, readOnly }: { column: Column; boardId: string; readOnly: boolean }) {
  const muts = useBoardMutations(boardId)
  return (
    <div className="cell col-head" title={column.title}>
      <span
        onDoubleClick={() => {
          if (readOnly) return
          const t = prompt('Nuevo nombre de la columna', column.title)
          if (t && t.trim() && t !== column.title) muts.patchColumn.mutate({ id: column.id, title: t.trim() })
        }}
      >
        {column.title}
      </span>
      {!readOnly && (
        <button
          className="icon-btn small"
          title="Quitar columna"
          onClick={() => confirm(`¿Quitar la columna «${column.title}»?`) && muts.deleteColumn.mutate(column.id)}
        >
          ✕
        </button>
      )}
    </div>
  )
}

function AddColumn({ boardId }: { boardId: string }) {
  const muts = useBoardMutations(boardId)
  return (
    <select
      className="add-col"
      value=""
      title="Agregar columna"
      onChange={(e) => {
        const t = COLUMN_TYPES.find((x) => x.type === e.target.value)
        if (!t) return
        const title = prompt('Nombre de la columna', t.label)
        if (title) muts.createColumn.mutate({ title, type: t.type as ColumnType })
      }}
    >
      <option value="">+</option>
      {COLUMN_TYPES.map((t) => <option key={t.type} value={t.type}>{t.label}</option>)}
    </select>
  )
}

function KanbanView({ board, items, users, onOpen }: {
  board: BoardDetail; items: Item[]; users: Map<string, User>; onOpen: (id: string) => void
}) {
  const statusCols = board.columns.filter((c) => c.type === 'status')
  const [colId, setColId] = useState(statusCols[0]?.id ?? '')
  const setValue = useSetValue(board.id)
  const col = statusCols.find((c) => c.id === colId)
  const [dragging, setDragging] = useState<string | null>(null)
  if (!col) return <div className="page-empty">Este tablero no tiene columnas de estado para agrupar.</div>
  const labels = statusLabels(col)
  const lanes = [...labels.map((l) => ({ id: l.id, name: l.name, color: l.color })), { id: '', name: 'Sin estado', color: '#c3c9d4' }]
  const people = board.columns.find((c) => c.type === 'people')

  return (
    <div className="kanban-wrap">
      <label className="kanban-by">
        Agrupar por{' '}
        <select value={colId} onChange={(e) => setColId(e.target.value)}>
          {statusCols.map((c) => <option key={c.id} value={c.id}>{c.title}</option>)}
        </select>
      </label>
      <div className="kanban">
        {lanes.map((lane) => {
          const laneItems = items.filter((i) => (valueOf(i, col)?.label ?? '') === lane.id)
          return (
            <div
              key={lane.id || 'none'}
              className="lane"
              onDragOver={(e) => e.preventDefault()}
              onDrop={() => {
                const it = items.find((i) => i.id === dragging)
                if (it) setValue.mutate({ item: it, columnId: col.id, value: lane.id ? { label: lane.id } : null })
                setDragging(null)
              }}
            >
              <div className="lane-head" style={{ background: lane.color, color: textOn(lane.color) }}>
                {lane.name} <span>{laneItems.length}</span>
              </div>
              {laneItems.map((it) => (
                <div
                  key={it.id}
                  className="card"
                  draggable
                  onDragStart={() => setDragging(it.id)}
                  onClick={() => onOpen(it.id)}
                >
                  <div className="card-title">{it.name}</div>
                  <div className="card-meta">
                    <span className="mono">#{it.seq}</span>
                    {people && (valueOf(it, people)?.users ?? []).map((u: string) => (
                      <span key={u} className="card-person">{users.get(u)?.name.split(' ')[0]}</span>
                    ))}
                  </div>
                </div>
              ))}
            </div>
          )
        })}
      </div>
    </div>
  )
}
