import type { BoardDetail, S } from '../api/client'
import { useBoardMutations, useUsers } from '../api/hooks'
import { statusLabels } from '../lib/columns'

type Trigger = S['Trigger']
type Action = S['Action']

/** Lista legible de las automatizaciones del tablero, con interruptor para activarlas. */
export function AutomationsPanel({ board, onClose }: { board: BoardDetail; onClose: () => void }) {
  const muts = useBoardMutations(board.id)
  const users = useUsers()
  const col = (id: string) => board.columns.find((c) => c.id === id)
  const colName = (id: string) => col(id)?.title ?? 'columna'
  const label = (cid: string, lid?: string | null) =>
    statusLabels(col(cid) ?? ({ settings: {} } as never)).find((l) => l.id === lid)?.name ?? lid ?? ''
  const person = (id: string) => users.data?.find((u) => u.id === id)?.name ?? 'alguien'
  const group = (id: string) => board.groups.find((g) => g.id === id)?.name ?? 'otro grupo'

  const trig = (t: Trigger): string => {
    switch (t.type) {
      case 'item_created':
        return t.when ? `Cuando se crea un elemento con ${colName(t.when.column_id)} = ${label(t.when.column_id, t.when.label)}` : 'Cuando se crea un elemento'
      case 'status_changed':
        return `Cuando ${colName(t.column_id)} cambia${t.to ? ` a ${label(t.column_id, t.to)}` : ''}`
      case 'button_pressed':
        return `Cuando se pulsa «${colName(t.column_id)}»`
      case 'schedule':
        return `Cada mes, día ${t.day ?? 1} a las ${String(Math.floor(t.hour ?? 9)).padStart(2, '0')}:${(t.hour ?? 0) % 1 ? '30' : '00'} (programada)`
    }
  }
  const act = (a: Action): string => {
    switch (a.type) {
      case 'set_value': {
        const v = a.value as { label?: string }
        return v?.label !== undefined ? `poner ${colName(a.column_id)} en ${label(a.column_id, v.label)}` : `cambiar ${colName(a.column_id)}`
      }
      case 'move_to_group': return `mover a ${group(a.group_id)}`
      case 'assign': return `asignar a ${(a.users ?? []).map(person).join(', ')}`
      case 'start_timer': return `iniciar «${colName(a.column_id)}»`
      case 'stop_timer': return `detener «${colName(a.column_id)}»`
      case 'notify': return `avisar a ${[...(a.users ?? []).map(person), ...(a.people_column_id ? [`las personas de ${colName(a.people_column_id)}`] : [])].join(', ')}`
      case 'create_item': return `crear «${a.name}»`
    }
  }

  return (
    <div className="panel-backdrop" onClick={onClose}>
      <aside className="panel narrow" onClick={(e) => e.stopPropagation()}>
        <button className="panel-close" onClick={onClose} aria-label="Cerrar">✕</button>
        <h2>Automatizaciones</h2>
        <p className="muted">Se ejecutan al momento, dentro del mismo cambio. Las programadas se activarán cuando conectemos el programador en AWS.</p>
        {board.automations.length === 0 && <p className="muted">Este tablero no tiene automatizaciones.</p>}
        <ul className="autos">
          {board.automations.map((a) => (
            <li key={a.id} className={a.active ? '' : 'off'}>
              <div>
                <strong>{a.name}</strong>
                <p>{trig(a.trigger)}: {a.actions.map(act).join(', ')}.</p>
              </div>
              <label className="switch" title={a.active ? 'Activa' : 'Pausada'}>
                <input type="checkbox" checked={a.active} onChange={(e) => muts.toggleAutomation.mutate({ id: a.id, active: e.target.checked })} />
                <span />
              </label>
            </li>
          ))}
        </ul>
      </aside>
    </div>
  )
}
