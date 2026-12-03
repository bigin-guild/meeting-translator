import { ROUTES } from '@/routes'

const params = new URLSearchParams(window.location.search)

export default function App() {
  const route = ROUTES.find((r) => r.id === params.get('screen'))
  if (!route) {
    return (
      <main className="mx-auto max-w-xl p-8">
        <h1 className="mb-4 text-xl font-semibold">meeting-translator UI v2</h1>
        <ul className="space-y-1">
          {ROUTES.map((r) => (
            <li key={r.id}>
              <a className="text-primary underline-offset-4 hover:underline" href={`?screen=${r.id}`}>{r.title}</a>
            </li>
          ))}
        </ul>
      </main>
    )
  }
  if (route.id !== 'playground') {
    // On <html>, so portals (select menus, dialogs) follow the theme too; the playground themes itself.
    document.documentElement.classList.toggle('dark', route.dark || params.get('theme') === 'dark')
  }
  const Screen = route.component
  return <Screen state={params.get('state') ?? ''} />
}
