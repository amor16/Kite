import { lazy, StrictMode, Suspense } from 'react'
import { createRoot } from 'react-dom/client'
import './index.css'

const TopbarApp = lazy(() => import('./App.tsx'))
const PinnedAppEntry = lazy(() => import('./PinnedApp.tsx'))

const view = new URLSearchParams(window.location.search).get('view')

// 兜底拦截触摸板捏合 / Ctrl+滚轮缩放
window.addEventListener(
  'wheel',
  (e) => {
    if (e.ctrlKey) e.preventDefault()
  },
  { passive: false },
)

createRoot(document.getElementById('root')!).render(
  <StrictMode>
    <Suspense fallback={null}>
      {view === 'pinned' ? <PinnedAppEntry /> : <TopbarApp />}
    </Suspense>
  </StrictMode>,
)
