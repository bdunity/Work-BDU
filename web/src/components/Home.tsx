import { Link } from 'react-router-dom'
import { useMe, useWorkspaces } from '../api/hooks'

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
    </div>
  )
}
