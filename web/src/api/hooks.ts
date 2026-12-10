import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query'
import { api } from './client'
import type {
  Activity, BoardDetail, Item, ItemDetail, ItemsPage, Notification, User, WorkspaceTree, ColumnType,
} from './client'

export const keys = {
  me: ['me'] as const,
  users: ['users'] as const,
  workspaces: ['workspaces'] as const,
  board: (id: string) => ['board', id] as const,
  items: (id: string, q: string) => ['items', id, q] as const,
  item: (id: string) => ['item', id] as const,
  activity: (board: string, item?: string) => ['activity', board, item] as const,
  notifications: ['notifications'] as const,
}

export const useMe = () => useQuery({ queryKey: keys.me, queryFn: () => api<User>('/me'), retry: false })
export const useUsers = () => useQuery({ queryKey: keys.users, queryFn: () => api<User[]>('/users'), staleTime: 60_000 })
export const useWorkspaces = () =>
  useQuery({ queryKey: keys.workspaces, queryFn: () => api<WorkspaceTree[]>('/workspaces') })
export const useBoard = (id: string) =>
  useQuery({ queryKey: keys.board(id), queryFn: () => api<BoardDetail>(`/boards/${id}`) })
export const useItems = (id: string, q: string) =>
  useQuery({
    queryKey: keys.items(id, q),
    queryFn: () => api<ItemsPage>(`/boards/${id}/items${q ? `?q=${encodeURIComponent(q)}` : ''}`),
    placeholderData: (prev) => prev,
  })
export const useItem = (id: string | null) =>
  useQuery({ queryKey: keys.item(id ?? ''), queryFn: () => api<ItemDetail>(`/items/${id}`), enabled: !!id })
export const useActivity = (board: string, item?: string) =>
  useQuery({
    queryKey: keys.activity(board, item),
    queryFn: () => api<Activity[]>(`/boards/${board}/activity?limit=50${item ? `&item_id=${item}` : ''}`),
  })
export const useNotifications = () =>
  useQuery({ queryKey: keys.notifications, queryFn: () => api<Notification[]>('/notifications'), refetchInterval: 30_000 })

/** Tras cualquier cambio en elementos refrescamos tablero, elemento abierto y avisos. */
function useInvalidateBoard() {
  const qc = useQueryClient()
  return (boardId: string) => {
    qc.invalidateQueries({ queryKey: ['items', boardId] })
    qc.invalidateQueries({ queryKey: ['item'] })
    qc.invalidateQueries({ queryKey: ['activity', boardId] })
    qc.invalidateQueries({ queryKey: keys.notifications })
    qc.invalidateQueries({ queryKey: keys.workspaces })
  }
}

/** Reemplaza un elemento en la caché de la lista para que el cambio se vea al instante. */
function usePatchItemInCache() {
  const qc = useQueryClient()
  return (boardId: string, item: Item) => {
    qc.setQueriesData<ItemsPage>({ queryKey: ['items', boardId] }, (old) =>
      old && {
        items: old.items.map((i) => (i.id === item.id ? item : i)),
        subitems: old.subitems.map((i) => (i.id === item.id ? item : i)),
      },
    )
  }
}

export function useSetValue(boardId: string) {
  const patch = usePatchItemInCache()
  const inv = useInvalidateBoard()
  const qc = useQueryClient()
  return useMutation({
    mutationFn: (v: { item: Item; columnId: string; value: unknown }) =>
      api<Item>(`/items/${v.item.id}/values/${v.columnId}`, { method: 'PUT', json: { value: v.value } }),
    onMutate: (v) => {
      // Actualización optimista
      patch(boardId, { ...v.item, values: { ...v.item.values, [v.columnId]: v.value as object } })
    },
    onSuccess: (item) => {
      patch(boardId, item)
      inv(boardId)
    },
    onError: () => qc.invalidateQueries({ queryKey: ['items', boardId] }),
  })
}

export function usePressButton(boardId: string) {
  const inv = useInvalidateBoard()
  return useMutation({
    mutationFn: (v: { itemId: string; columnId: string }) =>
      api<Item>(`/items/${v.itemId}/buttons/${v.columnId}`, { method: 'POST' }),
    onSuccess: () => inv(boardId),
  })
}

export function useCreateItem(boardId: string) {
  const inv = useInvalidateBoard()
  return useMutation({
    mutationFn: (v: { name: string; group_id?: string; parent_item_id?: string; targetBoard?: string }) =>
      api<Item>(`/boards/${v.targetBoard ?? boardId}/items`, {
        method: 'POST',
        json: { name: v.name, group_id: v.group_id, parent_item_id: v.parent_item_id },
      }),
    onSuccess: () => inv(boardId),
  })
}

export function usePatchItem(boardId: string) {
  const inv = useInvalidateBoard()
  return useMutation({
    mutationFn: (v: { id: string; name?: string; group_id?: string; archived?: boolean; position?: number }) =>
      api<Item>(`/items/${v.id}`, { method: 'PATCH', json: v }),
    onSuccess: () => inv(boardId),
  })
}

export function useAddUpdate(boardId: string) {
  const inv = useInvalidateBoard()
  return useMutation({
    mutationFn: (v: { itemId: string; body: string }) =>
      api(`/items/${v.itemId}/updates`, { method: 'POST', json: { body: v.body } }),
    onSuccess: () => inv(boardId),
  })
}

export function useBoardMutations(boardId: string) {
  const qc = useQueryClient()
  const refresh = () => {
    qc.invalidateQueries({ queryKey: keys.board(boardId) })
    qc.invalidateQueries({ queryKey: ['items', boardId] })
  }
  return {
    createGroup: useMutation({
      mutationFn: (name: string) => api(`/boards/${boardId}/groups`, { method: 'POST', json: { name } }),
      onSuccess: refresh,
    }),
    patchGroup: useMutation({
      mutationFn: (v: { id: string; name?: string; color?: string }) =>
        api(`/groups/${v.id}`, { method: 'PATCH', json: v }),
      onSuccess: refresh,
    }),
    deleteGroup: useMutation({
      mutationFn: (id: string) => api(`/groups/${id}`, { method: 'DELETE' }),
      onSuccess: refresh,
    }),
    createColumn: useMutation({
      mutationFn: (v: { title: string; type: ColumnType }) =>
        api(`/boards/${boardId}/columns`, { method: 'POST', json: v }),
      onSuccess: refresh,
    }),
    patchColumn: useMutation({
      mutationFn: (v: { id: string; title?: string; settings?: unknown; width?: number }) =>
        api(`/columns/${v.id}`, { method: 'PATCH', json: v }),
      onSuccess: refresh,
    }),
    deleteColumn: useMutation({
      mutationFn: (id: string) => api(`/columns/${id}`, { method: 'DELETE' }),
      onSuccess: refresh,
    }),
    toggleAutomation: useMutation({
      mutationFn: (v: { id: string; active: boolean }) =>
        api(`/automations/${v.id}`, { method: 'PATCH', json: { active: v.active } }),
      onSuccess: refresh,
    }),
  }
}
