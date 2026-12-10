import { useState } from 'react'
import type { BoardDetail, User } from '../api/client'
import {
  useActivity, useAddUpdate, useCreateItem, useItem, useMe, usePatchItem, usePressButton, useSetValue,
} from '../api/hooks'
import { Avatar, Cell } from './Cell'

const ACTIONS: Record<string, string> = {
  item_created: 'creó el elemento',
  value_changed: 'cambió',
  button_pressed: 'pulsó un botón',
  automation_ran: 'automatización',
  update_posted: 'comentó',
  item_updated: 'editó el elemento',
}

/** Panel lateral con el detalle de un elemento: campos, subelementos, conversación y bitácora. */
export function ItemPanel({ itemId, board, users, onClose }: {
  itemId: string; board: BoardDetail; users: Map<string, User>; onClose: () => void
}) {
  const item = useItem(itemId)
  const me = useMe()
  const setValue = useSetValue(board.id)
  const press = usePressButton(board.id)
  const patch = usePatchItem(board.id)
  const addUpdate = useAddUpdate(board.id)
  const createSub = useCreateItem(board.id)
  const activity = useActivity(board.id, itemId)
  const [tab, setTab] = useState<'updates' | 'activity'>('updates')
  const [comment, setComment] = useState('')
  const [subName, setSubName] = useState('')
  const readOnly = me.data?.kind === 'guest'

  const d = item.data
  return (
    <div className="panel-backdrop" onClick={onClose}>
      <aside className="panel" onClick={(e) => e.stopPropagation()}>
        <button className="panel-close" onClick={onClose} aria-label="Cerrar">✕</button>
        {!d ? (
          <div className="page-empty">{item.error ? 'No se encontró el elemento.' : 'Cargando…'}</div>
        ) : (
          <>
            <div className="panel-head">
              <span className="mono muted">#{d.seq}</span>
              <input
                className="panel-title"
                defaultValue={d.name}
                key={d.id + d.name}
                readOnly={readOnly}
                onBlur={(e) => e.target.value.trim() !== d.name && patch.mutate({ id: d.id, name: e.target.value })}
                onKeyDown={(e) => e.key === 'Enter' && (e.target as HTMLInputElement).blur()}
              />
            </div>

            <div className="fields">
              {board.columns.map((c) => (
                <div key={c.id} className={`field t-${c.type}`}>
                  <label>{c.title}</label>
                  <div className="field-value">
                    {c.type === 'long_text' ? (
                      <textarea
                        defaultValue={(d.values as Record<string, { text?: string }>)[c.id]?.text ?? ''}
                        key={d.id + c.id + d.updated_at}
                        readOnly={readOnly}
                        rows={4}
                        onBlur={(e) => {
                          const prev = (d.values as Record<string, { text?: string }>)[c.id]?.text ?? ''
                          if (e.target.value !== prev)
                            setValue.mutate({ item: d, columnId: c.id, value: e.target.value ? { text: e.target.value } : null })
                        }}
                      />
                    ) : (
                      <Cell
                        item={d}
                        column={c}
                        users={users}
                        readOnly={readOnly}
                        allColumns={board.columns}
                        onChange={(value) => setValue.mutate({ item: d, columnId: c.id, value })}
                        onButton={() => press.mutate({ itemId: d.id, columnId: c.id })}
                      />
                    )}
                  </div>
                </div>
              ))}
            </div>

            {board.subitems && (
              <div className="subitems">
                <h3>Subelementos</h3>
                <table>
                  <thead>
                    <tr>
                      <th>Nombre</th>
                      {board.subitems.columns.slice(0, 4).map((c) => <th key={c.id}>{c.title}</th>)}
                    </tr>
                  </thead>
                  <tbody>
                    {d.subitems.map((s) => (
                      <tr key={s.id}>
                        <td>{s.name}</td>
                        {board.subitems!.columns.slice(0, 4).map((c) => (
                          <td key={c.id}>
                            <SubCell boardId={board.id} item={s} column={c} users={users} readOnly={readOnly} />
                          </td>
                        ))}
                      </tr>
                    ))}
                  </tbody>
                </table>
                {!readOnly && (
                  <input
                    className="add-sub"
                    placeholder="+ Agregar subelemento"
                    value={subName}
                    onChange={(e) => setSubName(e.target.value)}
                    onKeyDown={(e) => {
                      if (e.key === 'Enter' && subName.trim()) {
                        createSub.mutate({ name: subName.trim(), parent_item_id: d.id, targetBoard: board.subitems!.board_id })
                        setSubName('')
                      }
                    }}
                  />
                )}
              </div>
            )}

            <div className="tabs">
              <button className={tab === 'updates' ? 'on' : ''} onClick={() => setTab('updates')}>
                Conversación ({d.updates.length})
              </button>
              <button className={tab === 'activity' ? 'on' : ''} onClick={() => setTab('activity')}>Bitácora</button>
            </div>

            {tab === 'updates' ? (
              <div className="updates">
                <div className="composer">
                  <textarea
                    placeholder="Escribe una actualización…"
                    value={comment}
                    onChange={(e) => setComment(e.target.value)}
                    rows={3}
                  />
                  <button
                    className="btn primary"
                    disabled={!comment.trim() || addUpdate.isPending}
                    onClick={() => addUpdate.mutate({ itemId: d.id, body: comment }, { onSuccess: () => setComment('') })}
                  >
                    Publicar
                  </button>
                </div>
                {d.updates.map((u) => (
                  <article key={u.id} className="update">
                    <header>
                      <Avatar user={u.author_id ? users.get(u.author_id) : undefined} size={26} />
                      <strong>{u.author_name ?? (u.author_id ? users.get(u.author_id)?.name : 'Alguien')}</strong>
                      <time>{new Date(u.created_at).toLocaleString('es-MX', { dateStyle: 'medium', timeStyle: 'short' })}</time>
                    </header>
                    <p>{u.body}</p>
                  </article>
                ))}
              </div>
            ) : (
              <ul className="activity">
                {(activity.data ?? []).map((a) => (
                  <li key={a.id}>
                    <time>{new Date(a.created_at).toLocaleString('es-MX', { dateStyle: 'short', timeStyle: 'short' })}</time>
                    <span>
                      {a.actor_id ? users.get(a.actor_id)?.name ?? 'Alguien' : 'Sistema'} {ACTIONS[a.action] ?? a.action}
                      {a.action === 'value_changed' && <> «{(a.data as { column?: string }).column}»</>}
                      {a.action === 'automation_ran' && <>: {(a.data as { automation?: string }).automation}</>}
                    </span>
                  </li>
                ))}
              </ul>
            )}
          </>
        )}
      </aside>
    </div>
  )
}

function SubCell({ boardId, item, column, users, readOnly }: {
  boardId: string; item: import('../api/client').Item; column: import('../api/client').Column
  users: Map<string, User>; readOnly: boolean
}) {
  const setValue = useSetValue(item.board_id)
  const press = usePressButton(item.board_id)
  void boardId
  return (
    <Cell
      item={item}
      column={column}
      users={users}
      readOnly={readOnly}
      onChange={(value) => setValue.mutate({ item, columnId: column.id, value })}
      onButton={() => press.mutate({ itemId: item.id, columnId: column.id })}
    />
  )
}
