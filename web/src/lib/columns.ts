import type { Column, Item, User } from '../api/client'

export type StatusLabel = { id: string; name: string; color: string; done?: boolean }
export type DropdownOption = { id: string; name: string }
export type FileRef = { name: string; url?: string | null; monday_asset_id?: string }

// eslint-disable-next-line @typescript-eslint/no-explicit-any
export type V = Record<string, any> | undefined

export const statusLabels = (c: Column): StatusLabel[] =>
  ((c.settings as { labels?: StatusLabel[] }).labels ?? [])
export const dropdownOptions = (c: Column): DropdownOption[] =>
  ((c.settings as { options?: DropdownOption[] }).options ?? [])

export const valueOf = (item: Item, c: Column): V => (item.values as Record<string, V>)[c.id]

/** Texto plano de una celda: para búsqueda, ordenar y exportar. */
export function cellText(item: Item, c: Column, users: Map<string, User>): string {
  const v = valueOf(item, c)
  switch (c.type) {
    case 'status':
      return statusLabels(c).find((l) => l.id === v?.label)?.name ?? ''
    case 'dropdown':
      return (v?.options ?? []).map((id: string) => dropdownOptions(c).find((o) => o.id === id)?.name).join(', ')
    case 'people':
      return (v?.users ?? []).map((id: string) => users.get(id)?.name ?? '').join(', ')
    case 'numbers':
      return v?.number?.toString() ?? ''
    case 'date':
      return v?.date ?? ''
    case 'timeline':
      return v ? `${v.from} – ${v.to}` : ''
    case 'checkbox':
      return v?.checked ? 'Sí' : ''
    case 'creation_log':
      return item.created_at.slice(0, 10)
    case 'last_updated':
      return item.updated_at.slice(0, 10)
    case 'item_id':
      return String(item.seq ?? '')
    case 'phone':
      return v?.phone ?? ''
    case 'email':
      return v?.email ?? ''
    case 'link':
      return v?.url ?? ''
    case 'file':
      return (v?.files ?? []).map((f: FileRef) => f.name).join(', ')
    default:
      return v?.text ?? ''
  }
}

export const COLUMN_TYPES: { type: Column['type']; label: string }[] = [
  { type: 'text', label: 'Texto' },
  { type: 'long_text', label: 'Texto largo' },
  { type: 'status', label: 'Estado' },
  { type: 'people', label: 'Personas' },
  { type: 'date', label: 'Fecha' },
  { type: 'timeline', label: 'Periodo' },
  { type: 'numbers', label: 'Número' },
  { type: 'dropdown', label: 'Lista' },
  { type: 'checkbox', label: 'Casilla' },
  { type: 'link', label: 'Liga' },
  { type: 'email', label: 'Correo' },
  { type: 'phone', label: 'Teléfono' },
  { type: 'time_tracking', label: 'Cronómetro' },
  { type: 'creation_log', label: 'Fecha de creación' },
  { type: 'item_id', label: 'Folio' },
]

export function formatDuration(totalSeconds: number): string {
  const s = Math.max(0, Math.floor(totalSeconds))
  const h = Math.floor(s / 3600)
  const m = Math.floor((s % 3600) / 60)
  if (h >= 48) return `${Math.floor(h / 24)} d ${h % 24} h`
  if (h > 0) return `${h} h ${m} min`
  return `${m} min ${s % 60} s`
}

export function initials(name: string): string {
  return name
    .split(/\s+/)
    .filter(Boolean)
    .slice(0, 2)
    .map((p) => p[0]?.toUpperCase())
    .join('')
}

/** Color estable por persona para su avatar */
export function avatarColor(id: string): string {
  let h = 0
  for (const ch of id) h = (h * 31 + ch.charCodeAt(0)) % 360
  return `hsl(${h} 45% 42%)`
}

/** Color de texto legible sobre un fondo dado */
export function textOn(hex: string): string {
  const m = /^#?([0-9a-f]{6})$/i.exec(hex)
  if (!m) return '#fff'
  const n = parseInt(m[1], 16)
  const lum = (0.299 * ((n >> 16) & 255) + 0.587 * ((n >> 8) & 255) + 0.114 * (n & 255)) / 255
  return lum > 0.62 ? '#1b2333' : '#fff'
}
